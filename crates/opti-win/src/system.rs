//! Дрібні системні речі: DPI, реєстр, одна копія програми, запуск із правами.

use crate::wide;
use std::mem::{size_of, zeroed};
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
use windows_sys::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, GetExitCodeProcess, SetProcessWorkingSetSize, WaitForSingleObject,
};
use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows_sys::Win32::UI::Shell::{ShellExecuteExW, ShellExecuteW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};

const RRF_SUBKEY_WOW6464KEY: u32 = 0x0001_0000;
const RRF_SUBKEY_WOW6432KEY: u32 = 0x0002_0000;
const SW_HIDE: i32 = 0;
const SW_SHOWNORMAL: i32 = 1;

/// Чи запущено з правами адміністратора.
pub fn is_admin() -> bool {
    // SAFETY: функція без параметрів.
    unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
}

/// Поточна година за місцевим часом (0–23).
pub fn local_hour() -> u32 {
    // SAFETY: структура заповнюється функцією.
    unsafe {
        let mut time: windows_sys::Win32::Foundation::SYSTEMTIME = zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut time);
        u32::from(time.wHour)
    }
}

/// Зсув місцевого часу від UTC зараз (з урахуванням літнього часу), у секундах.
pub fn utc_offset_secs() -> i32 {
    use windows_sys::Win32::Foundation::FILETIME;
    let ticks = |t: FILETIME| (i64::from(t.dwHighDateTime) << 32) | i64::from(t.dwLowDateTime);
    // SAFETY: обидві структури локальні й заповнюються функціями.
    let (utc, local, ok) = unsafe {
        let (mut utc, mut local): (FILETIME, FILETIME) = (zeroed(), zeroed());
        windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime(&mut utc);
        let ok = windows_sys::Win32::Storage::FileSystem::FileTimeToLocalFileTime(&utc, &mut local);
        (utc, local, ok)
    };
    if ok == 0 {
        return 0;
    }
    // Одиниці FILETIME — 100 нс; зсув кратний хвилині.
    let secs = (ticks(local) - ticks(utc)) / 10_000_000;
    i32::try_from((secs as f64 / 60.0).round() as i64 * 60).unwrap_or(0)
}

