//! Процеси: шлях до exe, час створення, пріоритет, опис файлу, активне вікно.

use crate::wide;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, FILETIME, HANDLE, HWND,
    INVALID_HANDLE_VALUE, LPARAM, RECT, WAIT_OBJECT_0,
};
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    GetPriorityClass, GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, SetPriorityClass, TerminateProcess,
    WaitForSingleObject, PROCESS_ACCESS_RIGHTS, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SET_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindow, GetWindowLongW, GetWindowRect, GetWindowTextLengthW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, GWL_EXSTYLE, GWL_STYLE, GW_OWNER, WS_EX_TOOLWINDOW,
    WS_THICKFRAME,
};

/// Дескриптор, який закривається сам.
pub(crate) struct Handle(pub(crate) HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: дескриптор відкрито нами й закривається рівно один раз.
        unsafe { CloseHandle(self.0) };
    }
}

pub(crate) fn open(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> Option<Handle> {
    // SAFETY: звичайний виклик; нульовий результат — немає доступу або процесу.
    let h = unsafe { OpenProcess(access, 0, pid) };
    (!h.is_null()).then(|| Handle(h))
}

/// Чи лежить шлях (у будь-якому регістрі) всередині теки `dir_lower` (уже в нижньому регістрі).
/// Порівнюється з кінцевим `\`, щоб `C:\WindowsGames` не вважалось текою `C:\Windows`.
fn in_dir(path: &str, dir_lower: &str) -> bool {
    let prefix = format!("{}\\", dir_lower.trim_end_matches('\\'));
    path.to_lowercase().starts_with(&prefix)
}

fn exe_of(h: &Handle) -> Option<String> {
    /// ERROR_INSUFFICIENT_BUFFER: буфер замалий для шляху.
    const TOO_SMALL: u32 = 122;
    let mut size = 1024usize;
    loop {
        let mut buf = vec![0u16; size];
        let mut len = buf.len() as u32;
        // SAFETY: буфер і його довжина передаються разом.
        let ok = unsafe { QueryFullProcessImageNameW(h.0, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) };
        if ok != 0 {
            return Some(String::from_utf16_lossy(&buf[..len as usize]));
        }
        // SAFETY: читає код помилки поточного потоку.
        if unsafe { GetLastError() } != TOO_SMALL || size >= 32_768 {
            return None;
        }
        size *= 2;
    }
}

pub(crate) fn created_of(h: &Handle) -> Option<u64> {
    // SAFETY: усі чотири FILETIME — локальні змінні.
    unsafe {
        let (mut c, mut e, mut k, mut u): (FILETIME, FILETIME, FILETIME, FILETIME) = zeroed();
        (GetProcessTimes(h.0, &mut c, &mut e, &mut k, &mut u) != 0)
            .then(|| (u64::from(c.dwHighDateTime) << 32) | u64::from(c.dwLowDateTime))
    }
}

/// Процес на передньому плані.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Foreground {
    pub pid: u32,
    pub created: u64,
    pub path: String,
    /// Вікно закриває весь монітор (повноекранна гра чи відео).
    pub fullscreen: bool,
}

/// Чи закриває вікно весь монітор. Звичайне розгорнуте вікно (`maximized`, з рамкою) — не гра на весь
/// екран: без панелі завдань на моніторі його рамка теж виходить за край.
fn fills_screen(window: &RECT, screen: &RECT, maximized: bool) -> bool {
    !maximized
        && window.left <= screen.left
        && window.top <= screen.top
        && window.right >= screen.right
        && window.bottom >= screen.bottom
}

