//! Відомості про систему: Windows, процесор, відеокарти, автозапуск, кошик.

use crate::reg::{self, Hive};
use crate::wide;
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows_sys::Win32::UI::Shell::{
    SHFileOperationW, SHQueryRecycleBinW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT,
    FOF_WANTNUKEWARNING, FO_DELETE, SHFILEOPSTRUCTW, SHQUERYRBINFO,
};

/// «Windows 11 Pro 24H2 (26100)».
pub fn windows_name() -> String {
    let Some(key) = reg::open(Hive::LocalMachine, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", false) else {
        return "Windows".into();
    };
    let build: u32 = key.string("CurrentBuild").and_then(|b| b.parse().ok()).unwrap_or(0);
    let mut name = key.string("ProductName").unwrap_or_else(|| "Windows".into());
    // Windows 11 досі пише в реєстр «Windows 10»; відрізняється номером збірки.
    if build >= 22_000 {
        name = name.replace("Windows 10", "Windows 11");
    }
    match key.string("DisplayVersion") {
        Some(version) if build > 0 => format!("{name} {version} ({build})"),
        _ if build > 0 => format!("{name} ({build})"),
        _ => name,
    }
}

pub fn cpu_name() -> String {
    reg::open(Hive::LocalMachine, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", false)
        .and_then(|k| k.string("ProcessorNameString"))
        .map(|n| n.split_whitespace().collect::<Vec<_>>().join(" ")) // виробники люблять подвійні пробіли
        .unwrap_or_default()
}

pub fn threads() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
}

/// Назви відеокарт без віртуальних адаптерів (віддалений стіл, Microsoft Basic Display).
pub fn gpu_names() -> Vec<String> {
    const CLASS: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let Some(class) = reg::open(Hive::LocalMachine, CLASS, false) else { return Vec::new() };
    let mut names: Vec<String> = class
        .subkeys()
        .iter()
        .filter(|k| k.chars().all(|c| c.is_ascii_digit()))
        .filter_map(|k| reg::open(Hive::LocalMachine, &format!(r"{CLASS}\{k}"), false))
        .filter_map(|k| k.string("DriverDesc"))
        .filter(|n| !is_virtual_gpu(n))
        .collect();
    names.sort();
    names.dedup();
    names
}

fn is_virtual_gpu(name: &str) -> bool {
    let low = name.to_lowercase();
    ["basic display", "basic render", "remote display", "indirect display", "virtual", "parsec", "spacedesk"]
        .iter()
        .any(|w| low.contains(w))
}

/// Скільки програм запускається разом із Windows (з урахуванням вимкнених).
pub fn startup_enabled_count() -> u32 {
    crate::startup::list().iter().filter(|i| i.enabled).count() as u32
}

/// Тека Steam, якщо встановлено.
pub fn steam_path() -> Option<std::path::PathBuf> {
    reg::open(Hive::CurrentUser, r"Software\Valve\Steam", false)
        .and_then(|k| k.string("SteamPath"))
        .map(|p| std::path::PathBuf::from(p.replace('/', "\\")))
}

/// Остаточно очищає кошики на всіх дисках. `true` — вдалося (або вже порожньо).
pub fn empty_recycle_bin() -> bool {
    const SHERB_NOCONFIRMATION: u32 = 0x1;
    const SHERB_NOPROGRESSUI: u32 = 0x2;
    const SHERB_NOSOUND: u32 = 0x4;
    if recycle_bin_bytes() == 0 {
        return true;
    }
    // SAFETY: без вікна-власника й без кореня — «усі диски».
    unsafe {
        windows_sys::Win32::UI::Shell::SHEmptyRecycleBinW(
            std::ptr::null_mut(),
            std::ptr::null(),
            SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND,
        ) == 0
    }
}

/// Розмір усіх кошиків (на всіх дисках).
pub fn recycle_bin_bytes() -> u64 {
    // SAFETY: структура ініціалізована, розмір вказано; порожній рядок — «усі диски».
    unsafe {
        let mut info: SHQUERYRBINFO = zeroed();
        info.cbSize = size_of::<SHQUERYRBINFO>() as u32;
        let root = wide("");
        if SHQueryRecycleBinW(root.as_ptr(), &mut info) == 0 {
            info.i64Size.max(0) as u64
        } else {
            0
        }
    }
}

/// Що вийшло з переміщення в Кошик.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recycled {
    Done,
    Cancelled,
    Failed,
}

/// Шлях у UTF-16 для `SHFileOperationW`: список закінчується двома нулями.
fn recycle_buffer(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0, 0]).collect()
}

/// Переносить файл чи теку в Кошик (ruling 9). Відносні шляхи й посилання не чіпає.
/// Захищені шляхи (`disk::guard`) тут НЕ перевіряються — це робить той, хто викликає.
pub fn to_recycle_bin(path: &Path) -> Recycled {
    if !path.is_absolute() || path.symlink_metadata().is_err() || opti_core::fsutil::is_reparse_point(path) {
        return Recycled::Failed;
    }
    let from = recycle_buffer(path);
    // SAFETY: структура лишається на стеку, `from` живе до кінця виклику й має два нулі в кінці.
    let (code, aborted) = unsafe {
        let mut op: SHFILEOPSTRUCTW = zeroed();
        op.wFunc = FO_DELETE;
        op.pFrom = from.as_ptr();
        op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOF_SILENT | FOF_NOERRORUI) as u16;
        (SHFileOperationW(&mut op), op.fAnyOperationsAborted != 0)
    };
    // 0x75 — DE_OPCANCELLED: користувач відмовився на запитанні Windows.
    if aborted || code == 0x75 {
        Recycled::Cancelled
    } else if code == 0 && path.symlink_metadata().is_err() {
        Recycled::Done
    } else {
        Recycled::Failed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recycle_buffer_is_double_null_terminated() {
        let buf = recycle_buffer(Path::new(r"C:\Тест\файл.txt"));
        let text: Vec<u16> = r"C:\Тест\файл.txt".encode_utf16().collect();
        assert_eq!(&buf[..text.len()], &text[..]);
        assert_eq!(&buf[text.len()..], &[0, 0]);
    }

    #[test]
    fn recycle_refuses_relative_and_missing_paths() {
        assert_eq!(to_recycle_bin(Path::new(r"relative\file.txt")), Recycled::Failed);
        assert_eq!(to_recycle_bin(&std::env::temp_dir().join("opti-no-such-file-xyz")), Recycled::Failed);
    }

    /// Справжнє переміщення: засмічує Кошик користувача, тож лише вручну (`--ignored`).
    #[test]
    #[ignore]
    fn recycle_moves_a_real_file() {
        let file = std::env::temp_dir().join(format!("opti-recycle-{}.txt", std::process::id()));
        std::fs::write(&file, b"x").expect("файл");
        assert_eq!(to_recycle_bin(&file), Recycled::Done);
        assert!(!file.exists());
    }

    #[test]
    fn windows_name_mentions_windows() {
        assert!(windows_name().contains("Windows"));
    }

    #[test]
    fn virtual_adapters_are_filtered_out() {
        assert!(is_virtual_gpu("Microsoft Basic Display Adapter"));
        assert!(is_virtual_gpu("Microsoft Remote Display Adapter"));
        assert!(!is_virtual_gpu("NVIDIA GeForce RTX 3060"));
    }

    #[test]
    fn startup_count_is_reasonable() {
        assert!(startup_enabled_count() < 500);
    }
}
