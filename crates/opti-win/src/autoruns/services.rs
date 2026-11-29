//! Services and drivers that start by themselves, read from the registry (as Autoruns does).

use crate::reg::{self, Hive};
use crate::wide;
use opti_core::autoruns::{driver_path, image_of_command};
use windows_sys::Win32::System::Registry::REG_DWORD;
use windows_sys::Win32::UI::Shell::SHLoadIndirectString;

pub(super) const SERVICES: &str = r"SYSTEM\CurrentControlSet\Services";
/// The start types that Opti replaced with "Disabled": service name → the old start type.
pub(super) const SAVED: &str = r"Software\Opti\autoruns\services";

/// `Start` values.
const BOOT: u32 = 0;
const SYSTEM: u32 = 1;
const AUTO: u32 = 2;
const DISABLED: u32 = 4;

/// `Type` bits.
const KERNEL_DRIVER: u32 = 0x1;
const FS_DRIVER: u32 = 0x2;
const OWN_PROCESS: u32 = 0x10;
const SHARE_PROCESS: u32 = 0x20;
/// A per-user copy of a service template (`CDPUserSvc_1a2b3`): the template is listed instead.
const USER_INSTANCE: u32 = 0x80;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Service {
    /// The key name under `Services`.
    pub name: String,
    pub title: String,
    pub driver: bool,
    /// `ImagePath` as written.
    pub command: String,
    /// The file: the driver, the service's exe or the DLL that `svchost` loads.
    pub image: String,
    pub start: u32,
    /// Starts at boot or with the system kernel: the riskiest to turn off.
    pub early: bool,
    pub enabled: bool,
}

/// Services (automatic, delayed included) and drivers (boot, system, automatic), plus the ones
/// Opti itself disabled: those are listed turned off.
pub fn list() -> Vec<Service> {
    let Some(root) = reg::open(Hive::LocalMachine, SERVICES, false) else { return Vec::new() };
    let saved = reg::open(Hive::LocalMachine, SAVED, false).map(|k| k.values()).unwrap_or_default();
    let system_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let mut out = Vec::new();
    for name in root.subkeys() {
        let Some(key) = reg::open(Hive::LocalMachine, &format!(r"{SERVICES}\{name}"), false) else { continue };
        let (Some(kind), Some(start)) = (key.dword("Type"), key.dword("Start")) else { continue };
        let driver = kind & (KERNEL_DRIVER | FS_DRIVER) != 0;
        let service = kind & (OWN_PROCESS | SHARE_PROCESS) != 0 && kind & USER_INSTANCE == 0;
        let ours = saved.iter().any(|(n, _)| n.eq_ignore_ascii_case(&name));
        let starts = match (driver, service) {
            (true, _) => start <= AUTO,
            (false, true) => start == AUTO,
            _ => false,
        };
        if !starts && !(ours && start == DISABLED) {
            continue;
        }
        let command = key.string("ImagePath").unwrap_or_default();
        let image = if driver {
            let default = format!(r"System32\drivers\{name}.sys");
            driver_path(if command.is_empty() { &default } else { &command }, &system_root)
        } else {
            reg::open(Hive::LocalMachine, &format!(r"{SERVICES}\{name}\Parameters"), false)
                .and_then(|p| p.string("ServiceDll"))
                .map(|dll| super::expand(&dll))
                .unwrap_or_else(|| driver_path(&image_of_command(&super::expand(&command)), &system_root))
        };
        let title = key.string("DisplayName").map(|t| indirect(&t)).filter(|t| !t.is_empty()).unwrap_or(name.clone());
        out.push(Service {
            title,
            driver,
            command,
            image,
            early: start == BOOT || start == SYSTEM,
            enabled: start != DISABLED,
            start,
            name,
        });
    }
    out
}

fn saved(name: &str) -> Option<u32> {
    reg::open(Hive::LocalMachine, SAVED, false).and_then(|k| k.dword(name))
}

