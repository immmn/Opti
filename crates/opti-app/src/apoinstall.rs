//! Equalizer APO setup: Opti downloads the pinned installer, checks its SHA-256 and installs it
//! silently through the elevated helper (`fxdevices::Task::InstallApo`), which also turns it on
//! for the default output device. Only on x64 Windows; elsewhere the button opens the download page.

use crate::fxdevices::{self, Outcome, Task};
use crate::{denoiseplugin, fxdialog, state, ui};
use opti_core::i18n;
use opti_win::{apo, devices, hash, system};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

pub const URL: &str = "https://sourceforge.net/projects/equalizerapo/files/1.4.2/EqualizerAPO-x64-1.4.2.exe/download";
/// SHA-256 of the Equalizer APO 1.4.2 x64 installer, computed from our own download on 24.11.2026.
pub const SHA256: &str = "7403be7427bbe1936a40dded082829b6e217fc4f5990fee5cba501f0ae055afa";
/// Its size in bytes: the download percentage is the file size against it.
const SIZE: u64 = 11_980_366;
/// The installer's name in the temporary folder and in the data folder. `curl.exe` gets only
/// this relative ASCII name (see `denoiseplugin::tool`).
const FILE_NAME: &str = "EqualizerAPO-x64-1.4.2.exe";
/// Data-folder subfolder the elevated helper takes the installer from (it takes files only there).
const STAGING: &str = "apo-setup";

const ERR_DOWNLOAD: &str = "apo.err.download";
const ERR_CANCELLED: &str = "apo.err.cancelled";

/// Where the setup is. Shared by every install button.
#[derive(Clone, Debug, PartialEq)]
enum Stage {
    Idle,
    Downloading(u8),
    Checking,
    Installing,
    /// Translation key of the reason.
    Failed(String),
}

static STAGE: Mutex<Stage> = Mutex::new(Stage::Idle);