/// Хто зараз на передньому плані. `hwnd` — вікно з події; `None` — запитати систему.
/// Згорнуте вікно — `None`: повноекранна гра, згорнута через Alt+Tab, забирає собі фокус,
/// а на екрані лишається інше вікно.
pub fn foreground(hwnd: Option<HWND>) -> Option<Foreground> {
    // SAFETY: прості виклики з локальними структурами; недійсне вікно дає нульові результати.
    unsafe {
        let hwnd = hwnd.unwrap_or_else(|| GetForegroundWindow());
        if hwnd.is_null() || IsIconic(hwnd) != 0 {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let h = open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
        let path = exe_of(&h)?;
        let created = created_of(&h).unwrap_or_default();
        let mut rect: RECT = zeroed();
        GetWindowRect(hwnd, &mut rect);
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let maximized = IsZoomed(hwnd) != 0 && GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_THICKFRAME != 0;
        let fullscreen = GetMonitorInfoW(monitor, &mut info) != 0 && fills_screen(&rect, &info.rcMonitor, maximized);
        Some(Foreground { pid, created, path, fullscreen })
    }
}

/// Шлях до exe процесу.
pub fn path(pid: u32) -> Option<String> {
    exe_of(&open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?)
}

/// Програми з видимими вікнами (як на панелі завдань): шляхи без повторів, у порядку
/// вікон зверху вниз. Системні програми з теки Windows і сама Opti — не в списку.
pub fn windowed() -> Vec<String> {
    unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: lparam — вказівник на Vec<u32>, переданий нижче, живий на час EnumWindows.
        let pids = unsafe { &mut *(lparam as *mut Vec<u32>) };
        // SAFETY: прості запити до вікна.
        unsafe {
            let tool = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0;
            if IsWindowVisible(hwnd) != 0
                && !tool
                && GetWindow(hwnd, GW_OWNER).is_null()
                && GetWindowTextLengthW(hwnd) > 0
            {
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, &mut pid);
                pids.push(pid);
            }
        }
        1
    }
    let mut pids: Vec<u32> = Vec::new();
    // SAFETY: зворотний виклик отримує вказівник на локальний вектор.
    unsafe { EnumWindows(Some(collect), &mut pids as *mut Vec<u32> as LPARAM) };
    let windows_dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase();
    let me = std::process::id();
    let mut out: Vec<String> = Vec::new();
    for pid in pids {
        if pid == me {
            continue;
        }
        let Some(p) = path(pid) else { continue };
        let low = p.to_lowercase();
        if in_dir(&p, &windows_dir) || out.iter().any(|o| o.to_lowercase() == low) {
            continue;
        }
        out.push(p);
    }
    out
}

/// Процес правила серед уже отриманого `list()`, навіть якщо оновлення змінило теку версії.
pub fn running_in(all: &[(u32, String)], path_wanted: &str) -> Option<(u32, u64)> {
    let low = path_wanted.replace('/', "\\").to_lowercase();
    let name = low.rsplit('\\').next().unwrap_or(&low);
    all.iter().filter(|(_, n)| n == name).find_map(|(pid, _)| {
        let pid = *pid;
        let h = open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
        opti_core::play::rules::same_app(&exe_of(&h)?, &low).then_some(())?;
        Some((pid, created_of(&h)?))
    })
}

/// Усі процеси саме цього exe серед уже отриманого `list()`.
pub fn instances(all: &[(u32, String)], path_wanted: &str) -> Vec<(u32, u64)> {
    let low = path_wanted.replace('/', "\\").to_lowercase();
    let name = low.rsplit('\\').next().unwrap_or(&low);
    let of = |pid| {
        let h = open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
        (exe_of(&h)?.to_lowercase() == low).then_some(())?;
        Some((pid, created_of(&h)?))
    };
    all.iter().filter(|(_, n)| n == name).filter_map(|(pid, _)| of(*pid)).collect()
}

/// Час створення процесу — щоб відрізнити його від нового з тим самим номером.
pub fn created(pid: u32) -> Option<u64> {
    created_of(&open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?)
}

