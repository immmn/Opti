//! Програми в автозапуску: реєстр Run і теки автозапуску.

use crate::reg::{self, Hive, Value};
use opti_core::startup::{exe_from_command, expand_vars, is_enabled, state_bytes, title};
use std::path::{Path, PathBuf};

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

fn expand(text: &str) -> String {
    expand_vars(text, |name| std::env::var(name).ok())
}

/// Чи існує файл; для коротких імен (`rundll32`) — пошук у PATH і System32.
fn file_exists(exe: &str) -> bool {
    if exe.is_empty() {
        return false;
    }
    let path = Path::new(exe);
    if path.is_absolute() {
        return path.is_file();
    }
    let with_ext = |dir: &Path| {
        let candidate = dir.join(exe);
        candidate.is_file() || candidate.with_extension("exe").is_file()
    };
    let system = std::env::var_os("SystemRoot").map(|r| PathBuf::from(r).join("System32"));
    system.iter().any(|d| with_ext(d))
        || std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| with_ext(&d)))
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

    #[test]
    fn filetime_is_after_2020() {
        // 2020-01-01 у FILETIME
        assert!(filetime_now() > 132_223_104_000_000_000);
    }
}
