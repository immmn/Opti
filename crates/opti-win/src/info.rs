//! Відомості про систему: Windows, процесор, відеокарти, автозапуск, кошик.

use crate::reg::{self, Hive};
use crate::wide;
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM};
use windows_sys::Win32::UI::Shell::{
    SHFileOperationW, SHQueryRecycleBinW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT,
    FOF_WANTNUKEWARNING, FO_DELETE, SHFILEOPSTRUCTW, SHQUERYRBINFO,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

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
    /// Об'єкт не вмістився в Кошик, і на запитання Windows відповіли «так»: видалено назавжди.
    Deleted,
    Cancelled,
    Failed,
}

/// Підсумок за кодом `SHFileOperationW`, прапорцем «перервано», тим, чи шлях зник, і станом Кошика
/// диска до й після: (об'єктів, байтів); `None` — Windows не сказала.
fn outcome(code: i32, aborted: bool, gone: bool, before: Option<(i64, i64)>, after: Option<(i64, i64)>) -> Recycled {
    // 0x75 — DE_OPCANCELLED: користувач відмовився на запитанні Windows.
    if aborted || code == 0x75 {
        return Recycled::Cancelled;
    }
    if code != 0 || !gone {
        return Recycled::Failed;
    }
    // Шлях зник, а Кошик не виріс ні об'єктами, ні байтами — Windows видалила його назавжди
    // (не вмістився в Кошик, і на її запитання відповіли «так»). Якщо Кошик переповнений, Windows
    // сама видаляє найстаріше, тож одне лише число об'єктів могло б обманути.
    match (before, after) {
        (Some((items, bytes)), Some((items_after, bytes_after))) if items_after <= items && bytes_after <= bytes => {
            Recycled::Deleted
        }
        _ => Recycled::Done,
    }
}

/// Прихований системний об'єкт просто в корені диска (`bootmgr`, `$WinREAgent`…): не чіпаємо.
fn hidden_system_in_root(path: &Path, attributes: u32) -> bool {
    const BOTH: u32 = FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM;
    let in_root = path.is_absolute() && path.parent().is_some_and(|p| p.parent().is_none());
    in_root && attributes & BOTH == BOTH
}

/// Кошик диска, на якому лежить `path`: (об'єктів, байтів); `None` — Windows не сказала.
fn recycle_bin_state(path: &Path) -> Option<(i64, i64)> {
    let root = wide(&path.ancestors().last()?.to_string_lossy());
    // SAFETY: структура ініціалізована, розмір вказано, `root` живе до кінця виклику.
    unsafe {
        let mut info: SHQUERYRBINFO = zeroed();
        info.cbSize = size_of::<SHQUERYRBINFO>() as u32;
        (SHQueryRecycleBinW(root.as_ptr(), &mut info) == 0).then_some((info.i64NumItems, info.i64Size))
    }
}

/// Вікно на передньому плані, якщо воно наше: власник запитань Windows під час переміщення в Кошик
/// (інакше «Видалити назавжди?» може сховатися за вікном Opti). 0 — без власника.
/// Викликати в потоці інтерфейсу, поки користувач щойно натиснув кнопку в нашому вікні.
pub fn own_foreground_window() -> isize {
    // SAFETY: прості виклики без вказівників, крім `pid` на стеку.
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if !hwnd.is_null() && pid == std::process::id() {
            hwnd as isize
        } else {
            0
        }
    }
}

/// Шлях у UTF-16 для `SHFileOperationW`: список закінчується двома нулями.
fn recycle_buffer(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0, 0]).collect()
}

