//! Cleanup and startup changes that need administrator rights: categories with a lock, startup
//! entries "for all users" and entries of the advanced startup list (with a restore point).
//!
//! They run in `Opti.exe --admin-ops <request.json>`, started through UAC like the other helpers
//! (`tweakstate`, `fxdevices`). The request names only what to do — category keys, or a startup
//! entry by its source and name. The helper finds the folders and the entry itself, so a forged
//! request cannot point it anywhere else, and it deletes only by handle within each category
//! folder (`opti_win::fsdelete`): a junction swapped in after the walk leads nowhere.

use crate::{state, tweakstate};
use opti_core::apps::builtin;
use opti_core::clean::{self, Env, Kind};
use opti_win::startup::{self, Item};
use opti_win::{appx, autoruns, fsdelete, system, tweaksys};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

pub const FLAG: &str = "--admin-ops";
const REQUEST_FILE: &str = "admin-request.json";
const RESULT_FILE: &str = "admin-result.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Task {
    /// Clean these categories; only the ones that need administrator rights are taken.
    Clean(Vec<String>),
    /// Turn a startup entry "for all users" on or off. `source` — the `Debug` name of
    /// [`startup::Source`], `name` — the entry's value or file name.
    Startup { source: String, name: String, enable: bool },
    /// The advanced startup list: turn the entry with this id (`autoruns::Place::id`) on or off,
    /// after a restore point when asked. No id — only the restore point (the entry is the user's
    /// own and is switched without rights). The entry is looked up in a fresh list here.
    Autorun { id: Option<String>, enable: bool, restore_point: bool },
    /// Remove built-in programs for every user and from the system image. Only package names that
    /// are on Opti's list and not protected are taken; the packages themselves are found here.
    RemoveAppx(Vec<String>),
}

/// What one category cleanup did.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
pub struct Cleaned {
    pub freed: u64,
    pub deleted: u64,
    pub skipped: u64,
}

#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Outcome {
    /// Per category key.
    pub cleaned: Vec<(String, Cleaned)>,
    /// Startup: `Some(code)` — the Windows error code of a failed change.
    pub startup_error: Option<u32>,
    /// The user said no to UAC; nothing was done.
    pub cancelled: bool,
    /// The helper did not answer (did not start, failed or wrote no result).
    pub failed: bool,
    /// Built-in programs: packages removed and packages that refused.
    #[serde(default)]
    pub appx_removed: u32,
    #[serde(default)]
    pub appx_failed: u32,
    /// Advanced startup: `Some(code)` — the Windows error code of a failed switch.
    #[serde(default)]
    pub autorun_error: Option<u32>,
    /// The restore point was asked for and not made (protection is off, say): nothing changed.
    #[serde(default)]
    pub restore_error: Option<u32>,
}

/// Runs the task through the helper with UAC (here, when Opti already has the rights).
/// Blocks, so call it from a background thread.
pub fn run(task: Task) -> Outcome {
    if system::is_admin() {
        return run_at(&helper_env(), &task, SystemTime::now());
    }
    // One helper at a time: the cleanup and a startup switch share the request and result files.
    static RUNNING: Mutex<()> = Mutex::new(());
    let _turn = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    let dir = state::data_dir();
    let (request_file, result_file) = (dir.join(REQUEST_FILE), dir.join(RESULT_FILE));
    let _ = std::fs::remove_file(&result_file);
    let written = serde_json::to_string(&task)
        .is_ok_and(|text| std::fs::create_dir_all(&dir).is_ok() && std::fs::write(&request_file, text).is_ok());
    let code = if written {
        let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let params = format!("{FLAG} \"{}\"", request_file.to_string_lossy());
        state::log(&format!("admin: elevated {task:?}"));
        system::run_elevated(&exe, &params, system::WAIT_FOREVER)
    } else {
        Some(1)
    };
    let result = std::fs::read_to_string(&result_file).ok();
    let _ = std::fs::remove_file(&request_file);
    let _ = std::fs::remove_file(&result_file);
    outcome_from(code, result.as_deref())
}

/// The helper's answer. `code: None` — the user said no to UAC.
fn outcome_from(code: Option<u32>, result: Option<&str>) -> Outcome {
    let Some(code) = code else {
        return Outcome { cancelled: true, ..Default::default() };
    };
    result
        .filter(|_| code == 0)
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or(Outcome { failed: true, ..Default::default() })
}

/// Body of the helper (`Opti.exe --admin-ops <request.json>`) started with administrator rights.
pub fn run_helper(request_file: &str) {
    let Some(dir) = tweakstate::request_dir(Path::new(request_file), REQUEST_FILE, &state::data_dir()) else {
        state::log(&format!("admin: helper refused a request outside the data folder: {request_file}"));
        return;
    };
    let Some(task) = std::fs::read_to_string(request_file).ok().and_then(|t| serde_json::from_str::<Task>(&t).ok())
    else {
        return;
    };
    let outcome = run_at(&helper_env(), &task, SystemTime::now());
    if let Ok(text) = serde_json::to_string(&outcome) {
        let _ = tweakstate::write_new(&dir.join(RESULT_FILE), &text);
    }
}

