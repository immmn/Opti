//! Допоміжний процес для лічильників Windows (PDH): завантаження відеокарти й диска.
//!
//! Чому окремий процес: бібліотеки лічильників, раз завантажившись, лишаються в пам'яті
//! назавжди — близько 7 МБ, і програма в треї важила б 12 МБ замість 4 (заміряно
//! 13.11.2026). Допоміжний процес живе, лише поки Головну видно, і забирає цю пам'ять
//! із собою.
//!
//! Обмін — рядки тексту: допоміжний процес пише в stdout «gpu disk» (або «- -», якщо
//! значення немає) раз на інтервал і завершується, щойно закривається його stdin —
//! тобто й тоді, коли основна програма впала.

use opti_win::metrics::Pdh;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const FLAG: &str = "--metrics-helper";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

type Latest = Arc<Mutex<(Option<f64>, Option<f64>)>>;

/// Запущений допоміжний процес. Завершується, коли значення знищується.
pub struct Helper {
    child: Child,
    stdin: Option<ChildStdin>,
    latest: Latest,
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
        let latest: Latest = Arc::new(Mutex::new((None, None)));
        let sink = latest.clone();
        std::thread::Builder::new()
            .name("opti-helper-reader".into())
            .spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    let Ok(line) = line else { break };
                    if let Some(values) = parse_line(&line) {
                        *sink.lock().unwrap_or_else(|e| e.into_inner()) = values;
                    }
                }
            })
            .ok()?;
        Some(Helper { child, stdin, latest })
    }

    /// Останні відомі (відеокарта %, диск %).
    pub fn latest(&self) -> (Option<f64>, Option<f64>) {
        *self.latest.lock().unwrap_or_else(|e| e.into_inner())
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

fn value(text: &str) -> Option<f64> {
    text.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// «12.5 3» → (Some(12.5), Some(3.0)); «-» — значення немає.
pub fn parse_line(line: &str) -> Option<(Option<f64>, Option<f64>)> {
    let mut parts = line.split_whitespace();
    let (gpu, disk) = (parts.next()?, parts.next()?);
    Some((value(gpu), value(disk)))
}

pub fn format_line(gpu: Option<f64>, disk: Option<f64>) -> String {
    let show = |v: Option<f64>| v.map_or_else(|| "-".to_string(), |v| format!("{v:.2}"));
    format!("{} {}", show(gpu), show(disk))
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
        let _ = writeln!(std::io::stdout(), "{}", format_line(None, None));
        loop {
            std::thread::sleep(Duration::from_secs(3600));
        }
    };
    let mut out = std::io::stdout().lock();
    loop {
        std::thread::sleep(interval);
        let (gpu, disk) = pdh.sample();
        if writeln!(out, "{}", format_line(gpu, disk)).and_then(|()| out.flush()).is_err() {
            return; // основна програма вже не читає
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_survive_a_round_trip() {
        assert_eq!(parse_line(&format_line(Some(12.5), Some(3.0))), Some((Some(12.5), Some(3.0))));
        assert_eq!(parse_line(&format_line(None, Some(0.0))), Some((None, Some(0.0))));
    }

    #[test]
    fn broken_lines_are_ignored() {
        assert_eq!(parse_line(""), None);
        assert_eq!(parse_line("12"), None);
        assert_eq!(parse_line("abc NaN"), Some((None, None)));
    }
}
