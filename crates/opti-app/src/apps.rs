//! "Programs" outside the window: running `winget`, the saved result of the last check
//! (`apps.json`) and the daily check in the background.

use crate::state;
use opti_core::apps::upgrades::{self, Checked, Outcome};
use opti_core::fsutil::{load_json, write_json, Load};
use opti_win::tweaksys;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

/// How long a check may take before winget is stopped.
const CHECK_LIMIT: Duration = Duration::from_secs(180);
/// How long one update may take (big installers are slow).
const UPDATE_LIMIT: Duration = Duration::from_secs(1800);

/// winget result codes that mean "nothing installed matches": an empty list, not a failure.
const NOTHING_FOUND: [u32; 2] = [0x8A15_0014, 0x8A15_002B];

/// One winget at a time: a check and an update would fight over the same sources.
static WINGET: Mutex<()> = Mutex::new(());

/// `winget.exe`: the App Installer alias of this user. Processes not started by Explorer often
/// lack `WindowsApps` in `PATH`, so the path is built here.
pub fn winget() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    let path = PathBuf::from(local).join(r"Microsoft\WindowsApps\winget.exe");
    path.exists().then_some(path)
}

fn path() -> PathBuf {
    state::data_dir().join("apps.json")
}

/// What the last check found (empty if never).
pub fn load() -> Checked {
    match load_json(&path()) {
        Load::Ok(c) => c,
        _ => Checked::default(),
    }
}

fn save(checked: &Checked) {
    if let Err(e) = write_json(&path(), checked) {
        state::log(&format!("apps: apps.json not written: {e}"));
    }
}

/// Why a check gave no list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckError {
    /// No winget on this PC.
    Missing,
    /// winget failed (no network, broken source…).
    Failed,
}

/// Asks winget for updates and saves the answer. Blocks for seconds: not on the window thread.
pub fn check() -> Result<(), CheckError> {
    let exe = winget().ok_or(CheckError::Missing)?;
    let _one = WINGET.lock().unwrap_or_else(|e| e.into_inner());
    let args = ["upgrade", "--source", "winget", "--accept-source-agreements", "--disable-interactivity"];
    let (code, text) = tweaksys::run_limited_in(&exe.to_string_lossy(), &args, None, CHECK_LIMIT);
    let items = upgrades::parse(&text);
    if code != 0 && items.is_empty() && !NOTHING_FOUND.contains(&(code as u32)) {
        state::log(&format!(
            "apps: winget upgrade exited with {code:#x}: {}",
            text.trim().lines().last().unwrap_or("")
        ));
        return Err(CheckError::Failed);
    }
    let checked = Checked { at: crate::play::now(), items };
    save(&checked);
    state::log(&format!("apps: {} updates found", checked.items.len()));
    // Публікуємо до звільнення WINGET, щоб наступна відповідь не випередила цю.
    crate::appspage::checked(checked);
    Ok(())
}

/// Updates one program. Blocks (minutes for a big installer).
pub fn update(id: &str) -> Outcome {
    let Some(exe) = winget() else { return Outcome::Other(u32::MAX) };
    let _one = WINGET.lock().unwrap_or_else(|e| e.into_inner());
    let args = [
        "upgrade",
        "--id",
        id,
        "--exact",
        "--source",
        "winget",
        "--silent",
        "--accept-package-agreements",
        "--accept-source-agreements",
        "--disable-interactivity",
    ];
    let (code, text) = tweaksys::run_limited_in(&exe.to_string_lossy(), &args, None, UPDATE_LIMIT);
    let outcome = Outcome::from_code(code);
    if outcome.updated() {
        forget(id);
    } else {
        state::log(&format!("apps: update {id} exited with {code:#x}: {}", text.trim().lines().last().unwrap_or("")));
    }
    state::log(&format!("apps: update {id}: {outcome:?}"));
    outcome
}

/// Takes an updated program off the saved list, so the Home advice is right without a new check.
fn forget(id: &str) {
    let mut checked = load();
    let before = checked.items.len();
    checked.items.retain(|u| !u.id.eq_ignore_ascii_case(id));
    if checked.items.len() != before {
        save(&checked);
    }
}

/// The daily check in the background: the first one some minutes after the start, then a day
/// after the last one. The thread sleeps between checks; it lives as long as Opti.
pub fn start_daily() {
    std::thread::Builder::new()
        .name("opti-apps".into())
        .spawn(|| {
            // After a failed check (no network) the next try waits an hour, not minutes.
            let mut wait = upgrades::next_check_in(load().at, crate::play::now());
            loop {
                std::thread::sleep(Duration::from_secs(wait));
                match check() {
                    Ok(_) => {
                        crate::home::mark_stale();
                        let _ = slint::invoke_from_event_loop(crate::ui::refresh);
                        wait = upgrades::EVERY;
                    }
                    Err(CheckError::Missing) => return,
                    Err(CheckError::Failed) => wait = 3_600,
                }
            }
        })
        .ok();
}