/// Переносить файл чи теку в Кошик (ruling 9). Відносні шляхи, посилання й приховані системні
/// об'єкти в корені диска не чіпає. Захищені шляхи (`disk::guard`) тут НЕ перевіряються — це робить
/// той, хто викликає. `owner` — вікно-власник запитань Windows (`own_foreground_window`), 0 — без.
pub fn to_recycle_bin(path: &Path, owner: isize) -> Recycled {
    let Ok(meta) = path.symlink_metadata() else { return Recycled::Failed };
    if !path.is_absolute()
        || opti_core::fsutil::is_reparse_point(path)
        || hidden_system_in_root(path, meta.file_attributes())
    {
        return Recycled::Failed;
    }
    let from = recycle_buffer(path);
    let before = recycle_bin_state(path);
    // SAFETY: структура лишається на стеку, `from` живе до кінця виклику й має два нулі в кінці.
    let (code, aborted) = unsafe {
        let mut op: SHFILEOPSTRUCTW = zeroed();
        op.hwnd = owner as HWND;
        op.wFunc = FO_DELETE;
        op.pFrom = from.as_ptr();
        op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOF_SILENT | FOF_NOERRORUI) as u16;
        (SHFileOperationW(&mut op), op.fAnyOperationsAborted != 0)
    };
    let gone = path.symlink_metadata().is_err();
    let after = if gone { recycle_bin_state(path) } else { None };
    outcome(code, aborted, gone, before, after)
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
        assert_eq!(to_recycle_bin(Path::new(r"relative\file.txt"), 0), Recycled::Failed);
        assert_eq!(to_recycle_bin(&std::env::temp_dir().join("opti-no-such-file-xyz"), 0), Recycled::Failed);
    }

    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;

    #[test]
    fn hidden_system_items_in_a_drive_root_are_refused() {
        assert!(hidden_system_in_root(Path::new(r"C:\bootmgr"), HIDDEN | SYSTEM | 0x20));
        assert!(hidden_system_in_root(Path::new(r"D:\$WinREAgent"), HIDDEN | SYSTEM | 0x10));
        assert!(!hidden_system_in_root(Path::new(r"C:\notes.txt"), HIDDEN));
        assert!(!hidden_system_in_root(Path::new(r"C:\notes.txt"), SYSTEM));
        assert!(!hidden_system_in_root(Path::new(r"C:\Users\desktop.ini"), HIDDEN | SYSTEM));
        assert!(!hidden_system_in_root(Path::new(r"C:\"), HIDDEN | SYSTEM));
    }

    #[test]
    fn outcome_tells_recycled_from_deleted() {
        let bin = Some((3, 900));
        assert_eq!(outcome(0, false, true, bin, Some((4, 1000))), Recycled::Done);
        // Шлях зник, а Кошик не виріс — видалено назавжди.
        assert_eq!(outcome(0, false, true, bin, bin), Recycled::Deleted);
        assert_eq!(outcome(0, false, true, Some((0, 0)), Some((0, 0))), Recycled::Deleted);
        // Переповнений Кошик сам викинув старе: об'єктів стільки ж, але байтів більше — це в Кошику.
        assert_eq!(outcome(0, false, true, bin, Some((3, 950))), Recycled::Done);
        assert_eq!(outcome(0, false, true, bin, Some((4, 500))), Recycled::Done);
        // Стан невідомий — вважаємо звичайним переміщенням.
        assert_eq!(outcome(0, false, true, None, bin), Recycled::Done);
        assert_eq!(outcome(0, false, true, bin, None), Recycled::Done);
        assert_eq!(outcome(0x75, false, false, bin, bin), Recycled::Cancelled);
        assert_eq!(outcome(0, true, false, bin, bin), Recycled::Cancelled);
        assert_eq!(outcome(0, false, false, bin, bin), Recycled::Failed);
        assert_eq!(outcome(0x78, false, false, bin, bin), Recycled::Failed);
    }

    /// Точка з'єднання відмовляється до виклику `SHFileOperationW`, тож тест нічого не переміщує.
    #[test]
    fn recycle_refuses_a_junction() {
        let dir = std::env::temp_dir().join(format!("opti-recycle-junction-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("target")).expect("тека");
        let link = dir.join("link");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(dir.join("target"))
            .output()
            .is_ok_and(|o| o.status.success());
        let result = made.then(|| to_recycle_bin(&link, 0));
        let _ = std::fs::remove_dir(&link);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(made, "mklink /J не спрацював");
        assert_eq!(result, Some(Recycled::Failed));
    }

    /// Справжнє переміщення: засмічує Кошик користувача, тож лише вручну (`--ignored`).
    #[test]
    #[ignore]
    fn recycle_moves_a_real_file() {
        let file = std::env::temp_dir().join(format!("opti-recycle-{}.txt", std::process::id()));
        std::fs::write(&file, b"x").expect("файл");
        assert_eq!(to_recycle_bin(&file, 0), Recycled::Done);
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