/// Чи запустив цей процес той самий exe: батько ще живий, створений раніше за нас і запущений
/// з того самого файлу. Так процес з правами (через UAC його батьком лишається той, хто просив)
/// відрізняє запит самої Opti від запуску будь-якою іншою програмою.
pub fn started_by_same_exe() -> bool {
    let me = std::process::id();
    let Some(parent) = parent_of(me) else { return false };
    let Some(own) = open(me, PROCESS_QUERY_LIMITED_INFORMATION) else { return false };
    // Батька з іншого облікового запису (UAC з паролем іншого адміністратора) адміністратор
    // відкриває лише з правом налагодження.
    let Some(theirs) = open(parent, PROCESS_QUERY_LIMITED_INFORMATION)
        .or_else(|| enable_debug_privilege().then(|| open(parent, PROCESS_QUERY_LIMITED_INFORMATION)).flatten())
    else {
        return false;
    };
    // Номер батька міг дістатися новому процесу: той створено вже після нас.
    let older = matches!((created_of(&theirs), created_of(&own)), (Some(p), Some(c)) if p < c);
    let file = |h: &Handle| exe_of(h).and_then(|p| std::fs::canonicalize(p).ok());
    older && file(&own).is_some_and(|own| file(&theirs) == Some(own))
}

/// Номер батьківського процесу.
fn parent_of(pid: u32) -> Option<u32> {
    let mut parent = None;
    each_process(|e| {
        if e.th32ProcessID == pid {
            parent = Some(e.th32ParentProcessID);
        }
    });
    parent
}

/// Вмикає право налагодження (`SeDebugPrivilege`), якщо воно є в маркері процесу.
fn enable_debug_privilege() -> bool {
    use windows_sys::Win32::Security::{
        AdjustTokenPrivileges, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    let name = wide("SeDebugPrivilege");
    // SAFETY: маркер закривається через Handle; структура й рядок живі до кінця викликів.
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &mut token) == 0 {
            return false;
        }
        let token = Handle(token);
        let mut state: TOKEN_PRIVILEGES = zeroed();
        state.PrivilegeCount = 1;
        state.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        if LookupPrivilegeValueW(null(), name.as_ptr(), &mut state.Privileges[0].Luid) == 0 {
            return false;
        }
        // Успіх виклику ще не означає, що право ввімкнено: тоді GetLastError — ERROR_NOT_ALL_ASSIGNED.
        AdjustTokenPrivileges(token.0, 0, &state, 0, null_mut(), null_mut()) != 0 && GetLastError() == 0
    }
}

/// Обходить усі процеси знімком системи.
fn each_process(mut f: impl FnMut(&PROCESSENTRY32W)) {
    // SAFETY: знімок закривається через Handle; структура ініціалізована з правильним dwSize.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return;
        }
        let snap = Handle(snap);
        let mut e: PROCESSENTRY32W = zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap.0, &mut e) != 0;
        while more {
            f(&e);
            more = Process32NextW(snap.0, &mut e) != 0;
        }
    }
}

/// Усі процеси: (pid, назва exe в нижньому регістрі).
pub fn list() -> Vec<(u32, String)> {
    let mut out = Vec::new();
    each_process(|e| {
        let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
        out.push((e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..len]).to_lowercase()));
    });
    out
}

/// Результат завершення групи процесів.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Ended {
    /// Процес справді зник.
    pub ended: usize,
    /// Відмовлено в доступі (процеси адміністратора чи інших користувачів).
    pub denied: usize,
    /// Інша помилка або процес не зник за відведений час.
    pub failed: usize,
}

