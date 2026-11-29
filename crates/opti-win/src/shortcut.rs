//! Ярлики Opti: значок ярлика на `Opti3.exe` іде за темою Opti. Значок береться з ресурсів самого
//! exe (id 1 — темна плитка, id 2 — світла; `IconLocation` = `<exe>,-<id>`), тож ярлик не залежить
//! від теки даних. Чіпаємо лише ярлики користувача (робочий стіл, «Пуск», закріплені на панелі
//! завдань); ярлики «для всіх» без прав не змінити.

use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use windows::core::{Interface, PCWSTR};
use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    STGM_READ, STGM_READWRITE,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::UI::Shell::{
    FOLDERID_Desktop, SHChangeNotify, SHGetKnownFolderPath, SHCNE_UPDATEITEM, SHCNF_PATHW,
};

/// `RPC_E_CHANGED_MODE`: потік уже ініціалізовано іншою моделлю COM; COM придатний, але `CoUninitialize` не наш.
const RPC_E_CHANGED_MODE: i32 = 0x8001_0106_u32 as i32;
/// Номер значка в `IconLocation`: від'ємне число — id ресурсу.
const ICON_DARK: i32 = -1;
const ICON_LIGHT: i32 = -2;
/// Глибше вкладені теки в «Пуску» не шукаємо.
const MAX_DEPTH: usize = 6;

/// COM у цьому потоці; `Drop` рве його, лише якщо ініціалізація наша.
struct Com(bool);

impl Com {
    fn new() -> Option<Com> {
        // SAFETY: звичайна ініціалізація COM для поточного потоку.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        (hr.is_ok() || hr.0 == RPC_E_CHANGED_MODE).then_some(Com(hr.is_ok()))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: парний до успішного `CoInitializeEx` у `Com::new`.
            unsafe { CoUninitialize() };
        }
    }
}

/// Теки з ярликами користувача: робочий стіл, меню «Пуск», закріплені на панелі завдань. Відсутні пропускаються.
pub fn user_dirs() -> Vec<(PathBuf, usize)> {
    let mut dirs = Vec::new();
    // Робочий стіл і панель задач показують лише свої ярлики, без підтек (там бувають великі
    // дерева тек — їх не перебираємо); «Пуск» — з підтеками.
    if let Some(desktop) = desktop_dir() {
        dirs.push((desktop, 0));
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let appdata = PathBuf::from(appdata);
        dirs.push((appdata.join(r"Microsoft\Windows\Start Menu"), MAX_DEPTH));
        dirs.push((appdata.join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"), 0));
    }
    dirs.retain(|(d, _)| d.is_dir());
    dirs
}

fn desktop_dir() -> Option<PathBuf> {
    let mut raw: *mut u16 = null_mut();
    // SAFETY: `raw` — виходний вказівник; пам'ять звільняється `CoTaskMemFree` нижче.
    let hr = unsafe { SHGetKnownFolderPath(&FOLDERID_Desktop, 0, 0 as HANDLE, &mut raw) };
    if hr < 0 || raw.is_null() {
        return None;
    }
    // SAFETY: Windows повертає рядок із нулем; читаємо до нуля, потім звільняємо.
    let path = unsafe {
        let len = (0..).take_while(|&i| *raw.add(i) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(raw, len))
    };
    // SAFETY: пам'ять виділено COM у `SHGetKnownFolderPath`.
    unsafe { CoTaskMemFree(raw.cast()) };
    Some(PathBuf::from(path))
}

/// Для порівняння шляхів: без регістру, прямі скісні риски — як зворотні.
fn norm(path: &str) -> String {
    path.replace('/', "\\").to_lowercase()
}

fn text_of(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// Міняє значок ярликів, що ведуть на `exe`, у `dirs` (тека й глибина підтек): `light` — світла плитка, інакше темна.
/// Ярлик, де значок уже правильний, не переписується. Повертає, скільки ярликів змінено. Чужі й
/// пошкоджені ярлики пропускаються без помилки.
pub fn retheme(dirs: &[(PathBuf, usize)], exe: &Path, light: bool) -> usize {
    let Some(_com) = Com::new() else { return 0 };
    let exe_text = exe.to_string_lossy().into_owned();
    let want = if light { ICON_LIGHT } else { ICON_DARK };
    let mut changed = 0;
    for (dir, depth) in dirs {
        walk(dir, *depth, &mut |link| {
            if retheme_one(link, &exe_text, want) {
                changed += 1;
            }
        });
    }
    changed
}

/// `depth` — скільки рівнів підтек ще можна обійти.
fn walk(dir: &Path, depth: usize, on_link: &mut dyn FnMut(&Path)) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            if depth > 0 {
                walk(&path, depth - 1, on_link);
            }
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
            on_link(&path);
        }
    }
}

