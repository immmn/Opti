//! Швидка оцінка сміття для Головної: розмір тимчасових тек.
//!
//! Це лише оцінка — нічого не видаляється. Повний перелік категорій і саме очищення
//! буде у вкладці «Очищення». Обхід обмежено за часом і кількістю файлів, щоб на
//! повільному диску Головна не чекала хвилинами.

use crate::fsutil::is_reparse_point;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Estimate {
    pub bytes: u64,
    pub files: u64,
    /// Обхід зупинено за лімітом: справжній розмір більший.
    pub partial: bool,
}

pub struct Limits {
    pub max_files: u64,
    pub max_time: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { max_files: 200_000, max_time: Duration::from_secs(4) }
    }
}

/// Сумарний розмір файлів у теках (без переходу за посиланнями й точками з'єднання).
pub fn estimate(roots: &[PathBuf], limits: &Limits) -> Estimate {
    let started = Instant::now();
    let mut result = Estimate { bytes: 0, files: 0, partial: false };
    let mut stack: Vec<PathBuf> = roots.iter().filter(|p| p.is_dir()).cloned().collect();
    // Ліміти діють і всередині теки: одна тека може мати сотні тисяч файлів.
    let exhausted = |files: u64| files >= limits.max_files || started.elapsed() >= limits.max_time;
    'walk: while let Some(dir) = stack.pop() {
        if exhausted(result.files) {
            result.partial = true;
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            // symlink_metadata: посилання рахуємо як файл-посилання, а не як те, на що вони вказують.
            let Ok(meta) = entry.metadata() else { continue };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                if !is_reparse_point(&entry.path()) {
                    stack.push(entry.path());
                }
            } else {
                if exhausted(result.files) {
                    result.partial = true;
                    break 'walk;
                }
                result.bytes += meta.len();
                result.files += 1;
            }
        }
    }
    result
}

/// Теки, які оцінює Головна: тимчасові файли користувача й Windows.
pub fn default_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(temp) = std::env::var_os("TEMP") {
        roots.push(PathBuf::from(temp));
    }
    if let Some(windir) = std::env::var_os("SystemRoot") {
        roots.push(PathBuf::from(windir).join("Temp"));
    }
    roots.dedup();
    roots
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_tree(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("opti-junk-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("a/b")).expect("тека");
        fs::write(dir.join("one.tmp"), vec![0u8; 1000]).expect("файл");
        fs::write(dir.join("a/two.tmp"), vec![0u8; 500]).expect("файл");
        fs::write(dir.join("a/b/three.tmp"), vec![0u8; 24]).expect("файл");
        dir
    }

    #[test]
    fn sums_files_in_nested_folders() {
        let dir = temp_tree("sum");
        let e = estimate(std::slice::from_ref(&dir), &Limits::default());
        assert_eq!(e, Estimate { bytes: 1524, files: 3, partial: false });
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn stops_at_the_file_limit_and_says_so() {
        let dir = temp_tree("limit");
        let e = estimate(std::slice::from_ref(&dir), &Limits { max_files: 1, max_time: Duration::from_secs(5) });
        assert!(e.partial);
        assert!(e.files >= 1);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_file_limit_also_works_inside_one_folder() {
        let dir = std::env::temp_dir().join(format!("opti-junk-{}-flat", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("тека");
        for i in 0..10 {
            fs::write(dir.join(format!("{i}.tmp")), [0u8; 10]).expect("файл");
        }
        let e = estimate(std::slice::from_ref(&dir), &Limits { max_files: 3, max_time: Duration::from_secs(5) });
        assert_eq!(e, Estimate { bytes: 30, files: 3, partial: true });
        let all = estimate(std::slice::from_ref(&dir), &Limits { max_files: 10, max_time: Duration::from_secs(5) });
        assert_eq!(all, Estimate { bytes: 100, files: 10, partial: false });
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn an_expired_time_limit_stops_before_counting() {
        let dir = temp_tree("time");
        let e = estimate(std::slice::from_ref(&dir), &Limits { max_files: 1000, max_time: Duration::ZERO });
        assert_eq!(e, Estimate { bytes: 0, files: 0, partial: true });
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_folders_count_as_empty() {
        let e = estimate(&[PathBuf::from("Z:/definitely/missing")], &Limits::default());
        assert_eq!(e, Estimate { bytes: 0, files: 0, partial: false });
    }
}