/// Завершує процеси (pid, created): лише ті, чий час створення збігається; чекає до `wait_ms`
/// сумарно, поки вони зникнуть. Процес, що вже зник або має інший час створення (номер
/// дістався іншому), не рахується ніде; процес, що вийшов сам до завершення, — `ended`.
pub fn terminate(pids: &[(u32, u64)], wait_ms: u32) -> Ended {
    let mut out = Ended::default();
    let mut waiting: Vec<Handle> = Vec::new();
    for &(pid, created) in pids {
        // Час створення 0 — процес не відкрився при вимірі (чужий чи захищений): не завершуємо
        // ніколи, бо не перевірити, що це той самий процес. Для людини це — відмова.
        if created == 0 {
            out.denied += 1;
            continue;
        }
        let Some(h) = open(pid, PROCESS_TERMINATE | PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION) else {
            // SAFETY: читає код помилки поточного потоку.
            match unsafe { GetLastError() } {
                ERROR_ACCESS_DENIED => out.denied += 1,
                // Такого pid уже немає — процес зник сам.
                ERROR_INVALID_PARAMETER => {}
                _ => out.failed += 1,
            }
            continue;
        };
        if created_of(&h) != Some(created) {
            continue;
        }
        // Процес уже вийшов (дескриптор ще живий): TerminateProcess відмовив би, а це не відмова.
        // SAFETY: дескриптор із правом SYNCHRONIZE; нульове очікування лише перевіряє стан.
        if unsafe { WaitForSingleObject(h.0, 0) } == WAIT_OBJECT_0 {
            out.ended += 1;
            continue;
        }
        // SAFETY: дескриптор із правом PROCESS_TERMINATE.
        if unsafe { TerminateProcess(h.0, 1) } != 0 {
            waiting.push(h);
        // SAFETY: читає код помилки поточного потоку.
        } else if unsafe { GetLastError() } == ERROR_ACCESS_DENIED {
            out.denied += 1;
        } else {
            out.failed += 1;
        }
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(u64::from(wait_ms));
    for h in waiting {
        let left = deadline.saturating_duration_since(std::time::Instant::now()).as_millis() as u32;
        // SAFETY: дескриптор із правом SYNCHRONIZE.
        if unsafe { WaitForSingleObject(h.0, left) } == WAIT_OBJECT_0 {
            out.ended += 1;
        } else {
            out.failed += 1;
        }
    }
    out
}

/// Поточний клас пріоритету й час створення процесу.
pub fn priority(pid: u32) -> Option<(u32, u64)> {
    let h = open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    // SAFETY: дескриптор чинний.
    let class = unsafe { GetPriorityClass(h.0) };
    (class != 0).then_some(())?;
    Some((class, created_of(&h)?))
}

/// Змінює пріоритет, лише якщо це досі той самий процес (`created`). Процеси інших
/// користувачів і адміністратора відмовлять — це нормально, їх пропускаємо.
pub fn set_priority(pid: u32, created: u64, class: u32) -> bool {
    let Some(h) = open(pid, PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION) else { return false };
    if created_of(&h) != Some(created) {
        return false;
    }
    // SAFETY: дескриптор із правом PROCESS_SET_INFORMATION.
    unsafe { SetPriorityClass(h.0, class) != 0 }
}

/// Опис файлу з його версії («Counter-Strike 2»), інакше назва продукту, якщо є.
pub fn describe(path: &str) -> Option<String> {
    version_text(path, &["FileDescription", "ProductName"])
}

/// Перше непорожнє з полів `fields` у версії файлу (перший переклад).
fn version_text(path: &str, fields: &[&str]) -> Option<String> {
    let file = wide(path);
    // SAFETY: буфер версії розміром, який назвала система; вказівники з VerQueryValueW
    // ведуть усередину цього буфера й живуть, поки живе він.
    unsafe {
        let size = GetFileVersionInfoSizeW(file.as_ptr(), null_mut());
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(file.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        // Мова й кодування першого перекладу.
        let mut ptr = null_mut();
        let mut len = 0u32;
        if VerQueryValueW(data.as_ptr().cast(), wide("\\VarFileInfo\\Translation").as_ptr(), &mut ptr, &mut len) == 0
            || len < 4
        {
            return None;
        }
        let pair = std::slice::from_raw_parts(ptr as *const u16, 2);
        for field in fields {
            let key = format!("\\StringFileInfo\\{:04x}{:04x}\\{field}", pair[0], pair[1]);
            let mut text = null_mut();
            let mut chars = 0u32;
            if VerQueryValueW(data.as_ptr().cast(), wide(&key).as_ptr(), &mut text, &mut chars) != 0 && chars > 1 {
                let s = String::from_utf16_lossy(std::slice::from_raw_parts(text as *const u16, chars as usize - 1));
                let s = s.trim().to_string();
                if !s.is_empty() {
                    return Some(s);
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_open_preserves_last_error() {
        let process = open(0, PROCESS_QUERY_LIMITED_INFORMATION);
        // SAFETY: читаємо помилку цього потоку одразу після OpenProcess.
        let error = unsafe { GetLastError() };
        assert!(process.is_none());
        assert_eq!(error, ERROR_INVALID_PARAMETER);
    }

    /// Цей тест, запущений тестом-батьком у дочірньому процесі.
    const CHILD: &str = "OPTI_TEST_PARENT_CHILD";

    /// Відкриває на робочому столі «Таблицю символів», тому лише вручну: `--ignored`.
    #[test]
    #[ignore]
    fn minimized_window_is_not_the_front() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_RESTORE};
        unsafe extern "system" fn find(hwnd: HWND, lparam: LPARAM) -> BOOL {
            // SAFETY: lparam — (pid, знайдене вікно), живе на час EnumWindows.
            let (pid, found) = unsafe { &mut *(lparam as *mut (u32, HWND)) };
            let mut owner = 0u32;
            // SAFETY: прості запити до вікна.
            unsafe {
                GetWindowThreadProcessId(hwnd, &mut owner);
                if owner == *pid && IsWindowVisible(hwnd) != 0 && GetWindow(hwnd, GW_OWNER).is_null() {
                    *found = hwnd;
                    return 0;
                }
            }
            1
        }
        let mut child =
            std::process::Command::new("cmd").args(["/c", "start", "/min", "/wait", "charmap"]).spawn().expect("cmd");
        let mut window: (u32, HWND) = (0, null_mut());
        for _ in 0..50 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            window.0 = list().into_iter().find(|(_, n)| n == "charmap.exe").map(|(p, _)| p).unwrap_or_default();
            // SAFETY: зворотний виклик отримує вказівник на локальну пару.
            unsafe { EnumWindows(Some(find), &mut window as *mut (u32, HWND) as LPARAM) };
            // «start /min» згортає вікно вже після появи — чекаємо, поки згорнеться.
            // SAFETY: простий запит до вікна; нульове вікно дає нуль.
            if !window.1.is_null() && unsafe { IsIconic(window.1) } != 0 {
                break;
            }
        }
        let (pid, hwnd) = window;
        assert!(!hwnd.is_null(), "вікно charmap");
        let minimized = foreground(Some(hwnd));
        // SAFETY: вікно іншого процесу, лише розгортаємо.
        unsafe { ShowWindow(hwnd, SW_RESTORE) };
        std::thread::sleep(std::time::Duration::from_millis(300));
        let restored = foreground(Some(hwnd));
        if let Some(h) = open(pid, PROCESS_TERMINATE) {
            // SAFETY: власний тестовий процес charmap.
            unsafe { TerminateProcess(h.0, 0) };
        }
        let _ = child.wait();
        assert_eq!(minimized, None, "згорнуте вікно не на передньому плані");
        assert!(restored.as_ref().is_some_and(|f| f.path.to_lowercase().ends_with("charmap.exe")), "{restored:?}");
    }

    #[test]
    fn only_a_parent_running_the_same_exe_counts() {
        // Свій код виходу: нуль означав би й «тест не знайдено за назвою».
        const SAW_PARENT: i32 = 42;
        if std::env::var_os(CHILD).is_some() {
            std::process::exit(if started_by_same_exe() { SAW_PARENT } else { 1 });
        }
        assert!(!started_by_same_exe(), "the tests are started by cargo, not by themselves");
        let exe = std::env::current_exe().expect("exe");
        let status = std::process::Command::new(exe)
            .args(["--exact", "procs::tests::only_a_parent_running_the_same_exe_counts", "--quiet"])
            .env(CHILD, "1")
            .status()
            .expect("child");
        assert_eq!(status.code(), Some(SAW_PARENT), "the child saw no parent running the same exe");
    }

    #[test]
    fn windows_dir_prefix_respects_component_boundary() {
        assert!(in_dir(r"C:\Windows\x.exe", r"c:\windows"));
        assert!(in_dir(r"c:\WINDOWS\System32\a.exe", r"c:\windows"));
        assert!(!in_dir(r"C:\WindowsGames\x.exe", r"c:\windows"));
        assert!(in_dir(r"C:\Windows\x.exe", r"c:\windows\"));
    }

    #[test]
    fn own_process_is_listed_with_priority() {
        let me = std::process::id();
        assert!(list().iter().any(|(pid, _)| *pid == me));
        let (class, created) = priority(me).expect("пріоритет свого процесу");
        assert!(class != 0 && created != 0);
        // Той самий клас — нічого не змінює, але перевіряє шлях виклику.
        assert!(set_priority(me, created, class));
        assert!(!set_priority(me, created + 1, class), "інший час створення — інший процес");
    }

    #[test]
    fn own_exe_is_found_running_by_path() {
        let me = std::env::current_exe().expect("шлях").to_string_lossy().into_owned();
        let all = list();
        let (pid, _) = running_in(&all, &me).expect("свій процес працює");
        assert!(path(pid).is_some_and(|p| p.eq_ignore_ascii_case(&me)));
        assert!(running_in(&all, r"C:\no\such\program.exe").is_none());
        // Список вікон не містить самої програми й системних програм.
        let windows = windowed();
        assert!(windows.iter().all(|p| !p.eq_ignore_ascii_case(&me)));
    }

    #[test]
    fn every_process_of_the_exe_is_found() {
        let me = std::env::current_exe().expect("шлях").to_string_lossy().to_uppercase();
        let own = (std::process::id(), created(std::process::id()).expect("час"));
        assert!(instances(&list(), &me).contains(&own));
        assert!(instances(&list(), r"C:\no\such\program.exe").is_empty());
    }

    #[test]
    fn an_ordinary_maximized_window_is_not_fullscreen() {
        let rect = |left, top, right, bottom| RECT { left, top, right, bottom };
        let screen = rect(1920, 0, 3840, 1080);
        // The second monitor without a taskbar: the frame of a maximized window goes past the edges.
        assert!(!fills_screen(&rect(1912, -8, 3848, 1088), &screen, true));
        assert!(fills_screen(&screen, &screen, false), "a borderless game");
        assert!(!fills_screen(&rect(1920, 0, 3840, 1040), &screen, false));
    }

    #[test]
    fn system_files_have_a_description() {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
        let d = describe(&format!(r"{windir}\notepad.exe"));
        assert!(d.is_some_and(|d| !d.is_empty()));
        assert!(describe(r"C:\no\such.exe").is_none());
    }

    #[test]
    fn terminate_ends_a_child_and_ignores_a_reused_pid() {
        use std::process::{Command, Stdio};
        // `ping` напряму, без `cmd /c`: завершення дочірнього не лишає сироти.
        let mut child = Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("запуск дочірнього процесу");
        let pid = child.id();
        let result = std::panic::catch_unwind(|| {
            let made = created(pid).expect("час створення дочірнього");
            assert_eq!(terminate(&[(pid, made + 1)], 500), Ended::default());
            assert!(created(pid).is_some(), "процес з іншим часом створення не чіпаємо");
            // Час створення невідомий (процес не відкрився при вимірі) — відмова, процес живий.
            assert_eq!(terminate(&[(pid, 0)], 500), Ended { denied: 1, ..Ended::default() });
            assert!(created(pid).is_some(), "процес з невідомим часом створення не чіпаємо");
            assert_eq!(terminate(&[(pid, made)], 3000).ended, 1);
        });
        let waited = child.try_wait();
        let _ = child.kill();
        let _ = child.wait();
        if let Err(e) = result {
            std::panic::resume_unwind(e);
        }
        assert!(matches!(waited, Ok(Some(_))), "дочірній процес завершено");
    }
}