/// System folders for the helper. The Windows folder comes from the registry (only administrators
/// may change it), not from environment variables; the categories with a lock use only it and the
/// system drive.
fn helper_env() -> Env {
    let mut env = Env::from_system(None);
    if let Some(windir) = system::read_hklm_string(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "SystemRoot", false)
    {
        let windir = PathBuf::from(windir);
        if let Some(drive) = windir.components().next() {
            env.system_root = PathBuf::from(format!("{}\\", drive.as_os_str().to_string_lossy()));
        }
        env.windir = windir;
    }
    env
}

/// Does the task right here, in the folders of `env`.
fn run_at(env: &Env, task: &Task, now: SystemTime) -> Outcome {
    let mut outcome = Outcome::default();
    match task {
        Task::Clean(keys) => {
            outcome.cleaned = clean_at(env, keys, now);
            state::log(&format!("admin: cleaned {:?}", outcome.cleaned));
        }
        Task::Startup { source, name, enable } => {
            let items = startup::list();
            outcome.startup_error = match machine_entry(&items, source, name) {
                Some(item) => startup::set_enabled(item, *enable).err(),
                // Not found or not "for all users": refused, nothing changed.
                None => Some(ERROR_FILE_NOT_FOUND),
            };
            state::log(&format!("admin: startup {source} {name:?} -> {enable}: {:?}", outcome.startup_error));
        }
        Task::Autorun { id, enable, restore_point } => {
            let mut point = None;
            if *restore_point && !tweaksys::sandbox() {
                match tweaksys::create_restore_point("Opti") {
                    Ok(sequence) => point = Some(sequence),
                    Err(code) => outcome.restore_error = Some(code),
                }
            }
            // Without the asked-for restore point nothing is changed.
            if let (Some(id), None) = (id, outcome.restore_error) {
                let entries = autoruns::list();
                outcome.autorun_error = match entries.iter().find(|e| e.place.id() == *id) {
                    Some(entry) => autoruns::set_enabled(entry, *enable).err(),
                    None => Some(ERROR_FILE_NOT_FOUND),
                };
            }
            if let Some(sequence) = point {
                tweaksys::end_restore_point(sequence);
            }
            state::log(&format!(
                "admin: autorun {id:?} -> {enable} (point {restore_point}): {:?} {:?}",
                outcome.autorun_error, outcome.restore_error
            ));
        }
        Task::RemoveAppx(names) => {
            let wanted = listed_names(names);
            let (removed, failed) = remove_appx(&wanted);
            outcome.appx_removed = removed;
            outcome.appx_failed = failed;
            state::log(&format!("admin: appx {wanted:?}: removed {removed}, failed {failed}"));
        }
    }
    outcome
}

/// The names from a request that Opti's list allows removing.
fn listed_names(names: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in names {
        if builtin::find(name).is_some() && !out.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            out.push(name.clone());
        }
    }
    out
}

/// Removes the packages with these names for every user, then takes them out of the system image.
fn remove_appx(names: &[String]) -> (u32, u32) {
    let wanted = |name: &str| names.iter().any(|n| n.eq_ignore_ascii_case(name));
    let (mut removed, mut failed) = (0, 0);
    for p in appx::all_packages().into_iter().filter(|p| wanted(&p.name)) {
        match appx::remove_for_all(&p.full) {
            Ok(()) => removed += 1,
            Err(code) => {
                failed += 1;
                state::log(&format!("admin: appx {} not removed: {code:#x}", p.full));
            }
        }
    }
    let mut families: Vec<String> =
        appx::provisioned().into_iter().filter(|p| wanted(&p.name)).map(|p| p.family).collect();
    families.dedup();
    for family in families {
        if let Err(code) = appx::deprovision(&family) {
            failed += 1;
            state::log(&format!("admin: appx {family} not deprovisioned: {code:#x}"));
        }
    }
    (removed, failed)
}

/// Windows error code "not found".
const ERROR_FILE_NOT_FOUND: u32 = 2;

/// Cleans the categories `keys` that need administrator rights; any other key is ignored.
/// Deletion is by handle and only within the category folder it was found in.
fn clean_at(env: &Env, keys: &[String], now: SystemTime) -> Vec<(String, Cleaned)> {
    let mut done: Vec<(String, Cleaned)> = Vec::new();
    for key in keys {
        let Some(cat) = clean::category(key).filter(|c| c.admin && c.kind == Kind::Files) else { continue };
        if done.iter().any(|(k, _)| k == cat.key) {
            continue;
        }
        let r = clean::clean_with(cat, env, now, fsdelete::delete_within, fsdelete::delete_within);
        done.push((cat.key.to_string(), Cleaned { freed: r.freed, deleted: r.deleted, skipped: r.skipped }));
    }
    done
}

/// The startup entry "for all users" with this source and name; entries of the current user are
/// never changed by the helper.
fn machine_entry<'a>(items: &'a [Item], source: &str, name: &str) -> Option<&'a Item> {
    items.iter().find(|item| item.source.needs_admin() && source_id(item) == source && item.name == name)
}

