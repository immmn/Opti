//! Допоміжний процес для лічильників Windows (PDH): завантаження відеокарти й диска.
//!
//! Чому окремий процес: бібліотеки лічильників, раз завантажившись, лишаються в пам'яті
//! назавжди — близько 7 МБ, і програма в треї важила б 12 МБ замість 4 (заміряно
//! 13.11.2026). Допоміжний процес живе, лише поки Головну видно, і забирає цю пам'ять
//! із собою.
//!
//! Обмін — рядки тексту: допоміжний процес пише в stdout «gpu disk» (або «- -», якщо
//! значення немає) і далі активність кожного диска з літерою («C:12.50 D:0.00») раз на інтервал і завершується, щойно закривається його stdin —
//! тобто й тоді, коли основна програма впала.

use opti_win::metrics::{Pdh, Sample};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const FLAG: &str = "--metrics-helper";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

type Latest = Arc<Mutex<Sample>>;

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
        let latest: Latest = Arc::new(Mutex::new(Sample::default()));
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

    /// The last known values.
    pub fn latest(&self) -> Sample {
        self.latest.lock().unwrap_or_else(|e| e.into_inner()).clone()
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

/// «12.5 3 C:4.5» → GPU 12.5, disk 3, C: 4.5; «-» — no value.
pub fn parse_line(line: &str) -> Option<Sample> {
    let mut parts = line.split_whitespace();
    let (gpu, disk) = (parts.next()?, parts.next()?);
    let volumes = parts
        .filter_map(|p| {
            let (letter, v) = p.split_once(':')?;
            let mut chars = letter.chars();
            let letter = chars.next().filter(|c| c.is_ascii_uppercase() && chars.next().is_none())?;
            Some((letter, value(v)?))
        })
        .collect();
    Some(Sample { gpu: value(gpu), disk: value(disk), volumes })
}

pub fn format_line(s: &Sample) -> String {
    let show = |v: Option<f64>| v.map_or_else(|| "-".to_string(), |v| format!("{v:.2}"));
    let mut line = format!("{} {}", show(s.gpu), show(s.disk));
    for (letter, v) in &s.volumes {
        line.push_str(&format!(" {letter}:{v:.2}"));
    }
    line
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
        let _ = writeln!(std::io::stdout(), "{}", format_line(&Sample::default()));
        loop {
            std::thread::sleep(Duration::from_secs(3600));
        }
    };
    let mut out = std::io::stdout().lock();
    loop {
        std::thread::sleep(interval);
        if writeln!(out, "{}", format_line(&pdh.sample())).and_then(|()| out.flush()).is_err() {
            return; // основна програма вже не читає
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_survive_a_round_trip() {
        let s = Sample { gpu: Some(12.5), disk: Some(3.0), volumes: vec![('C', 4.5), ('D', 0.0)] };
        assert_eq!(parse_line(&format_line(&s)), Some(s));
        let s = Sample { gpu: None, disk: Some(0.0), volumes: Vec::new() };
        assert_eq!(parse_line(&format_line(&s)), Some(s));
    }

    #[test]
    fn broken_lines_are_ignored() {
        assert_eq!(parse_line(""), None);
        assert_eq!(parse_line("12"), None);
        assert_eq!(parse_line("abc NaN"), Some(Sample::default()));
        assert_eq!(parse_line("- - C:x d:1 CD:2 E:7").map(|s| s.volumes), Some(vec![('E', 7.0)]));
    }
}