fn stage() -> Stage {
    STAGE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Sets the stage and updates the buttons (from any thread).
fn set(stage: Stage) {
    *STAGE.lock().unwrap_or_else(|e| e.into_inner()) = stage;
    ui::request_apo_setup();
}

fn busy(stage: &Stage) -> bool {
    matches!(stage, Stage::Downloading(_) | Stage::Checking | Stage::Installing)
}

/// Whether Opti installs Equalizer APO itself: the pinned installer is x64 only. Read from the
/// system, not from this process: x64 Opti also runs on ARM64 Windows under emulation.
pub fn supported() -> bool {
    static SUPPORTED: OnceLock<bool> = OnceLock::new();
    *SUPPORTED.get_or_init(|| {
        let key = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
        system::read_hklm_string(key, "PROCESSOR_ARCHITECTURE", false).is_some_and(|a| a.eq_ignore_ascii_case("AMD64"))
    })
}

/// For the install buttons: (busy, status line, whether the status is an error).
pub fn view() -> (bool, String, bool) {
    let stage = stage();
    let text = match &stage {
        Stage::Idle => String::new(),
        Stage::Downloading(percent) => i18n::tv("apo.downloading", &[("percent", &percent.to_string())]),
        Stage::Checking => i18n::t("apo.checking"),
        Stage::Installing => i18n::t("apo.installing"),
        Stage::Failed(key) => i18n::t(key),
    };
    (busy(&stage), text, matches!(stage, Stage::Failed(_)))
}

/// Screenshots only (`OPTI_SCREENSHOT_APO=busy|error`): the buttons mid-download or after a failure.
pub fn pretend(kind: &str) {
    match kind {
        "busy" => set(Stage::Downloading(45)),
        "error" => set(Stage::Failed(ERR_DOWNLOAD.into())),
        _ => {}
    }
}

/// The install button. Downloads, checks and installs in a background thread, one setup at a time.
pub fn start() {
    if !supported() {
        system::open(apo::DOWNLOAD_URL);
        return;
    }
    if busy(&stage()) {
        return;
    }
    if state::app().sound_available() {
        set(Stage::Idle);
        ui::refresh();
        return;
    }
    set(Stage::Downloading(0));
    std::thread::spawn(|| {
        // A failure inside must not leave the buttons busy forever. Only in debug and tests:
        // release builds abort on panic (Cargo.toml).
        let result = std::panic::catch_unwind(work).unwrap_or_else(|_| Err(fxdevices::ERR_APO_RUN.into()));
        match result {
            Ok(outcome) => {
                set(Stage::Idle);
                let _ = slint::invoke_from_event_loop(move || installed(outcome));
            }
            Err(key) => {
                state::log(&format!("apo: not installed: {key}"));
                set(Stage::Failed(key));
            }
        }
    });
}

/// Equalizer APO is in: Opti picks up the engine and opens "Sound" with the device window,
/// which says how the default device went and lets the user add others.
fn installed(outcome: Outcome) {
    state::app().sound_available();
    ui::open_page("sound");
    fxdialog::open_installed(outcome);
}

/// The whole setup; `Err` — translation key of the reason.
fn work() -> Result<Outcome, String> {
    let temp = std::env::temp_dir().join(format!("opti-apo-{}-{}", std::process::id(), denoiseplugin::random_suffix()));
    std::fs::create_dir(&temp).map_err(|_| ERR_DOWNLOAD.to_string())?;
    let staged = fetch(&temp).and_then(|file| stage_copy(&file));
    let _ = std::fs::remove_dir_all(&temp);
    let staged = staged.map_err(str::to_string)?;
    set(Stage::Installing);
    let device = devices::playing().and_then(|id| guid_of(&id));
    let outcome = fxdevices::run(Task::InstallApo { from: staged.0.join(FILE_NAME), device });
    if outcome.cancelled {
        return Err(ERR_CANCELLED.into());
    }
    if outcome.done.iter().any(|id| id == fxdevices::APO_ID) {
        return Ok(outcome);
    }
    let reason = outcome.errors.iter().find(|(id, _)| id == fxdevices::APO_ID).map(|(_, key)| key.clone());
    Err(reason.unwrap_or_else(|| fxdevices::ERR_APO_RUN.into()))
}

/// Downloads the installer into `temp` and checks it; the path of the checked file.
fn fetch(temp: &Path) -> Result<PathBuf, &'static str> {
    let file = temp.join(FILE_NAME);
    let downloaded = std::thread::scope(|scope| {
        let curl = scope.spawn(|| denoiseplugin::tool("curl.exe", &curl_args(), temp));
        // The percentage is polled only while the download runs.
        let mut shown = 0;
        while !curl.is_finished() {
            std::thread::sleep(Duration::from_millis(250));
            let now = std::fs::metadata(&file).map_or(0, |meta| percent(meta.len()));
            if now != shown {
                shown = now;
                set(Stage::Downloading(now));
            }
        }
        curl.join().ok().flatten()
    });
    downloaded.ok_or(ERR_DOWNLOAD)?;
    set(Stage::Checking);
    if !hash::sha256_file(&file).is_some_and(|digest| hash::hex(&digest).eq_ignore_ascii_case(SHA256)) {
        return Err(fxdevices::ERR_APO_CHECK);
    }
    Ok(file)
}

struct Attempt(PathBuf);

impl Drop for Attempt {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Copies the checked installer into the data folder for the elevated helper, which checks
/// the hash again on its own locked handle.
fn stage_copy(file: &Path) -> Result<Attempt, &'static str> {
    let root = state::data_dir().join(STAGING);
    let dir = root.join(denoiseplugin::random_suffix());
    std::fs::create_dir_all(root).and_then(|()| std::fs::create_dir(&dir)).map_err(|_| fxdevices::ERR_APO_RUN)?;
    let attempt = Attempt(dir);
    std::fs::copy(file, attempt.0.join(FILE_NAME)).map_err(|_| fxdevices::ERR_APO_RUN)?;
    Ok(attempt)
}

/// `curl.exe` arguments: download the installer into [`FILE_NAME`] of the working folder.
fn curl_args() -> Vec<&'static str> {
    // A slow but live download is not cut; a stuck one (under 10 KB/s for 30 s) is.
    let stall = ["--connect-timeout", "15", "--speed-limit", "10000", "--speed-time", "30"];
    let fixed = ["-L", "--fail", "--silent", "--show-error"];
    fixed.into_iter().chain(stall).chain(["-o", FILE_NAME, URL]).collect()
}