/// How a startup entry's source travels in a request.
pub fn source_id(item: &Item) -> String {
    format!("{:?}", item.source)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tweakstate::tests::TempDir;
    use opti_win::startup::Source;

    fn item(source: Source, name: &str) -> Item {
        Item {
            name: name.into(),
            title: name.into(),
            command: "x.exe".into(),
            exe: "x.exe".into(),
            exists: true,
            source,
            enabled: true,
        }
    }

    #[test]
    fn helper_changes_only_entries_for_all_users() {
        let items =
            [item(Source::RunUser, "Mine"), item(Source::RunMachine, "Shared"), item(Source::FolderCommon, "Mine")];
        assert_eq!(machine_entry(&items, "RunMachine", "Shared").map(|i| i.source), Some(Source::RunMachine));
        assert!(machine_entry(&items, "RunUser", "Mine").is_none(), "the user's own entry");
        assert!(machine_entry(&items, "RunMachine", "Mine").is_none(), "wrong source");
        assert_eq!(machine_entry(&items, "FolderCommon", "Mine").map(|i| i.source), Some(Source::FolderCommon));
        assert_eq!(source_id(&items[1]), "RunMachine");
    }

    #[test]
    fn helper_cleans_only_locked_categories_and_never_outside_their_folders() {
        let temp = TempDir::new("admin-clean");
        let env = Env::sandbox(&temp.0);
        // "nvidia" (locked): files go, a junction inside leads to a folder that stays.
        let nvidia = temp.folder(r"Drive\NVIDIA");
        std::fs::write(nvidia.join("shader.bin"), b"12345").expect("file");
        let outside = temp.folder("outside");
        std::fs::write(outside.join("secret.txt"), b"keep").expect("secret");
        temp.junction(r"Drive\NVIDIA\swapped", &outside);
        // "temp" (not locked) is not the helper's business even when asked.
        let user_temp = temp.folder(r"Local\Temp");
        std::fs::write(user_temp.join("mine.tmp"), b"x").expect("file");

        let keys = vec!["temp".to_string(), "nvidia".into(), "nvidia".into(), "nonsense".into()];
        let done = clean_at(&env, &keys, SystemTime::now());
        assert_eq!(done, [("nvidia".to_string(), Cleaned { freed: 5, deleted: 1, skipped: 0 })]);
        assert!(!nvidia.join("shader.bin").exists());
        assert!(outside.join("secret.txt").is_file(), "nothing behind the junction is touched");
        assert!(user_temp.join("mine.tmp").is_file(), "the unlocked category is left alone");
        assert!(nvidia.is_dir(), "the category folder itself stays");
    }

    #[test]
    fn requests_name_only_what_to_do() {
        let task = Task::Startup { source: "RunMachine".into(), name: "Shared".into(), enable: false };
        let text = serde_json::to_string(&task).expect("json");
        assert_eq!(serde_json::from_str::<Task>(&text).expect("back"), task);
        let autorun = Task::Autorun { id: Some("service|x".into()), enable: false, restore_point: true };
        let text = serde_json::to_string(&autorun).expect("json");
        assert_eq!(serde_json::from_str::<Task>(&text).expect("back"), autorun);
        let clean = serde_json::to_string(&Task::Clean(vec!["logs".into()])).expect("json");
        assert_eq!(clean, r#"{"Clean":["logs"]}"#, "no paths");
    }

    #[test]
    fn helper_removes_only_listed_programs() {
        let asked: Vec<String> = [
            "Microsoft.BingNews",
            "microsoft.bingnews",
            "Microsoft.WindowsStore",
            "Some.App",
            "king.com.CandyCrushSaga",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(listed_names(&asked), ["Microsoft.BingNews", "king.com.CandyCrushSaga"]);
        let text = serde_json::to_string(&Task::RemoveAppx(vec!["Microsoft.BingNews".into()])).expect("json");
        assert_eq!(text, r#"{"RemoveAppx":["Microsoft.BingNews"]}"#, "names only, no paths or full names");
    }

    #[test]
    fn outcomes_tell_cancel_from_failure() {
        assert!(outcome_from(None, None).cancelled);
        assert!(outcome_from(Some(0), None).failed, "no result file");
        assert!(outcome_from(Some(1), Some("{}")).failed, "non-zero exit");
        assert!(outcome_from(Some(0), Some("not json")).failed);
        let real = Outcome {
            cleaned: vec![("logs".into(), Cleaned { freed: 1, deleted: 1, skipped: 0 })],
            ..Default::default()
        };
        let text = serde_json::to_string(&real).expect("json");
        assert_eq!(outcome_from(Some(0), Some(&text)), real);
    }

    #[test]
    fn helper_takes_windows_from_the_registry() {
        let env = helper_env();
        assert!(env.windir.join("System32").is_dir(), "{:?}", env.windir);
        assert!(env.windir.starts_with(&env.system_root), "{:?} {:?}", env.windir, env.system_root);
    }
}
