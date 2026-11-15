//! Процеси: шлях до exe, час створення, пріоритет, опис файлу, активне вікно.

use crate::wide;
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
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
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::Threading::{
    GetPriorityClass, GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, SetPriorityClass, TerminateProcess,
    WaitForSingleObject, PROCESS_ACCESS_RIGHTS, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SET_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindow, GetWindowLongW, GetWindowRect, GetWindowTextLengthW,
    GetWindowThreadProcessId, IsWindowVisible, GWL_EXSTYLE, GW_OWNER, WS_EX_TOOLWINDOW,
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
    (!h.is_null()).then_some(Handle(h))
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

fn created_of(h: &Handle) -> Option<u64> {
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

/// Хто зараз на передньому плані. `hwnd` — вікно з події; `None` — запитати систему.
pub fn foreground(hwnd: Option<HWND>) -> Option<Foreground> {
    // SAFETY: прості виклики з локальними структурами; недійсне вікно дає нульові результати.
    unsafe {
        let hwnd = hwnd.unwrap_or_else(|| GetForegroundWindow());
        if hwnd.is_null() {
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
        let fullscreen = GetMonitorInfoW(monitor, &mut info) != 0 && {
            let m = info.rcMonitor;
            rect.left <= m.left && rect.top <= m.top && rect.right >= m.right && rect.bottom >= m.bottom
        };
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
            if IsWindowVisible(hwnd) != 0 && !tool && GetWindow(hwnd, GW_OWNER).is_null() && GetWindowTextLengthW(hwnd) > 0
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

/// Чи працює програма з таким шляхом; `Some((pid, created))` першого знайденого процесу.
pub fn running(path_wanted: &str) -> Option<(u32, u64)> {
    let low = path_wanted.replace('/', "\\").to_lowercase();
    let name = low.rsplit('\\').next().unwrap_or(&low).to_string();
    list().into_iter().filter(|(_, n)| *n == name).find_map(|(pid, _)| {
        let h = open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
        (exe_of(&h)?.to_lowercase() == low).then_some(())?;
        Some((pid, created_of(&h)?))
    })
}

/// Час створення процесу — щоб відрізнити його від нового з тим самим номером.
pub fn created(pid: u32) -> Option<u64> {
    created_of(&open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?)
}

/// Усі процеси: (pid, назва exe в нижньому регістрі).
pub fn list() -> Vec<(u32, String)> {
    let mut out = Vec::new();
    // SAFETY: знімок закривається через Handle; структура ініціалізована з правильним dwSize.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let snap = Handle(snap);
        let mut e: PROCESSENTRY32W = zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap.0, &mut e) != 0;
        while more {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            out.push((e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..len]).to_lowercase()));
            more = Process32NextW(snap.0, &mut e) != 0;
        }
    }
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

/// Знімок усіх процесів: ім'я з Toolhelp, решта — з відкритого процесу. Те, що не відкрилося
/// (чужі й захищені), має `created`, `cpu_time` і `memory` рівні 0 та `path = None`.
/// «System Idle Process» (pid 0) пропускається.
pub fn snapshot() -> Vec<opti_core::system::procs::Sample> {
    use opti_core::system::procs::Sample;
    list()
        .into_iter()
        .filter(|(pid, _)| *pid != 0)
        .map(|(pid, name)| {
            let mut s = Sample { pid, created: 0, name, path: None, cpu_time: 0, memory: 0 };
            if let Some(h) = open(pid, PROCESS_QUERY_LIMITED_INFORMATION) {
                s.created = created_of(&h).unwrap_or_default();
                s.path = exe_of(&h);
                s.cpu_time = cpu_time_of(&h).unwrap_or_default();
                s.memory = memory_of(&h).unwrap_or_default();
            }
            s
        })
        .collect()
}

/// Час процесора (ядро + користувач), одиниці 100 нс.
fn cpu_time_of(h: &Handle) -> Option<u64> {
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    // SAFETY: усі чотири FILETIME — локальні змінні.
    unsafe {
        let (mut c, mut e, mut k, mut u): (FILETIME, FILETIME, FILETIME, FILETIME) = zeroed();
        (GetProcessTimes(h.0, &mut c, &mut e, &mut k, &mut u) != 0).then(|| ticks(k) + ticks(u))
    }
}

/// Робочий набір, байти.
fn memory_of(h: &Handle) -> Option<u64> {
    // SAFETY: структура ініціалізована нулями з правильним cb.
    unsafe {
        let mut m: PROCESS_MEMORY_COUNTERS = zeroed();
        m.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        (K32GetProcessMemoryInfo(h.0, &mut m, m.cb) != 0).then_some(m.WorkingSetSize as u64)
    }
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

/// Лише опис файлу (FileDescription), без назви продукту: інакше багато системних програм
/// звалися б однаково — «Microsoft® Windows® Operating System».
pub fn file_description(path: &str) -> Option<String> {
    version_text(path, &["FileDescription"])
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
        let (pid, _) = running(&me).expect("свій процес працює");
        assert!(path(pid).is_some_and(|p| p.eq_ignore_ascii_case(&me)));
        assert!(running(r"C:\no\such\program.exe").is_none());
        // Список вікон не містить самої програми й системних програм.
        let windows = windowed();
        assert!(windows.iter().all(|p| !p.eq_ignore_ascii_case(&me)));
    }

    #[test]
    fn system_files_have_a_description() {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
        let d = describe(&format!(r"{windir}\notepad.exe"));
        assert!(d.is_some_and(|d| !d.is_empty()));
        assert!(describe(r"C:\no\such.exe").is_none());
    }

    #[test]
    fn snapshot_sees_this_process_with_memory_and_cpu_time() {
        let me = std::process::id();
        let all = snapshot();
        let s = all.iter().find(|s| s.pid == me).expect("свій процес у знімку");
        assert!(s.memory > 0);
        assert!(s.created != 0);
        assert_eq!(Some(s.created), created(me), "той самий запис часу створення");
        assert!(s.path.as_deref().is_some_and(|p| p.to_lowercase().ends_with(".exe")));
    }

    #[test]
    fn file_description_has_no_product_name_fallback() {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
        let cmd = format!(r"{windir}\System32\cmd.exe");
        let d = file_description(&cmd).expect("опис cmd.exe");
        assert!(!d.is_empty());
        assert!(!d.contains("Operating System"), "назва продукту, а не опис файлу: {d}");
        assert!(file_description(r"C:\no\such.exe").is_none());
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
