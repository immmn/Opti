//! Допоміжний процес для лічильника Windows (PDH): завантаження відеокарти.
//!
//! Чому окремий процес: бібліотеки лічильників, раз завантажившись, лишаються в пам'яті
//! назавжди — близько 7 МБ, і програма в треї важила б 12 МБ замість 4 (заміряно
//! 13.11.2026). Допоміжний процес живе, лише поки Головну видно, і забирає цю пам'ять
//! із собою.
//!
//! Обмін — рядки тексту: допоміжний процес раз на інтервал пише в stdout завантаження
//! відеокарти у відсотках (або «-», якщо значення немає) і завершується, щойно
//! закривається його stdin — тобто й тоді, коли основна програма впала.

use opti_win::metrics::Pdh;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const FLAG: &str = "--metrics-helper";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Graphics card load, %; `None` — no value.
type Latest = Arc<Mutex<Option<(Instant, f64)>>>;

fn read_samples(reader: impl BufRead, sink: &Latest) {
    for line in reader.lines() {
        let Ok(line) = line else { break };
        if let Some(gpu) = parse_line(&line) {
            *sink.lock().unwrap_or_else(|e| e.into_inner()) = gpu.map(|v| (Instant::now(), v));
        }
    }
    *sink.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn recent(latest: &Latest, interval: Duration) -> Option<(Instant, f64)> {
    latest.lock().unwrap_or_else(|e| e.into_inner()).filter(|(at, _)| at.elapsed() < interval * 2)
}

/// Запущений допоміжний процес. Завершується, коли значення знищується.
pub struct Helper {
    child: Child,
    stdin: Option<ChildStdin>,
    latest: Latest,
    interval: Duration,
}

impl Helper {
    pub fn spawn(interval: Duration) -> Option<Helper> {
        use std::os::windows::process::CommandExt;
        let exe = std::env::current_exe().ok()?;
        let mut child = Command::new(exe)
            .args([FLAG, &interval.as_millis().to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .ok()?;
        let stdout = child.stdout.take()?;
        let stdin = child.stdin.take();
        let latest = Latest::default();
        let sink = latest.clone();
        std::thread::Builder::new()
            .name("opti-helper-reader".into())
            .spawn(move || read_samples(BufReader::new(stdout), &sink))
            .ok()?;
        Some(Helper { child, stdin, latest, interval })
    }

    /// The last known graphics card load.
    pub fn latest(&self) -> Option<(Instant, f64)> {
        recent(&self.latest, self.interval)
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        drop(self.stdin.take()); // закритий stdin — сигнал завершитися
        for _ in 0..20 {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// «12.50» → `Some(Some(12.5))`, «-» → `Some(None)`; `None` — an empty line.
pub fn parse_line(line: &str) -> Option<Option<f64>> {
    let text = line.split_whitespace().next()?;
    Some(text.parse::<f64>().ok().filter(|v| v.is_finite()))
}

pub fn format_line(gpu: Option<f64>) -> String {
    gpu.map_or_else(|| "-".to_string(), |v| format!("{v:.2}"))
}

/// Тіло допоміжного процесу. Повертається, коли основна програма закрила stdin.
pub fn run(interval_ms: &str) {
    let interval = Duration::from_millis(interval_ms.parse().unwrap_or(1000).clamp(200, 10_000));
    std::thread::spawn(|| {
        // Читання до кінця: EOF означає, що основна програма відпустила нас (або впала).
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        std::process::exit(0);
    });
    let Some(mut pdh) = Pdh::open() else {
        // Лічильників немає — повідомляємо про це й чекаємо завершення.
        let _ = writeln!(std::io::stdout(), "{}", format_line(None));
        loop {
            std::thread::sleep(Duration::from_secs(3600));
        }
    };
    let mut out = std::io::stdout().lock();
    loop {
        std::thread::sleep(interval);
        if writeln!(out, "{}", format_line(pdh.sample())).and_then(|()| out.flush()).is_err() {
            return; // основна програма вже не читає
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helper_eof_clears_the_last_sample() {
        let latest = Latest::default();
        read_samples(&b"55\n"[..], &latest);
        assert!(recent(&latest, Duration::from_secs(1)).is_none());
    }

    #[test]
    fn silent_helper_loses_its_current_value() {
        let latest = Latest::default();
        *latest.lock().expect("вимір") = Some((Instant::now() - Duration::from_secs(5), 55.0));
        assert!(recent(&latest, Duration::from_secs(1)).is_none());
    }

    #[test]
    fn lines_survive_a_round_trip() {
        for gpu in [Some(12.5), Some(0.0), None] {
            assert_eq!(parse_line(&format_line(gpu)), Some(gpu), "{gpu:?}");
        }
    }

    #[test]
    fn broken_lines_are_ignored() {
        assert_eq!(parse_line(""), None);
        assert_eq!(parse_line("abc"), Some(None));
        assert_eq!(parse_line("NaN"), Some(None));
    }
}
