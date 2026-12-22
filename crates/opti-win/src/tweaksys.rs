//! Доступ оптимізацій до системи: справжній і режим перевірки.
//!
//! Режим перевірки (`OPTI_TWEAK_SANDBOX`) переносить увесь реєстр оптимізацій у
//! `HKCU\Software\Opti\sandbox\<HKCU|HKLM>\...` і не запускає жодних команд
//! (`powercfg`, `sc`, `secedit`): справжні налаштування Windows не змінюються.

use crate::reg;
use opti_core::tweaks::{Env, Hardware, Hive, RegValue, Sys, SysError};
use std::mem::{size_of, zeroed};
use std::process::Command;
use std::time::{Duration, Instant};

const ERROR_ACCESS_DENIED: u32 = 5;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
pub const SANDBOX_ROOT: &str = r"Software\Opti\sandbox";

fn hive(h: Hive) -> reg::Hive {
    match h {
        Hive::CurrentUser => reg::Hive::CurrentUser,
        Hive::LocalMachine => reg::Hive::LocalMachine,
    }
}

fn sys_err(code: u32) -> SysError {
    if code == ERROR_ACCESS_DENIED {
        SysError::Denied
    } else {
        SysError::Other(format!("Windows error {code}"))
    }
}

/// Справжня система.
pub struct RealSys;

impl Sys for RealSys {
    fn read_checked(&self, h: Hive, key: &str, name: &str) -> Result<Option<RegValue>, SysError> {
        reg::read_raw_checked(hive(h), key, name)
            .map(|raw| raw.map(|(kind, data)| RegValue { kind, data }))
            .map_err(sys_err)
    }

    fn write(&mut self, h: Hive, key: &str, name: &str, value: &RegValue) -> Result<(), SysError> {
        reg::set_value(hive(h), key, name, value.kind, &value.data).map_err(sys_err)
    }

    fn delete(&mut self, h: Hive, key: &str, name: &str) -> Result<(), SysError> {
        reg::delete_value(hive(h), key, name).map_err(sys_err)
    }

    fn key_exists(&self, h: Hive, key: &str) -> bool {
        reg::key_exists(hive(h), key)
    }

    fn delete_tree(&mut self, h: Hive, key: &str) -> Result<(), SysError> {
        reg::delete_tree(hive(h), key).map_err(sys_err)
    }

    fn run(&mut self, program: &str, args: &[&str]) -> (i32, String) {
        run_limited(program, args, COMMAND_TIMEOUT)
    }
}

/// Скільки зовнішня команда (`powercfg`, `sc`, `secedit`) може працювати, поки її не вб'ють.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(120);

/// Запускає команду без вікна й чекає не довше `limit`: тоді процес вбивається, а результат — помилка.
pub fn run_limited(program: &str, args: &[&str], limit: Duration) -> (i32, String) {
    run_limited_in(program, args, None, limit)
}