/// Turns a service or driver off (start type "Disabled", the old one saved under Opti's key) or
/// back on (the saved start type; "Automatic" when none was saved). `start` — its start type now.
/// `Err` — a Windows error code (5 — no rights).
pub(super) fn set_enabled(name: &str, start: u32, on: bool) -> Result<(), u32> {
    if on {
        crate::services::set_start(name, saved(name).unwrap_or(AUTO))?;
        return reg::delete_value(Hive::LocalMachine, SAVED, name);
    }
    // A start type saved earlier stays: it is the one from before Opti.
    let ours = saved(name).is_none();
    if ours {
        reg::set_value(Hive::LocalMachine, SAVED, name, REG_DWORD, &start.to_le_bytes())?;
    }
    crate::services::set_start(name, DISABLED).inspect_err(|_| {
        if ours {
            let _ = reg::delete_value(Hive::LocalMachine, SAVED, name);
        }
    })
}

/// `@%SystemRoot%\system32\x.dll,-101` is a string resource; plain text stays as it is.
pub(super) fn indirect(text: &str) -> String {
    if !text.starts_with('@') {
        return text.to_string();
    }
    let source = wide(text);
    let mut out = [0u16; 512];
    // SAFETY: the source is NUL-terminated and the buffer size is passed exactly.
    let hr = unsafe { SHLoadIndirectString(source.as_ptr(), out.as_mut_ptr(), out.len() as u32, std::ptr::null()) };
    if hr != 0 {
        return String::new();
    }
    let len = out.iter().position(|&c| c == 0).unwrap_or(out.len());
    String::from_utf16_lossy(&out[..len])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_services_and_boot_drivers_are_listed_with_files() {
        let all = list();
        // The event log service runs in svchost: its file is the DLL, not svchost.exe.
        let log = all.iter().find(|s| s.name.eq_ignore_ascii_case("EventLog")).expect("EventLog");
        assert!(!log.driver && log.image.to_lowercase().ends_with("wevtsvc.dll"), "{log:?}");
        assert!(!log.title.starts_with('@'));
        // A boot driver every Windows has.
        let disk = all.iter().find(|s| s.name.eq_ignore_ascii_case("disk")).expect("disk driver");
        assert!(disk.driver && disk.early && disk.image.to_lowercase().ends_with(r"drivers\disk.sys"), "{disk:?}");
    }

    #[test]
    fn without_rights_a_service_is_not_changed() {
        if crate::system::is_admin() {
            return;
        }
        // Not even Opti's own key is written: the start type would be saved for nothing.
        assert!(set_enabled("Opti-no-such-service", AUTO, false).is_err());
        assert_eq!(saved("Opti-no-such-service"), None);
    }

    /// Creates Opti's own service with `sc`, turns it off and on, then removes it. Needs
    /// administrator rights and changes the system: it runs only when asked (`--ignored`) and only
    /// as an administrator.
    #[test]
    #[ignore]
    fn an_own_test_service_turns_off_and_back_on() {
        if !crate::system::is_admin() {
            eprintln!("skipped: needs administrator rights");
            return;
        }
        let name = format!("OptiTestSvc{}", std::process::id());
        let sc =
            |args: &[&str]| std::process::Command::new("sc.exe").args(args).output().is_ok_and(|o| o.status.success());
        let bin = r"C:\Windows\System32\cmd.exe /c exit";
        assert!(sc(&["create", &name, "binPath=", bin, "start=", "auto"]), "sc create");
        let start = || list().into_iter().find(|s| s.name == name).map(|s| (s.start, s.enabled));
        let result = (|| {
            assert_eq!(start(), Some((AUTO, true)));
            set_enabled(&name, AUTO, false)?;
            assert_eq!(start(), Some((DISABLED, false)));
            assert_eq!(saved(&name), Some(AUTO));
            set_enabled(&name, DISABLED, true)?;
            assert_eq!(start(), Some((AUTO, true)));
            assert_eq!(saved(&name), None);
            Ok::<(), u32>(())
        })();
        assert!(sc(&["delete", &name]), "sc delete");
        let _ = reg::delete_value(Hive::LocalMachine, SAVED, &name);
        assert_eq!(result, Ok(()));
    }
}
