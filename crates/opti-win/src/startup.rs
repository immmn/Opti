//! Програми в автозапуску: реєстр Run і теки автозапуску.

use crate::reg::{self, Hive, Value};
use opti_core::startup::{exe_from_command, expand_vars, is_enabled, starts, state_bytes, title, tray_command};
use std::path::{Path, PathBuf};
use windows_sys::Win32::System::Registry::REG_SZ;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Реєстр, поточний користувач.
    RunUser,
    /// Реєстр, усі користувачі.
    RunMachine,
    /// Реєстр, усі користувачі, 32-бітні програми.
    RunMachine32,
    /// Тека автозапуску користувача.
    FolderUser,
    /// Спільна тека автозапуску.
    FolderCommon,
}

impl Source {
    fn approved(self) -> (Hive, &'static str) {
        match self {
            Source::RunUser => (Hive::CurrentUser, "Run"),
            Source::RunMachine => (Hive::LocalMachine, "Run"),
            Source::RunMachine32 => (Hive::LocalMachine, "Run32"),
            Source::FolderUser => (Hive::CurrentUser, "StartupFolder"),
            Source::FolderCommon => (Hive::LocalMachine, "StartupFolder"),
        }
    }

    /// Зміна стану записів «для всіх користувачів» потребує прав адміністратора.
    pub fn needs_admin(self) -> bool {
        self.approved().0 == Hive::LocalMachine
    }