/// Download percentage for `bytes` received; 100 only after the check.
fn percent(bytes: u64) -> u8 {
    (bytes.saturating_mul(100) / SIZE).min(99) as u8
}

/// `{0.0.0.00000000}.{guid}` → `{guid}`.
fn guid_of(endpoint: &str) -> Option<String> {
    let (_, guid) = endpoint.rsplit_once('.')?;
    (guid.len() == 38 && guid.starts_with('{') && guid.ends_with('}')).then(|| guid.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installer_attempts_have_separate_folders() {
        let root = state::use_test_data_dir().join(STAGING);
        std::fs::create_dir_all(&root).expect("тека");
        let other = root.join("other.txt");
        std::fs::write(&other, b"keep").expect("запис");
        let first = stage_copy(&other).expect("перша спроба");
        let second = stage_copy(&other).expect("друга спроба");
        let dir = first.0.clone();
        assert_eq!(dir.parent(), Some(root.as_path()));
        drop(first);
        assert!(!dir.exists());
        assert!(second.0.join(FILE_NAME).exists());
        drop(second);
        assert!(stage_copy(&root.join("missing")).is_err());
        assert_eq!(std::fs::read_dir(root).expect("тека").count(), 1);
        assert!(other.exists());
    }

    #[test]
    fn curl_gets_only_relative_ascii_names() {
        let args = curl_args();
        for arg in &args {
            assert!(arg.is_ascii(), "{arg}");
            assert!(*arg == URL || !(arg.contains('\\') || arg.contains('/') || arg.contains(':')), "{arg}");
        }
        let out = args.iter().position(|a| *a == "-o").expect("-o");
        assert_eq!((args[out + 1], args.last().copied()), (FILE_NAME, Some(URL)));
        assert!(URL.starts_with("https://") && URL.contains(FILE_NAME));
    }

    #[test]
    fn percent_follows_the_file_size_and_waits_for_the_check() {
        assert_eq!(percent(0), 0);
        assert_eq!(percent(SIZE / 2), 50);
        assert_eq!(percent(SIZE), 99);
        assert_eq!(percent(SIZE * 3), 99, "a bigger file is not 100 % either");
        assert_eq!(percent(u64::MAX), 99);
    }

    #[test]
    fn guid_comes_from_the_endpoint_id() {
        let guid = "{6c1f4e55-7b0f-4a4e-9e5b-2f2a6b0c1d11}";
        assert_eq!(guid_of(&format!("{{0.0.0.00000000}}.{guid}")), Some(guid.to_string()));
        assert_eq!(guid_of("{0.0.0.00000000}.nonsense"), None);
        assert_eq!(guid_of("no dot"), None);
    }

    #[test]
    fn every_status_has_a_translation() {
        let keys = [
            "apo.downloading",
            "apo.checking",
            "apo.installing",
            "apo.done",
            "engine.setup",
            ERR_DOWNLOAD,
            ERR_CANCELLED,
            fxdevices::ERR_APO_PRESENT,
            fxdevices::ERR_APO_CHECK,
            fxdevices::ERR_APO_RUN,
        ];
        for key in keys {
            assert_ne!(i18n::t(key), key, "no translation");
        }
        assert!(i18n::tv("apo.downloading", &[("percent", "45")]).contains("45"));
    }

    /// The real 12 MB download and the pinned hash; nothing is run. Needs the network:
    /// `cargo test -p opti-app real_download -- --ignored` with a test `OPTI_DATA_DIR`.
    #[test]
    #[ignore = "network"]
    fn real_download_matches_the_pinned_hash() {
        let temp = std::env::temp_dir().join(format!("opti-apo-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir(&temp).expect("temp folder");
        let result = fetch(&temp);
        let size = std::fs::metadata(temp.join(FILE_NAME)).map(|m| m.len()).ok();
        let _ = std::fs::remove_dir_all(&temp);
        assert_eq!(result.map(|p| p.file_name().map(|n| n.to_owned())), Ok(Some(FILE_NAME.into())));
        assert_eq!(size, Some(SIZE));
    }
}