/// Те саме з робочою текою `dir`: команді досить відносних імен, навіть коли в шляху до теки
/// кирилиця, з якою сама команда могла б не впоратися.
pub fn run_limited_in(program: &str, args: &[&str], dir: Option<&std::path::Path>, limit: Duration) -> (i32, String) {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    let mut command = Command::new(program);
    if let Some(dir) = dir {
        command.current_dir(dir);
    }
    let spawned = command
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) => return (-1, e.to_string()),
    };
    // Вихід читаємо окремо, щоб повний канал не завис процес, поки ми чекаємо.
    fn drain<R: Read + Send + 'static>(pipe: Option<R>) -> std::thread::JoinHandle<String> {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut p) = pipe {
                let _ = p.read_to_end(&mut bytes);
            }
            String::from_utf8_lossy(&bytes).into_owned()
        })
    }
    let (out, err) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let deadline = Instant::now() + limit;
    let code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status.code().unwrap_or(-1)),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(format!("{program}: перевищено час очікування"));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => break Err(e.to_string()),
        }
    };
    let code = match code {
        Ok(code) => code,
        Err(message) => return (-1, message),
    };
    // Нащадок може тримати канал відкритим і після завершення команди.
    while !out.is_finished() || !err.is_finished() {
        if Instant::now() >= deadline {
            return (-1, format!("{program}: неповний вивід, перевищено час очікування"));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut text = out.join().unwrap_or_default();
    text.push_str(&err.join().unwrap_or_default());
    (code, text)
}

/// Режим перевірки: реєстр — у підставній гілці HKCU, команди не виконуються.
pub struct SandboxSys;

fn sandboxed(h: Hive, key: &str) -> (reg::Hive, String) {
    let tag = match h {
        Hive::CurrentUser => "HKCU",
        Hive::LocalMachine => "HKLM",
    };
    (reg::Hive::CurrentUser, format!(r"{SANDBOX_ROOT}\{tag}\{key}"))
}

impl Sys for SandboxSys {
    fn read_checked(&self, h: Hive, key: &str, name: &str) -> Result<Option<RegValue>, SysError> {
        let (rh, path) = sandboxed(h, key);
        reg::read_raw_checked(rh, &path, name)
            .map(|raw| raw.map(|(kind, data)| RegValue { kind, data }))
            .map_err(sys_err)
    }

    fn write(&mut self, h: Hive, key: &str, name: &str, value: &RegValue) -> Result<(), SysError> {
        let (rh, path) = sandboxed(h, key);
        reg::set_value(rh, &path, name, value.kind, &value.data).map_err(sys_err)
    }

    fn delete(&mut self, h: Hive, key: &str, name: &str) -> Result<(), SysError> {
        let (rh, path) = sandboxed(h, key);
        reg::delete_value(rh, &path, name).map_err(sys_err)
    }

    fn key_exists(&self, h: Hive, key: &str) -> bool {
        let (rh, path) = sandboxed(h, key);
        reg::key_exists(rh, &path)
    }

    fn delete_tree(&mut self, h: Hive, key: &str) -> Result<(), SysError> {
        let (rh, path) = sandboxed(h, key);
        reg::delete_tree(rh, &path).map_err(sys_err)
    }

    fn run(&mut self, _program: &str, _args: &[&str]) -> (i32, String) {
        (1, "test mode: commands are not run".into())
    }
}

pub fn sandbox() -> bool {
    std::env::var_os("OPTI_TWEAK_SANDBOX").is_some()
}

/// Система для оптимізацій: справжня або підставна.
pub fn sys() -> Box<dyn Sys> {
    if sandbox() {
        Box::new(SandboxSys)
    } else {
        Box::new(RealSys)
    }
}

/// Номер збірки Windows (22000+ — Windows 11). Невідомо — вважаємо найновішою.
pub fn build() -> u32 {
    reg::open(reg::Hive::LocalMachine, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", false)
        .and_then(|k| k.string("CurrentBuild"))
        .and_then(|b| b.parse().ok())
        .unwrap_or(99_999)
}

pub fn has_battery() -> bool {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    // SAFETY: структура заповнюється функцією.
    unsafe {
        let mut status: SYSTEM_POWER_STATUS = zeroed();
        // 128 — батареї немає, 255 — невідомо.
        GetSystemPowerStatus(&mut status) != 0 && status.BatteryFlag != 128 && status.BatteryFlag != 255
    }
}

/// Чи є хоч один підключений пристрій класу (за GUID класу пристроїв).
fn device_present(class: &windows_sys::core::GUID) -> bool {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, DIGCF_PRESENT, SP_DEVINFO_DATA,
    };
    // SAFETY: набір пристроїв відкривається й закривається тут же.
    unsafe {
        let set = SetupDiGetClassDevsW(class, std::ptr::null(), std::ptr::null_mut(), DIGCF_PRESENT);
        if set as isize == -1 {
            return false;
        }
        let mut info: SP_DEVINFO_DATA = zeroed();
        info.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
        let found = SetupDiEnumDeviceInfo(set, 0, &mut info) != 0;
        SetupDiDestroyDeviceInfoList(set);
        found
    }
}

/// Віртуальні «принтери» (друк у PDF/XPS/OneNote, факс) — не справжні.
pub fn is_virtual_printer(name: &str, port: &str) -> bool {
    let port = port.trim().to_lowercase();
    let name = name.to_lowercase();
    ["portprompt:", "nul:", "shrfax:", "file:", "xpsport:"].contains(&port.as_str())
        || ["pdf", "xps", "onenote", "fax"].iter().any(|w| name.split(|c: char| !c.is_alphanumeric()).any(|p| p == *w))
}

fn real_printer() -> bool {
    // Принтери із сервера друку — у користувача.
    if reg::open(reg::Hive::CurrentUser, r"Printers\Connections", false).is_some_and(|k| !k.subkeys().is_empty()) {
        return true;
    }
    const PRINTERS: &str = r"SYSTEM\CurrentControlSet\Control\Print\Printers";
    let Some(key) = reg::open(reg::Hive::LocalMachine, PRINTERS, false) else { return false };
    key.subkeys().iter().any(|name| {
        let port = reg::open(reg::Hive::LocalMachine, &format!(r"{PRINTERS}\{name}"), false)
            .and_then(|k| k.string("Port"))
            .unwrap_or_default();
        !is_virtual_printer(name, &port)
    })
}

pub fn hardware() -> Hardware {
    const BLUETOOTH: windows_sys::core::GUID =
        windows_sys::core::GUID::from_u128(0xe0cbf06c_cd8b_4647_bb8a_263b43f0f974);
    const BIOMETRIC: windows_sys::core::GUID =
        windows_sys::core::GUID::from_u128(0x53d29ef7_377c_4d14_864b_eb3a85769359);
    Hardware { printer: real_printer(), bluetooth: device_present(&BLUETOOTH), biometric: device_present(&BIOMETRIC) }
}

pub fn env() -> Env {
    Env {
        admin: crate::system::is_admin() || sandbox(),
        battery: has_battery(),
        build: build(),
        hardware: Some(hardware()),
        commands: !sandbox(),
    }
}

/// SID користувача, від імені якого працює цей процес.
pub fn user_sid() -> Option<String> {
    use windows_sys::Win32::Foundation::{CloseHandle, LocalFree};
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows_sys::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    // `u64` — щоб буфер був вирівняний під вказівник у `TOKEN_USER`; SID — не довший за 68 байтів.
    let mut buffer = [0u64; 32];
    let mut len = 0;
    // SAFETY: маркер закривається тут же; рядок SID копіюється до звільнення.
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let size = size_of_val(&buffer) as u32;
        let read = GetTokenInformation(token, TokenUser, buffer.as_mut_ptr().cast(), size, &mut len);
        CloseHandle(token);
        let mut text = std::ptr::null_mut();
        if read == 0 || ConvertSidToStringSidW((*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut text) == 0 {
            return None;
        }
        let chars = (0..).take_while(|&i| *text.add(i) != 0).count();
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, chars));
        LocalFree(text.cast());
        Some(sid)
    }
}