    /// Ключ перекладу підпису джерела.
    pub fn key(self) -> &'static str {
        match self {
            Source::RunUser => "startup.src.run_user",
            Source::RunMachine | Source::RunMachine32 => "startup.src.run_machine",
            Source::FolderUser => "startup.src.folder_user",
            Source::FolderCommon => "startup.src.folder_common",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Ім'я значення в реєстрі або файла в теці — за ним шукається стан.
    pub name: String,
    pub title: String,
    pub command: String,
    pub exe: String,
    pub exists: bool,
    pub source: Source,
    pub enabled: bool,
}

fn approved_states(source: Source) -> Vec<(String, Vec<u8>)> {
    let (hive, sub) = source.approved();
    reg::open(hive, &format!(r"{APPROVED}\{sub}"), false)
        .map(|key| {
            key.values()
                .into_iter()
                .filter_map(|(name, value)| match value {
                    Value::Binary(bytes) => Some((name.to_lowercase(), bytes)),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn expand(text: &str) -> String {
    expand_vars(text, |name| std::env::var(name).ok())
}

/// Чи існує файл; для коротких імен (`rundll32`) — пошук у PATH і System32.
fn file_exists(exe: &str) -> bool {
    locate(exe).is_some()
}

/// The file itself: an absolute path as it is, a short name (`rundll32`, `cmd.exe`) found in
/// System32 or on PATH. `None` — there is no such file.
pub(crate) fn locate(exe: &str) -> Option<PathBuf> {
    if exe.is_empty() {
        return None;
    }
    let path = Path::new(exe);
    if path.is_absolute() {
        return path.is_file().then(|| path.to_path_buf());
    }
    let found = |dir: PathBuf| {
        let candidate = dir.join(exe);
        [candidate.clone(), candidate.with_extension("exe")].into_iter().find(|c| c.is_file())
    };
    let system = std::env::var_os("SystemRoot").map(|r| PathBuf::from(r).join("System32"));
    system
        .into_iter()
        .find_map(found)
        .or_else(|| std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).find_map(found)))
}

fn startup_folder(source: Source) -> Option<PathBuf> {
    match source {
        Source::FolderUser => {
            std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs\Startup"))
        }
        Source::FolderCommon => std::env::var_os("ProgramData")
            .map(|p| PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs\StartUp")),
        _ => None,
    }
}

pub fn list() -> Vec<Item> {
    let mut items = Vec::new();
    for (source, hive, view32) in [
        (Source::RunUser, Hive::CurrentUser, false),
        (Source::RunMachine, Hive::LocalMachine, false),
        (Source::RunMachine32, Hive::LocalMachine, true),
    ] {
        let states = approved_states(source);
        let Some(key) = reg::open(hive, RUN, view32) else { continue };
        for (name, value) in key.values() {
            let Value::Str(command) = value else { continue };
            if name.is_empty() {
                continue;
            }
            let lower = name.to_lowercase();
            let exe = exe_from_command(&expand(&command));
            items.push(Item {
                title: title(&name),
                enabled: is_enabled(states.iter().find(|(n, _)| *n == lower).map(|(_, b)| b.as_slice())),
                exists: file_exists(&exe),
                exe,
                command,
                name,
                source,
            });
        }
    }
    for source in [Source::FolderUser, Source::FolderCommon] {
        let Some(folder) = startup_folder(source) else { continue };
        let states = approved_states(source);
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        let mut names: Vec<String> = entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| !n.eq_ignore_ascii_case("desktop.ini"))
            .collect();
        names.sort();
        for name in names {
            let lower = name.to_lowercase();
            let path = folder.join(&name).to_string_lossy().into_owned();
            items.push(Item {
                title: title(&name),
                enabled: is_enabled(states.iter().find(|(n, _)| *n == lower).map(|(_, b)| b.as_slice())),
                exists: true,
                exe: path.clone(),
                command: path,
                name,
                source,
            });
        }
    }
    items
}

/// Name of Opti's own value under the user's Run key. The old Python Opti used the same name, so
/// turning autostart on replaces its entry rather than starting both.
const SELF_NAME: &str = "Opti";

/// Whether Windows starts `exe` at sign-in: Opti's value under the user's Run key starts it and is
/// not turned off (in Task Manager or on the "Startup" page).
pub fn self_enabled(exe: &str) -> bool {
    enabled_as(SELF_NAME, exe)
}

fn enabled_as(name: &str, exe: &str) -> bool {
    let Some(command) = reg::open(Hive::CurrentUser, RUN, false).and_then(|key| key.string(name)) else {
        return false;
    };
    let states = approved_states(Source::RunUser);
    let lower = name.to_lowercase();
    starts(&expand(&command), exe) && is_enabled(states.iter().find(|(n, _)| *n == lower).map(|(_, b)| b.as_slice()))
}

/// Starts `exe` in the tray at sign-in, or no longer. On: Opti's Run value (any older one under
/// the name included) starts `exe --tray` and is turned on. Off: the value is removed if it starts
/// `exe`; a value of another program under the name is left alone. `Err` — a registry error code.
pub fn set_self(exe: &str, on: bool) -> Result<(), u32> {
    set_as(SELF_NAME, exe, on)
}

fn set_as(name: &str, exe: &str, on: bool) -> Result<(), u32> {
    let (hive, sub) = Source::RunUser.approved();
    let approved = format!(r"{APPROVED}\{sub}");
    if on {
        let mut data: Vec<u8> = tray_command(exe).encode_utf16().flat_map(u16::to_le_bytes).collect();
        data.extend([0, 0]);
        reg::set_value(Hive::CurrentUser, RUN, name, REG_SZ, &data)?;
        return reg::set_binary(hive, &approved, name, &state_bytes(true, filetime_now()));
    }
    let ours = reg::open(Hive::CurrentUser, RUN, false)
        .and_then(|key| key.string(name))
        .is_some_and(|command| starts(&expand(&command), exe));
    if ours {
        reg::delete_value(Hive::CurrentUser, RUN, name)?;
        // The on/off mark of a value that is gone: nothing reads it any more.
        let _ = reg::delete_value(hive, &approved, name);
    }
    Ok(())
}

/// Поточний час у форматі FILETIME (100-нс інтервали від 1601 року).
fn filetime_now() -> u64 {
    const UNIX_TO_FILETIME_SECS: u64 = 11_644_473_600;
    let since_unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    (since_unix.as_secs() + UNIX_TO_FILETIME_SECS) * 10_000_000 + u64::from(since_unix.subsec_nanos() / 100)
}

/// Вмикає або вимикає запис. `Err` — немає прав (запис для всіх користувачів) або інша помилка реєстру.
pub fn set_enabled(item: &Item, enabled: bool) -> Result<(), u32> {
    let (hive, sub) = item.source.approved();
    reg::set_binary(hive, &format!(r"{APPROVED}\{sub}"), &item.name, &state_bytes(enabled, filetime_now()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_entry_has_a_name_and_command() {
        for item in list() {
            assert!(!item.name.is_empty() && !item.command.is_empty(), "{item:?}");
        }
    }

    #[test]
    fn system_tools_without_a_full_path_are_found() {
        assert!(file_exists("rundll32"));
        assert!(file_exists("cmd.exe"));
        assert!(!file_exists(r"C:\definitely\missing.exe"));
    }

    #[test]
    fn only_machine_wide_entries_need_admin() {
        assert!(!Source::RunUser.needs_admin());
        assert!(!Source::FolderUser.needs_admin());
        assert!(Source::RunMachine.needs_admin());
        assert!(Source::FolderCommon.needs_admin());
    }

    /// Writes the user's Run key (a value of its own, removed at the end), so it is run by hand:
    /// `cargo test -p opti-win startup -- --ignored`.
    #[test]
    #[ignore]
    fn own_autostart_value_is_written_turned_on_and_removed() {
        let name = "OptiAutostartTest";
        let exe = r"C:\Своє\Opti\Opti3.exe";
        let _ = set_as(name, exe, false);
        assert!(!enabled_as(name, exe));
        set_as(name, exe, true).expect("on");
        assert!(enabled_as(name, exe));
        let command = reg::open(Hive::CurrentUser, RUN, false).and_then(|k| k.string(name));
        assert_eq!(command.as_deref(), Some(r#""C:\Своє\Opti\Opti3.exe" --tray"#));
        assert!(!enabled_as(name, r"C:\Other\Opti.exe"), "another exe");
        set_as(name, r"C:\Other\Opti.exe", false).expect("off for another exe");
        assert!(enabled_as(name, exe), "another exe's off leaves the value");
        set_as(name, exe, false).expect("off");
        assert!(!enabled_as(name, exe));
        assert!(reg::open(Hive::CurrentUser, RUN, false).and_then(|k| k.string(name)).is_none());
        let (hive, sub) = Source::RunUser.approved();
        assert!(reg::read_raw(hive, &format!(r"{APPROVED}\{sub}"), name).is_none(), "the mark is gone");
    }

    #[test]
    fn filetime_is_after_2020() {
        // 2020-01-01 у FILETIME
        assert!(filetime_now() > 132_223_104_000_000_000);
    }
}