/// `true` — ярлик був наш і значок змінено.
fn retheme_one(path: &Path, exe: &str, want: i32) -> bool {
    let file = crate::wide(&path.to_string_lossy());
    let saved = edit_link(&file, exe, want).unwrap_or(false);
    if saved {
        // SAFETY: рядок живий і закінчується нулем; Провідник оновить значок ярлика.
        unsafe { SHChangeNotify(SHCNE_UPDATEITEM as i32, SHCNF_PATHW, file.as_ptr().cast(), null()) };
    }
    saved
}

/// Where a shortcut leads; `None` for a broken or unreadable one, or one without a file (a URL).
pub fn target(link: &Path) -> Option<String> {
    let _com = Com::new()?;
    let file = crate::wide(&link.to_string_lossy());
    // SAFETY: the calls are on live COM interfaces created here; the buffer size is passed exactly.
    unsafe {
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistFile = shell.cast().ok()?;
        persist.Load(PCWSTR(file.as_ptr()), STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        shell.GetPath(&mut buf, null_mut::<WIN32_FIND_DATAW>(), 0).ok()?;
        Some(text_of(&buf)).filter(|path| !path.is_empty())
    }
}

/// Відкриває ярлик `file` (UTF-16 із нулем) і, якщо він веде на `exe`, а значок інший, ставить `want`.
fn edit_link(file: &[u16], exe: &str, want: i32) -> windows::core::Result<bool> {
    let target = norm(exe);
    // SAFETY: усі виклики — на живих інтерфейсах COM, створених тут; буфери мають розмір, який ми передаємо.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let persist: IPersistFile = link.cast()?;
        persist.Load(PCWSTR(file.as_ptr()), STGM_READWRITE)?;
        let mut buf = [0u16; 1024];
        link.GetPath(&mut buf, null_mut::<WIN32_FIND_DATAW>(), 0)?;
        if norm(&text_of(&buf)) != target {
            return Ok(false);
        }
        let mut icon_path = [0u16; 1024];
        let mut index = 0;
        link.GetIconLocation(&mut icon_path, &mut index)?;
        if index == want && norm(&text_of(&icon_path)) == target {
            return Ok(false);
        }
        let new_icon = crate::wide(exe);
        link.SetIconLocation(PCWSTR(new_icon.as_ptr()), want)?;
        persist.Save(PCWSTR(file.as_ptr()), true)?;
        Ok(true)
    }
}

// ---------------------------------------------------------------- у фоні

/// Остання не виконана вимога: якщо під час роботи прийшло кілька, лишається найновіша.
static PENDING: Mutex<Option<bool>> = Mutex::new(None);
static RUNNING: AtomicBool = AtomicBool::new(false);

fn put_request(slot: &Mutex<Option<bool>>, light: bool) {
    *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(light);
}

