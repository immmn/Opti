//! Дрібні системні речі: DPI, реєстр, одна копія програми, запуск із правами.

use crate::wide;
use std::mem::{size_of, zeroed};
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, HANDLE, WAIT_FAILED, WAIT_OBJECT_0,
};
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

/// Whether Windows apps are in the light mode (the choice in Settings → Personalization → Colours).
pub fn apps_light() -> bool {
    const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    // Without the value the mode is light.
    crate::reg::open(crate::reg::Hive::CurrentUser, PERSONALIZE, false)
        .and_then(|key| key.dword("AppsUseLightTheme"))
        .is_none_or(|on| on != 0)
}

/// Whether Windows animates windows and controls (Settings → Accessibility → Visual effects).
pub fn animations_on() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION};
    let mut on: i32 = 1;
    // SAFETY: the answer is a BOOL written to a local variable; on a failure it stays "on".
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
    on != 0
}

/// The display language of Windows for this user (LANGID).
pub fn ui_language() -> u16 {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    // SAFETY: a call without parameters.
    unsafe { GetUserDefaultUILanguage() }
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

/// Whether some of the window is really on screen: a grid of points over it, each asked for the window
/// that lies there. A window under a full-screen game is not in sight, though Windows calls it shown.
pub fn in_sight(hwnd: isize) -> bool {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetAncestor, GetWindowRect, WindowFromPoint, GA_ROOT};
    const GRID: i32 = 5;
    let mut r = RECT::default();
    // SAFETY: the rectangle is a local variable; a bad handle gives 0.
    if unsafe { GetWindowRect(hwnd as _, &mut r) } == 0 {
        return false;
    }
    (0..GRID * GRID).any(|i| {
        let along = |from: i32, to: i32, n: i32| from + (to - from) * (2 * n + 1) / (2 * GRID);
        let point = POINT { x: along(r.left, r.right, i % GRID), y: along(r.top, r.bottom, i / GRID) };
        // SAFETY: calls without pointers.
        unsafe { GetAncestor(WindowFromPoint(point), GA_ROOT) as isize == hwnd }
    })
}

/// Бібліотеки відтепер шукаються лише в System32 (захист від підміни DLL поруч з exe): це про ті, що
/// вантажаться після запуску. Імпортовані самим exe захищає його load configuration
/// (`opti-app/src/loadconfig.rs`). Збій ігнорується: без цього програма працює.
pub fn restrict_dll_search() {
    // SAFETY: виклик без вказівників; змінює лише пошук наступних завантажень DLL.
    unsafe {
        windows_sys::Win32::System::LibraryLoader::SetDefaultDllDirectories(
            windows_sys::Win32::System::LibraryLoader::LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
    }
}

/// The 64-bit Windows a 32-bit Opti runs on through WOW64 (`x64`, `ARM64`), or `None`. There
/// Windows shows it SysWOW64 in place of System32 and a separate part of the registry, so Opti
/// would read and change the wrong files and keys.
#[cfg(target_pointer_width = "32")]
pub fn wow64_host() -> Option<&'static str> {
    use windows_sys::Win32::System::SystemInformation::{IMAGE_FILE_MACHINE_ARM64, IMAGE_FILE_MACHINE_UNKNOWN};
    let (mut process, mut native) = (0, 0);
    // SAFETY: the current process's pseudo handle and two variables for the answer.
    let ok = unsafe {
        windows_sys::Win32::System::Threading::IsWow64Process2(GetCurrentProcess(), &mut process, &mut native)
    };
    if ok == 0 || process == IMAGE_FILE_MACHINE_UNKNOWN {
        return None;
    }
    Some(if native == IMAGE_FILE_MACHINE_ARM64 { "ARM64" } else { "x64" })
}

#[cfg(target_pointer_width = "64")]
pub fn wow64_host() -> Option<&'static str> {
    None
}

/// A plain message box with an OK button, for when there is no window yet.
pub fn message_box(title: &str, text: &str) {
    let (title, text) = (wide(title), wide(text));
    // SAFETY: two terminated strings that outlive the call.
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
            null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONWARNING,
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

/// Відкриває Провідник на теці файлу з виділеним самим файлом.
pub fn reveal(file: &str) -> bool {
    let (verb, explorer, params) = (wide("open"), wide("explorer.exe"), wide(&format!("/select,\"{file}\"")));
    // SAFETY: рядки живі до завершення виклику.
    unsafe {
        ShellExecuteW(null_mut(), verb.as_ptr(), explorer.as_ptr(), params.as_ptr(), null(), SW_SHOWNORMAL) as usize
            > 32
    }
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

/// Значення `timeout_ms` «чекати без обмеження» (`INFINITE`).
pub const WAIT_FOREVER: u32 = 0xFFFF_FFFF;

/// Підсумок [`launch_elevated`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Launch {
    /// Процес завершився з цим кодом.
    Exited(u32),
    /// Користувач відмовився в запиті UAC.
    Cancelled,
    /// Збій запуску чи очікування (код помилки або `WAIT_TIMEOUT`).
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

/// Запускає програму через UAC і чекає завершення не довше `timeout_ms`.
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
        let result = wait_for_exit(info.hProcess, timeout_ms);
        CloseHandle(info.hProcess);
        result
    }
}

/// # Safety
/// Дескриптор процесу має лишатися відкритим до кінця виклику.
unsafe fn wait_for_exit(process: HANDLE, timeout_ms: u32) -> Launch {
    // SAFETY: дескриптор чинний, code доступний для запису.
    unsafe {
        match WaitForSingleObject(process, timeout_ms) {
            WAIT_OBJECT_0 => {}
            WAIT_FAILED => return Launch::Failed(GetLastError()),
            status => return Launch::Failed(status),
        }
        let mut code = 0;
        if GetExitCodeProcess(process, &mut code) == 0 {
            return Launch::Failed(GetLastError());
        }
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
    match launch_elevated("icacls.exe", &params, 60_000) {
        Launch::Cancelled => None,
        Launch::Exited(0) => Some(true),
        _ => Some(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeout_is_not_an_exit_code() {
        use windows_sys::Win32::Foundation::WAIT_TIMEOUT;
        // SAFETY: поточний процес живий протягом виклику.
        assert_eq!(unsafe { wait_for_exit(GetCurrentProcess(), 0) }, Launch::Failed(WAIT_TIMEOUT));
    }

    #[test]
    fn only_a_declined_uac_prompt_is_cancelled() {
        assert_eq!(launch_error(1223), Launch::Cancelled); // ERROR_CANCELLED
        assert_eq!(launch_error(2), Launch::Failed(2)); // ERROR_FILE_NOT_FOUND
        assert_eq!(launch_error(5), Launch::Failed(5));
    }
}