/// Відтепер `HKCU` цього процесу — реєстр користувача `sid`. Для виконавця з правами: коли в UAC
/// увійшов інший адміністратор, його власний `HKCU` чужий для того, хто просив.
pub fn use_registry_of(sid: &str) -> Result<(), u32> {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegOverridePredefKey, HKEY_CURRENT_USER, HKEY_USERS, KEY_ALL_ACCESS,
    };
    if user_sid().as_deref() == Some(sid) {
        return Ok(());
    }
    let path = crate::wide(sid);
    let mut key = std::ptr::null_mut();
    // SAFETY: рядок живе до кінця виклику; заміна тримає власний дескриптор, тож свій закриваємо.
    unsafe {
        match RegOpenKeyExW(HKEY_USERS, path.as_ptr(), 0, KEY_ALL_ACCESS, &mut key) {
            0 => {}
            code => return Err(code),
        }
        let code = RegOverridePredefKey(HKEY_CURRENT_USER, key);
        RegCloseKey(key);
        if code == 0 {
            Ok(())
        } else {
            Err(code)
        }
    }
}

/// Точка відновлення Windows перед змінами. Потрібні права адміністратора.
/// `Ok` — номер точки: після змін її треба закрити [`end_restore_point`].
/// `Err` — код помилки (наприклад, захист системи вимкнено).
pub fn create_restore_point(description: &str) -> Result<i64, u32> {
    use windows_sys::Win32::System::Restore::{
        SRSetRestorePointW, BEGIN_SYSTEM_CHANGE, MODIFY_SETTINGS, RESTOREPOINTINFOW, STATEMGRSTATUS,
    };
    // SAFETY: структури повністю ініціалізовані; опис обрізається під розмір поля.
    unsafe {
        let mut info: RESTOREPOINTINFOW = zeroed();
        info.dwEventType = BEGIN_SYSTEM_CHANGE;
        info.dwRestorePtType = MODIFY_SETTINGS;
        let text: Vec<u16> = description.encode_utf16().take(63).collect();
        let mut desc = [0u16; 256];
        desc[..text.len()].copy_from_slice(&text);
        info.szDescription = desc;
        let mut status: STATEMGRSTATUS = zeroed();
        if SRSetRestorePointW(&info, &mut status) != 0 {
            Ok(status.llSequenceNumber)
        } else {
            let code = status.nStatus;
            Err(code)
        }
    }
}