fn next_request(slot: &Mutex<Option<bool>>) -> Option<bool> {
    slot.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Міняє значок ярликів користувача у фоновому потоці (сканування «Пуску» не має гальмувати інтерфейс).
/// Вимоги, що надійшли під час роботи, зливаються в одну з найновішою темою.
pub fn retheme_in_background(light: bool) {
    put_request(&PENDING, light);
    if RUNNING.swap(true, Ordering::AcqRel) {
        return;
    }
    let spawned = std::thread::Builder::new().name("opti-shortcuts".into()).spawn(|| loop {
        while let Some(light) = next_request(&PENDING) {
            if let Ok(exe) = std::env::current_exe() {
                retheme(&user_dirs(), &exe, light);
            }
        }
        RUNNING.store(false, Ordering::Release);
        // Вимога могла прийти між останнім `next_request` і скиданням прапора.
        let missed = PENDING.lock().unwrap_or_else(|e| e.into_inner()).is_some();
        if !missed || RUNNING.swap(true, Ordering::AcqRel) {
            break;
        }
    });
    if spawned.is_err() {
        RUNNING.store(false, Ordering::Release);
    }
}

/// Перед виходом: дати фоновій заміні значків дописати ярлик (не довше `limit`). Інакше процес
/// міг би закінчитись посеред запису `.lnk` і лишити його пошкодженим.
pub fn wait_idle(limit: std::time::Duration) {
    let until = std::time::Instant::now() + limit;
    while RUNNING.load(Ordering::Acquire) && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;
    use std::time::Duration;

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    /// Тека, що видаляється разом зі значенням.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> TempDir {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("opti-lnk-test-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("тека");
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn make_link(path: &Path, target: &str) {
        let _com = Com::new().expect("COM");
        let file = crate::wide(&path.to_string_lossy());
        let target = crate::wide(target);
        // SAFETY: живі інтерфейси й рядки з нулем.
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).expect("ярлик");
            link.SetPath(PCWSTR(target.as_ptr())).expect("ціль");
            let persist: IPersistFile = link.cast().expect("IPersistFile");
            persist.Save(PCWSTR(file.as_ptr()), true).expect("збереження");
        }
    }

    fn icon_of(path: &Path) -> (String, i32) {
        let _com = Com::new().expect("COM");
        let file = crate::wide(&path.to_string_lossy());
        // SAFETY: живі інтерфейси, буфери з відомим розміром.
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).expect("ярлик");
            let persist: IPersistFile = link.cast().expect("IPersistFile");
            persist.Load(PCWSTR(file.as_ptr()), STGM_READWRITE).expect("читання");
            let mut buf = [0u16; 1024];
            let mut index = 0;
            link.GetIconLocation(&mut buf, &mut index).expect("значок");
            (text_of(&buf), index)
        }
    }

    fn exe() -> PathBuf {
        std::env::current_exe().expect("exe")
    }

    #[test]
    fn retheme_sets_icon_for_links_to_exe() {
        let dir = TempDir::new();
        let exe = exe();
        let exe_text = exe.to_string_lossy().into_owned();
        std::fs::create_dir_all(dir.0.join("sub")).expect("тека");
        make_link(&dir.0.join("a.lnk"), &exe_text);
        make_link(&dir.0.join("sub").join("b.LNK"), &exe_text.to_uppercase());
        assert_eq!(retheme(&[(dir.0.clone(), MAX_DEPTH)], &exe, true), 2);
        for name in ["a.lnk", r"sub\b.LNK"] {
            assert_eq!(icon_of(&dir.0.join(name)).1, ICON_LIGHT, "{name}");
        }
        assert_eq!(retheme(&[(dir.0.clone(), MAX_DEPTH)], &exe, false), 2);
        for name in ["a.lnk", r"sub\b.LNK"] {
            let (path, index) = icon_of(&dir.0.join(name));
            assert_eq!((norm(&path), index), (norm(&exe_text), ICON_DARK), "{name}");
        }
    }

    #[test]
    fn retheme_goes_no_deeper_than_asked() {
        let dir = TempDir::new();
        let exe = exe();
        let exe_text = exe.to_string_lossy().into_owned();
        std::fs::create_dir_all(dir.0.join("sub")).expect("тека");
        make_link(&dir.0.join("a.lnk"), &exe_text);
        make_link(&dir.0.join("sub").join("b.lnk"), &exe_text);
        // Як Робочий стіл: лише ярлики самої теки.
        assert_eq!(retheme(&[(dir.0.clone(), 0)], &exe, true), 1);
        assert_ne!(icon_of(&dir.0.join(r"sub\b.lnk")).1, ICON_LIGHT);
        assert_eq!(retheme(&[(dir.0.clone(), 1)], &exe, true), 1);
    }

    #[test]
    fn retheme_leaves_correct_links_alone() {
        let dir = TempDir::new();
        let exe = exe();
        let link = dir.0.join("a.lnk");
        make_link(&link, &exe.to_string_lossy());
        assert_eq!(retheme(&[(dir.0.clone(), MAX_DEPTH)], &exe, true), 1);
        let before = std::fs::metadata(&link).and_then(|m| m.modified()).expect("час");
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(retheme(&[(dir.0.clone(), MAX_DEPTH)], &exe, true), 0);
        let after = std::fs::metadata(&link).and_then(|m| m.modified()).expect("час");
        assert_eq!(before, after, "правильний ярлик не має переписуватись");
    }

    #[test]
    fn retheme_skips_foreign_and_broken_links() {
        let dir = TempDir::new();
        let exe = exe();
        make_link(&dir.0.join("other.lnk"), r"C:\Windows\notepad.exe");
        std::fs::write(dir.0.join("broken.lnk"), b"not a link").expect("файл");
        std::fs::write(dir.0.join("note.txt"), b"text").expect("файл");
        let before = icon_of(&dir.0.join("other.lnk"));
        assert_eq!(retheme(&[(dir.0.clone(), MAX_DEPTH)], &exe, true), 0);
        assert_eq!(icon_of(&dir.0.join("other.lnk")), before);
        assert_eq!(std::fs::read(dir.0.join("broken.lnk")).expect("файл"), b"not a link");
    }

    #[test]
    fn latest_request_wins() {
        let slot = Mutex::new(None);
        put_request(&slot, true);
        put_request(&slot, false);
        put_request(&slot, true);
        assert_eq!(next_request(&slot), Some(true));
        assert_eq!(next_request(&slot), None);
        put_request(&slot, false);
        put_request(&slot, true);
        put_request(&slot, false);
        assert_eq!(next_request(&slot), Some(false), "остання вимога перемагає");
    }
}