/// Місцевий час для імен файлів: `РРРРММДД-ГГХХСС`.
pub fn local_stamp() -> String {
    // SAFETY: структура заповнюється функцією.
    let t = unsafe {
        let mut time: windows_sys::Win32::Foundation::SYSTEMTIME = zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut time);
        time
    };
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// Чітке зображення на моніторах із масштабом. Викликати до створення вікон.
pub fn init_dpi() {
    // SAFETY: виклик без вказівників; помилка (старіша Windows) нічого не ламає.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// Чи має вікно недійсну область — тобто система просить перемалювати його (WM_PAINT після
/// згортання, перекриття, виходу за край екрана). Власні перемальовування (`RDW_INTERNALPAINT`)
/// області не мають. Викликати до того, як обробку WM_PAINT завершено (`DefWindowProcW`).
pub fn has_update_region(hwnd: isize) -> bool {
    // SAFETY: дескриптор лише читається; нечинний дескриптор дає 0, а не збій.
    unsafe { windows_sys::Win32::Graphics::Gdi::GetUpdateRect(hwnd as _, null_mut(), 0) != 0 }
}

/// Бібліотеки відтепер шукаються лише в System32 (захист від підміни DLL поруч з exe). Збірка GNU не
/// має `/DEPENDENTLOADFLAG`, тож це робиться під час запуску. Збій ігнорується: без цього програма працює.
pub fn restrict_dll_search() {
    // SAFETY: виклик без вказівників; змінює лише пошук наступних завантажень DLL.
    unsafe {
        windows_sys::Win32::System::LibraryLoader::SetDefaultDllDirectories(
            windows_sys::Win32::System::LibraryLoader::LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
    }
}

/// Віддає системі пам'ять, якою процес зараз не користується. Викликається, коли
/// вікно вивантажено й програма лишається в треї: сторінки повернуться самі, щойно
/// знадобляться.
pub fn trim_memory() {
    // SAFETY: псевдодескриптор поточного процесу завжди чинний; пара (-1, -1) — документований
    // спосіб попросити систему стиснути робочий набір.
    unsafe {
        SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

/// Рядкове значення з HKLM. `view32` — читати 32-бітне представлення реєстру.
pub fn read_hklm_string(subkey: &str, value: &str, view32: bool) -> Option<String> {
    let (subkey, value) = (wide(subkey), wide(value));
    let flags = RRF_RT_REG_SZ | if view32 { RRF_SUBKEY_WOW6432KEY } else { RRF_SUBKEY_WOW6464KEY };
    // SAFETY: усі вказівники — на живі локальні буфери; розмір буфера передається точно.
    unsafe {
        let mut bytes: u32 = 0;
        let status = RegGetValueW(
            HKEY_LOCAL_MACHINE,
            subkey.as_ptr(),
            value.as_ptr(),
            flags,
            null_mut(),
            null_mut(),
            &mut bytes,
        );
        if status != ERROR_SUCCESS || bytes == 0 {
            return None;
        }
        let mut buf = vec![0u16; (bytes as usize).div_ceil(2) + 1];
        let mut bytes = (buf.len() * 2) as u32;
        let status = RegGetValueW(
            HKEY_LOCAL_MACHINE,
            subkey.as_ptr(),
            value.as_ptr(),
            flags,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut bytes,
        );
        if status != ERROR_SUCCESS {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }
}

/// `true`, якщо це перша копія програми. М'ютекс живе до завершення процесу.
pub fn single_instance(name: &str) -> bool {
    let name = wide(name);
    // SAFETY: ім'я — живий буфер із нулем наприкінці; дескриптор навмисно не закриваємо.
    unsafe {
        let handle = CreateMutexW(null(), 0, name.as_ptr());
        !handle.is_null() && GetLastError() != ERROR_ALREADY_EXISTS
    }
}

/// Відкриває посилання чи файл у типовій програмі.
pub fn open(target: &str) -> bool {
    let (verb, target) = (wide("open"), wide(target));
    // SAFETY: рядки живі до завершення виклику.
    unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), target.as_ptr(), null(), null(), SW_SHOWNORMAL) as usize > 32 }
}

/// Як [`open`], але програма стартує з робочою текою `dir`: DeviceSelector шукає плагіни Qt
/// відносно неї й без цього падає з «no Qt platform plugin could be initialized».
pub fn open_in(target: &str, dir: &str) -> bool {
    let (verb, target, dir) = (wide("open"), wide(target), wide(dir));
    // SAFETY: рядки живі до завершення виклику.
    unsafe {
        ShellExecuteW(null_mut(), verb.as_ptr(), target.as_ptr(), null(), dir.as_ptr(), SW_SHOWNORMAL) as usize > 32
    }
}

/// Відкриває теку файлу в Провіднику з виділеним файлом.
pub fn reveal(path: &str) -> bool {
    let (verb, exe, params) = (wide("open"), wide("explorer.exe"), wide(&format!("/select,\"{path}\"")));
    // SAFETY: рядки живі до завершення виклику.
    unsafe {
        ShellExecuteW(null_mut(), verb.as_ptr(), exe.as_ptr(), params.as_ptr(), null(), SW_SHOWNORMAL) as usize > 32
    }
}

/// Значення `timeout_ms` «чекати без обмеження» (`INFINITE`).
pub const WAIT_FOREVER: u32 = 0xFFFF_FFFF;

/// Запускає програму з правами адміністратора (запит UAC) і чекає завершення, але не довше
/// `timeout_ms`. Повертає код виходу або `None`, якщо користувач відмовився чи запуск не вдався.
pub fn run_elevated(exe: &str, params: &str, timeout_ms: u32) -> Option<u32> {
    match launch_elevated(exe, params, timeout_ms) {
        Launch::Exited(code) => Some(code),
        Launch::Cancelled | Launch::Failed(_) => None,
    }
}

/// Підсумок [`launch_elevated`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Launch {
    /// Процес завершився (або минув тайм-аут) з цим кодом.
    Exited(u32),
    /// Користувач відмовився в запиті UAC.
    Cancelled,
    /// Запустити не вдалося з іншої причини (код `GetLastError`).
    Failed(u32),
}

/// Помилка `ShellExecuteExW` → підсумок: лише `ERROR_CANCELLED` (1223) — відмова в UAC.
fn launch_error(code: u32) -> Launch {
    const ERROR_CANCELLED: u32 = 1223;
    if code == ERROR_CANCELLED {
        Launch::Cancelled
    } else {
        Launch::Failed(code)
    }
}

/// Як [`run_elevated`], але відмову в UAC відрізняє від інших збоїв запуску.
pub fn launch_elevated(exe: &str, params: &str, timeout_ms: u32) -> Launch {
    let (verb, exe, params) = (wide("runas"), wide(exe), wide(params));
    // SAFETY: структура повністю ініціалізована, рядки живі; дескриптор процесу закривається.
    unsafe {
        let mut info: SHELLEXECUTEINFOW = zeroed();
        info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS;
        info.lpVerb = verb.as_ptr();
        info.lpFile = exe.as_ptr();
        info.lpParameters = params.as_ptr();
        info.nShow = SW_HIDE;
        if ShellExecuteExW(&mut info) == 0 {
            return launch_error(GetLastError());
        }
        if info.hProcess.is_null() {
            return Launch::Failed(0);
        }
        WaitForSingleObject(info.hProcess, timeout_ms);
        let mut code: u32 = 1;
        GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
        Launch::Exited(code)
    }
}

/// Дає поточному користувачу право змінювати файли в теці (один запит UAC).
///
/// Потрібно один раз для теки `config` Equalizer APO: після цього пресети
/// перемикаються без запитів. Повертає `None`, якщо користувач відмовився,
/// `Some(false)` — якщо права змінити не вдалося.
pub fn grant_modify(dir: &Path) -> Option<bool> {
    let dir = dir.to_string_lossy();
    let dir = dir.trim_end_matches(['\\', '/']);
    let user = match (std::env::var("USERDOMAIN"), std::env::var("USERNAME")) {
        (Ok(domain), Ok(name)) if !name.is_empty() => format!("{domain}\\{name}"),
        _ => return Some(false),
    };
    // Лапки в шляху чи імені зламали б командний рядок — такого не запускаємо взагалі.
    if dir.contains('"') || user.contains('"') {
        return Some(false);
    }
    let params = format!("\"{dir}\" /grant \"{user}:(OI)(CI)M\" /T /C /Q");
    run_elevated("icacls.exe", &params, 60_000).map(|code| code == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_declined_uac_prompt_is_cancelled() {
        assert_eq!(launch_error(1223), Launch::Cancelled); // ERROR_CANCELLED
        assert_eq!(launch_error(2), Launch::Failed(2)); // ERROR_FILE_NOT_FOUND
        assert_eq!(launch_error(5), Launch::Failed(5));
    }

    #[test]
    fn utc_offset_is_whole_minutes_within_a_day() {
        let offset = utc_offset_secs();
        assert_eq!(offset % 60, 0);
        assert!(offset.abs() <= 14 * 3600, "{offset}");
    }
}