/// Закриває точку відновлення, почату [`create_restore_point`], — Windows цього вимагає.
pub fn end_restore_point(sequence: i64) {
    use windows_sys::Win32::System::Restore::{
        SRSetRestorePointW, END_SYSTEM_CHANGE, RESTOREPOINTINFOW, STATEMGRSTATUS,
    };
    // SAFETY: структури повністю ініціалізовані.
    unsafe {
        let mut info: RESTOREPOINTINFOW = zeroed();
        info.dwEventType = END_SYSTEM_CHANGE;
        info.llSequenceNumber = sequence;
        let mut status: STATEMGRSTATUS = zeroed();
        SRSetRestorePointW(&info, &mut status);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inherited_output_pipe_respects_the_command_deadline() {
        let started = Instant::now();
        let (code, text) = run_limited("cmd", &["/d", "/c", "start /b ping -n 5 127.0.0.1"], Duration::from_secs(1));
        assert_eq!(code, -1, "{text}");
        assert!(text.contains("неповний"), "{text}");
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn command_is_killed_after_the_time_limit() {
        // Не системні утиліти оптимізацій: просто довга безневинна команда.
        let started = Instant::now();
        let (code, text) = run_limited("ping", &["-n", "30", "127.0.0.1"], Duration::from_millis(300));
        assert_eq!(code, -1, "{text}");
        assert!(started.elapsed() < Duration::from_secs(10));
        let (code, text) = run_limited("cmd", &["/c", "echo", "ok"], Duration::from_secs(20));
        assert_eq!(code, 0);
        assert!(text.contains("ok"));
    }

    #[test]
    fn command_runs_in_the_given_folder_even_with_cyrillic_in_its_path() {
        // Як `%TEMP%` користувача з кириличним ім'ям: команді — лише відносне ASCII-ім'я.
        let dir = std::env::temp_dir().join(format!("opti-тека-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("тимчасова тека");
        let (code, text) = run_limited_in("cmd", &["/c", "echo ok> out.txt"], Some(&dir), Duration::from_secs(20));
        let written = std::fs::read_to_string(dir.join("out.txt")).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(code, 0, "{text}");
        assert_eq!(written.trim(), "ok");
    }

    #[test]
    fn virtual_printers_are_recognised() {
        assert!(is_virtual_printer("Microsoft Print to PDF", "PORTPROMPT:"));
        assert!(is_virtual_printer("OneNote (Desktop)", "nul:"));
        assert!(is_virtual_printer("Fax", "SHRFAX:"));
        assert!(!is_virtual_printer("HP LaserJet 1020", "USB001"));
        assert!(!is_virtual_printer("Canon PDFmaster", "USB002"), "слово всередині назви — не збіг");
    }

    #[test]
    fn sandbox_keeps_everything_under_its_own_branch() {
        let mut sys = SandboxSys;
        let value = RegValue::dword(1);
        let key = format!(r"Software\Test{}", std::process::id());
        sys.write(Hive::LocalMachine, &key, "x", &value).expect("запис у HKCU");
        assert_eq!(sys.read(Hive::LocalMachine, &key, "x"), Some(value));
        assert!(RealSys.read(Hive::LocalMachine, &key, "x").is_none(), "справжній HKLM не зачеплено");
        assert_eq!(sys.run("powercfg", &["/list"]).0, 1, "команди не виконуються");
        reg::delete_tree(reg::Hive::CurrentUser, &format!(r"{SANDBOX_ROOT}\HKLM\{key}")).expect("прибирання");
        // Порожніх батьків теж прибираємо (як `Drop` для `Sandbox` у fxreg.rs); непорожні лишаються.
        for parent in
            [format!(r"{SANDBOX_ROOT}\HKLM\Software"), format!(r"{SANDBOX_ROOT}\HKLM"), SANDBOX_ROOT.to_string()]
        {
            let _ = reg::delete_key(reg::Hive::CurrentUser, &parent);
        }
    }

    #[test]
    fn the_registry_of_the_same_user_needs_no_switch() {
        let sid = user_sid().expect("SID");
        assert!(sid.starts_with("S-1-5-"), "{sid}");
        assert!(reg::open(reg::Hive::CurrentUser, "Software", false).is_some());
        assert_eq!(use_registry_of(&sid), Ok(()));
        assert!(use_registry_of("S-1-5-21-0-0-0-1").is_err(), "немає такого користувача");
    }

    #[test]
    fn this_pc_reports_a_plausible_environment() {
        let e = env();
        assert!(e.build >= 10_240);
    }
}
