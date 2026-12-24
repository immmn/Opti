//! Equalizer APO на пристроях і плагін шумоприглушення — зміни, яким потрібні права адміністратора.
//!
//! Їх виконує окремий процес — той самий `Opti.exe --fx-devices <файл результату> <запит>`,
//! запущений через UAC, як і виконавець оптимізацій (`tweakstate`). У запиті — лише що змінити;
//! план змін у реєстрі виконавець складає сам зі знімка пристрою, тож запит не продиктує йому записи.
//! У пісочниці (`OPTI_FX_SANDBOX=1`) усе виконується тут-таки, без UAC і без перезапуску служби.

use crate::{apoinstall, denoiseplugin, helperfile, state, tweakstate};
use opti_core::audio::denoise;
use opti_core::audio::fx::{self, Flow, Refusal};
use opti_win::fxreg::{self, Root};
use opti_win::{apo, hash, procs, services, system};
use serde::{Deserialize, Serialize};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const FLAG: &str = "--fx-devices";
const RESULT_FILE: &str = "fx-result.json";

pub const ERR_LEGACY: &str = "fx.err.legacy";
pub const ERR_NEWER: &str = "fx.err.newer";
pub const ERR_UNUSUAL: &str = "fx.err.unusual";
pub const ERR_WRITE: &str = "fx.err.write";
const ERR_INCOMPLETE: &str = "fx.err.incomplete";
pub const ERR_PLUGIN: &str = "fx.err.plugin";
pub const ERR_APO_PRESENT: &str = "apo.err.present";
pub const ERR_APO_CHECK: &str = "apo.err.check";
pub const ERR_APO_RUN: &str = "apo.err.run";
/// Equalizer APO itself in an [`Outcome`] (`done` / `errors`).
pub const APO_ID: &str = "EqualizerAPO";

/// How long the silent installer may run before it counts as failed.
const INSTALL_TIMEOUT: Duration = Duration::from_secs(300);
/// Device windows Equalizer APO opens by itself after installing (1.4 and older); Opti turns devices on itself.
const SELECTORS: [&str; 2] = ["deviceselector.exe", "configurator.exe"];
/// How long to wait for those windows to appear after the installer has finished.
const SELECTOR_WAIT: Duration = Duration::from_secs(15);

/// Увімкнути (`enable`) чи вимкнути Equalizer APO на пристрої.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Change {
    pub flow: Flow,
    /// `{guid}` кінцевої точки, як у реєстрі.
    pub guid: String,
    pub enable: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Task {
    Devices(Vec<Change>),
    /// Скопіювати файл із теки даних у `<InstallPath>\VSTPlugins\Opti\`.
    InstallPlugin {
        from: PathBuf,
    },
    /// Silently install Equalizer APO from a checked installer in the data folder, then turn it
    /// on for the output device `device` (`{guid}`) when one is given.
    InstallApo {
        from: PathBuf,
        device: Option<String>,
    },
}

#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Outcome {
    /// Пристрої (`guid`), стан яких тепер такий, як просили; для плагіна — ім'я файлу.
    pub done: Vec<String>,
    /// Помилки: (`guid` або ім'я файлу плагіна, ключ перекладу `fx.err.*`).
    pub errors: Vec<(String, String)>,
    /// Користувач відмовився в запиті UAC — нічого не змінено.
    pub cancelled: bool,
    /// Аудіослужбу перезапущено.
    pub restarted: bool,
    /// Справжні пристрої змінено, а аудіослужбу перезапустити не вдалося — нові APO запрацюють
    /// після перезавантаження ПК. У пісочниці служба не чіпається, тож тут завжди `false`.
    #[serde(default)]
    pub restart_failed: bool,
}

/// Резервні копії ключів пристроїв перед зміною (Ruling 6) — підтека теки даних.
const BACKUP_DIR: &str = "fx-backup";

/// Тека плагінів Opti всередині теки встановлення Equalizer APO (`VSTPlugins\Opti`) —
/// та сама, на яку вказує рядок `VSTPlugin:` у конфігу.
pub(crate) fn plugin_dir(install_dir: &Path) -> PathBuf {
    install_dir.join(denoise::VST_DIR).join(denoise::PLUGIN_DIR)
}

/// Виконує завдання: тут (є права або пісочниця), інакше — через виконавця з UAC.
/// Блокує, тож викликати з фонового потоку.
pub fn run(task: Task) -> Outcome {
    let root = Root::current();
    let apo_override = std::env::var_os(apo::OVERRIDE_ENV).is_some();
    if needs_uac(&task, &root, apo_override, system::is_admin()) {
        run_elevated(task)
    } else {
        run_at(&root, &state::data_dir(), apo::install_dir().as_deref(), &task)
    }
}

/// Тіло виконавця (`Opti.exe --fx-devices <файл результату> <запит>`), запущеного з правами
/// адміністратора. Запит — у командному рядку (див. [`helperfile::encode`]).
/// `Err` — результату не записано: процес завершується з помилкою.
pub fn run_helper(result_file: &str, request: &str) -> std::io::Result<()> {
    let Some((dir, result)) = helper_paths(Path::new(result_file), &state::data_dir()) else {
        state::log(&format!("fx: helper refused a result file outside the data folder: {result_file}"));
        return Err(ErrorKind::PermissionDenied.into());
    };
    let Some(task) = helperfile::decode::<Task>(request) else { return Err(ErrorKind::InvalidInput.into()) };
    // Тека даних — тека файлу результату: у виконавця з іншим обліковим записом `state::data_dir()` інша.
    // Теку Equalizer APO — лише з реєстру: `OPTI_APO_DIR` виконавцеві з правами не указ.
    let outcome = run_at(&Root::current(), &dir, apo::registered_install_dir().as_deref(), &task);
    tweakstate::write_new(&result, &serde_json::to_string(&outcome)?)
}

/// Тека даних і файл результату для виконавця: лише в теці даних (див. [`tweakstate::helper_dir`]).
fn helper_paths(result_file: &Path, data_dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let dir = tweakstate::helper_dir(result_file, RESULT_FILE, data_dir)?;
    let result = dir.join(RESULT_FILE);
    Some((dir, result))
}

/// Чи потрібен запит UAC: без прав адміністратора — лише для справжнього реєстру й справжньої
/// теки Equalizer APO (`apo_override` — підставна тека з `OPTI_APO_DIR`).
fn needs_uac(task: &Task, root: &Root, apo_override: bool, admin: bool) -> bool {
    let real = match task {
        Task::Devices(_) => *root == Root::Real,
        Task::InstallPlugin { .. } => !apo_override,
        // The installer always changes the real system.
        Task::InstallApo { .. } => true,
    };
    real && !admin
}

/// Через виконавця з UAC: запит — у командному рядку, результат — у теці даних (див. [`helper_paths`]).
fn run_elevated(task: Task) -> Outcome {
    let dir = state::data_dir();
    let result_file = dir.join(RESULT_FILE);
    let asked = match &task {
        Task::Devices(changes) => changes.clone(),
        Task::InstallPlugin { .. } | Task::InstallApo { .. } => Vec::new(),
    };
    let (launch, result) =
        if let Some(arg) = helperfile::encode(&task).filter(|_| std::fs::create_dir_all(&dir).is_ok()) {
            let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            let params = format!("{FLAG} \"{}\" {arg}", result_file.to_string_lossy());
            state::log(&format!("fx: elevated {task:?}"));
            // Без обмеження, як у виконавця оптимізацій: інакше інтерфейс сказав би про результат,
            // поки виконавець ще працює.
            tweakstate::ask_helper(&result_file, || system::launch_elevated(&exe, &params, system::WAIT_FOREVER))
        } else {
            // Запит не записався — те саме, що виконавець, який нічого не сказав.
            (system::Launch::Failed(1), None)
        };
    let mut outcome = outcome_from(launch, result.as_deref(), &asked);
    if let Task::InstallPlugin { from } = &task {
        if !outcome.cancelled && outcome.done.is_empty() && outcome.errors.is_empty() {
            outcome.errors.push((plugin_id(from), ERR_PLUGIN.to_string()));
        }
    }
    if let Task::InstallApo { .. } = &task {
        let said = outcome.done.iter().chain(outcome.errors.iter().map(|(id, _)| id)).any(|id| id == APO_ID);
        if !outcome.cancelled && !said {
            outcome.errors.push((APO_ID.to_string(), ERR_APO_RUN.to_string()));
        }
    }
    outcome
}

/// Підсумок виконавця з UAC. `Launch::Cancelled` — користувач відмовився, нічого не змінено.
/// Виконавець завершився з кодом, відмінним від 0, або результату немає чи він зіпсований —
/// кожна зміна невдала: краще перечитати стан пристроїв, ніж сказати «Готово».
fn outcome_from(launch: system::Launch, result: Option<&str>, asked: &[Change]) -> Outcome {
    if launch == system::Launch::Cancelled {
        return Outcome { cancelled: true, ..Default::default() };
    }
    result
        .filter(|_| launch == system::Launch::Exited(0))
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or_else(|| Outcome {
            errors: asked.iter().map(|change| (change.guid.clone(), ERR_WRITE.to_string())).collect(),
            ..Default::default()
        })
}

/// Виконує завдання тут-таки, у корені реєстру `root`. `data_dir` — тека даних (резервні копії
/// пишуться в неї, і лише з неї береться плагін), `install_dir` — тека встановлення Equalizer APO.
fn run_at(root: &Root, data_dir: &Path, install_dir: Option<&Path>, task: &Task) -> Outcome {
    let mut outcome = Outcome::default();
    match task {
        Task::Devices(changes) => {
            let mut changed = false;
            for change in changes {
                match change_device(root, data_dir, change) {
                    Step::Changed => {
                        changed = true;
                        outcome.done.push(change.guid.clone());
                    }
                    Step::Refused(refusal) => refused(&mut outcome, &change.guid, refusal),
                    Step::Failed(key) => outcome.errors.push((change.guid.clone(), key.to_string())),
                }
            }
            // Нові APO аудіослужба бере лише під час запуску. У пісочниці служба ні до чого.
            // Пристрій, на якому `apply_at` зупинився посередині, змінено частково, але зміною
            // не вважається: служба заради нього не перезапускається. Автоматичного відкату
            // немає — резервна копія для відновлення вручну; запис у `Child APOs`, що лишився
            // без Equalizer APO, прибирає вимкнення пристрою (`fx::uninstall`).
            if changed && *root == Root::Real {
                let restart = services::restart("Audiosrv", 10_000);
                if let Err(code) = restart {
                    state::log(&format!("fx: Audiosrv restart failed: {code}"));
                }
                outcome.restarted = restart.is_ok();
                outcome.restart_failed = restart.is_err();
            }
        }
        Task::InstallApo { from, device } => {
            let present = apo::registered_install_dir().is_some();
            match install_apo(from, data_dir, present, apoinstall::SHA256, run_installer) {
                Ok(()) => {
                    outcome.done.push(APO_ID.to_string());
                    if let Some(dir) = apo::registered_install_dir() {
                        close_selectors(&dir);
                    }
                    if let Some(guid) = device {
                        let change = Change { flow: Flow::Render, guid: guid.clone(), enable: true };
                        let devices = run_at(root, data_dir, install_dir, &Task::Devices(vec![change]));
                        outcome.done.extend(devices.done);
                        outcome.errors.extend(devices.errors);
                        outcome.restarted = devices.restarted;
                        outcome.restart_failed = devices.restart_failed;
                    }
                }
                Err(key) => {
                    state::log(&format!("fx: Equalizer APO not installed: {key}"));
                    outcome.errors.push((APO_ID.to_string(), key.to_string()));
                }
            }
        }
        Task::InstallPlugin { from } => {
            let id = plugin_id(from);
            match install_plugin(from, data_dir, install_dir, denoiseplugin::DLL_SHA256) {
                Ok(()) => outcome.done.push(id),
                Err(text) => {
                    state::log(&format!("fx: plugin {from:?}: {text}"));
                    outcome.errors.push((id, ERR_PLUGIN.to_string()));
                }
            }
        }
    }
    state::log(&format!("fx: done {:?} errors {:?} restarted {}", outcome.done, outcome.errors, outcome.restarted));
    outcome
}

/// Чим закінчилася зміна одного пристрою.
enum Step {
    Changed,
    /// План не складено (див. [`refused`]).
    Refused(Refusal),
    /// Ключ перекладу помилки.
    Failed(&'static str),
}

/// Одна зміна: знімок → план → резервна копія → запис. План складається тут, зі знімка.
fn change_device(root: &Root, data_dir: &Path, change: &Change) -> Step {
    let (flow, guid) = (change.flow, change.guid.as_str());
    // Неправильний `guid` або пристрою немає — нічого не читаємо й не пишемо: інакше увімкнення
    // створило б у реєстрі ключі пристрою, якого немає.
    if !fxreg::endpoint_exists_at(root, flow, guid) {
        state::log(&format!("fx: no such device {flow:?} {guid:?}"));
        return Step::Failed(ERR_WRITE);
    }
    let backup = match fxreg::backup_at(root, flow, guid) {
        Ok(backup) => backup,
        Err(e) => {
            state::log(&format!("fx: read of {guid} failed: {e}"));
            return Step::Failed(ERR_WRITE);
        }
    };
    let plan = if change.enable { fx::install(flow, &backup.snapshot) } else { fx::uninstall(flow, &backup.snapshot) };
    let ops = match plan {
        Ok(ops) => ops,
        Err(refusal) => return Step::Refused(refusal),
    };
    // Ruling F: такого пристрою `apply` не змінює — кажемо про це окремо, без резервної копії.
    if backup.unusual() {
        return Step::Failed(ERR_UNUSUAL);
    }
    if let Err(e) = write_backup(data_dir, guid, &backup.json()) {
        state::log(&format!("fx: backup of {guid} failed: {e}"));
        return Step::Failed(ERR_WRITE);
    }
    match backup.apply(&ops) {
        Ok(()) => Step::Changed,
        Err(fxreg::ApplyError::Incomplete(text)) => {
            state::log(&format!("fx: {text}"));
            Step::Failed(ERR_INCOMPLETE)
        }
        Err(fxreg::ApplyError::Write(text)) => {
            state::log(&format!("fx: {text}"));
            Step::Failed(ERR_WRITE)
        }
    }
}

/// План не складено: «уже так, як просили» — успіх, решта — помилка з ключем перекладу.
fn refused(outcome: &mut Outcome, guid: &str, refusal: Refusal) {
    let key = match refusal {
        Refusal::AlreadyInstalled | Refusal::NotInstalled => return outcome.done.push(guid.to_string()),
        Refusal::LegacyInstall => ERR_LEGACY,
        Refusal::NewerVersion => ERR_NEWER,
        Refusal::Incomplete => ERR_INCOMPLETE,
    };
    outcome.errors.push((guid.to_string(), key.to_string()));
}

/// Резервна копія в `<тека даних>\fx-backup\<guid>-<РРРРММДД-ГГХХСС>.json`. Наявний файл
/// не перезаписується: друга зміна за ту саму секунду отримує номер.
fn write_backup(data_dir: &Path, guid: &str, backup: &serde_json::Value) -> std::io::Result<()> {
    use std::io::Write;
    let dir = data_dir.join(BACKUP_DIR);
    std::fs::create_dir_all(&dir)?;
    // Тека даних належить користувачеві: посилання замість `fx-backup` повело б запис виконавця
    // з правами в чужу теку.
    if tweakstate::is_reparse_point(&dir) {
        return Err(std::io::Error::other("fx-backup — посилання, а не тека"));
    }
    let text = serde_json::to_string_pretty(backup)?;
    let (guid, stamp) = (guid.to_ascii_lowercase(), system::local_stamp());
    for n in 1..=100 {
        let name = if n == 1 { format!("{guid}-{stamp}.json") } else { format!("{guid}-{stamp}-{n}.json") };
        match std::fs::OpenOptions::new().write(true).create_new(true).open(dir.join(name)) {
            Ok(mut file) => return file.write_all(text.as_bytes()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// Ім'я плагіна у звіті — ім'я файлу.
fn plugin_id(from: &Path) -> String {
    from.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Копіює плагін у `<install_dir>\VSTPlugins\Opti\` (тека створюється). Джерело — лише файл
/// у теці даних; шляхи порівнюються після розкриття `..` і посилань. Пишуться лише байти
/// з SHA-256 `expected` (див. [`denoiseplugin::write_verified`]).
fn install_plugin(from: &Path, data_dir: &Path, install_dir: Option<&Path>, expected: &str) -> Result<(), String> {
    let source = from.canonicalize().map_err(|e| e.to_string())?;
    let data = data_dir.canonicalize().map_err(|e| e.to_string())?;
    if !source.starts_with(&data) || !source.is_file() {
        return Err("джерело — не файл у теці даних".into());
    }
    let target = plugin_dir(install_dir.ok_or("Equalizer APO не знайдено")?);
    denoiseplugin::write_verified(&source, &target, expected).map_err(|fail| format!("{fail:?}"))
}

/// Runs the Equalizer APO installer `from` (only a file in the data folder) when Equalizer APO
/// is not installed yet (`present`). From the hash check until `run` returns the file stays open
/// with writing and deleting denied, so nobody can swap it in between.
fn install_apo(
    from: &Path,
    data_dir: &Path,
    present: bool,
    expected: &str,
    run: impl FnOnce(&Path) -> Option<i32>,
) -> Result<(), &'static str> {
    use std::io::Read;
    use std::os::windows::fs::OpenOptionsExt;
    /// `FILE_SHARE_READ`: while the file is open here, others may only read it.
    const SHARE_READ: u32 = 1;
    if present {
        return Err(ERR_APO_PRESENT);
    }
    let source = plain_path(&from.canonicalize().map_err(|_| ERR_APO_CHECK)?);
    let data = plain_path(&data_dir.canonicalize().map_err(|_| ERR_APO_CHECK)?);
    if !source.starts_with(&data) || !source.is_file() {
        return Err(ERR_APO_CHECK);
    }
    let mut file =
        std::fs::OpenOptions::new().read(true).share_mode(SHARE_READ).open(&source).map_err(|_| ERR_APO_CHECK)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|_| ERR_APO_CHECK)?;
    if !hash::sha256(&bytes).is_some_and(|digest| hash::hex(&digest).eq_ignore_ascii_case(expected)) {
        return Err(ERR_APO_CHECK);
    }
    let code = run(&source);
    drop(file);
    if code == Some(0) {
        Ok(())
    } else {
        state::log(&format!("fx: Equalizer APO installer exit code {code:?}"));
        Err(ERR_APO_RUN)
    }
}

/// `\\?\C:\…` → `C:\…`: `canonicalize` gives the verbatim form, which programs may not take as
/// their own path. Network (`UNC`) paths stay as they are.
fn plain_path(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => path.to_path_buf(),
    }
}

/// The silent installer (`/S`); `None` — it did not start or ran longer than [`INSTALL_TIMEOUT`].
fn run_installer(path: &Path) -> Option<i32> {
    let mut child = std::process::Command::new(path).arg("/S").spawn().ok()?;
    let deadline = Instant::now() + INSTALL_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.code(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(250)),
            _ => {
                let _ = child.kill();
                return None;
            }
        }
    }
}

/// Of `running` (pid, full exe path), the Equalizer APO device windows started from `dir`.
fn selectors_in(running: &[(u32, String)], dir: &Path) -> Vec<u32> {
    let prefix = format!("{}\\", dir.to_string_lossy().trim_end_matches('\\').to_lowercase());
    running
        .iter()
        .filter(|(_, path)| {
            let path = path.to_lowercase();
            let name = path.rsplit('\\').next().unwrap_or_default();
            path.starts_with(&prefix) && SELECTORS.contains(&name)
        })
        .map(|(pid, _)| *pid)
        .collect()
}

/// Closes the device window Equalizer APO opens after installing: Opti turns devices on itself.
/// Waits up to [`SELECTOR_WAIT`] for it to appear; other programs' processes are never touched.
fn close_selectors(dir: &Path) {
    let deadline = Instant::now() + SELECTOR_WAIT;
    while Instant::now() < deadline {
        let running: Vec<(u32, String)> = procs::list()
            .into_iter()
            .filter(|(_, name)| SELECTORS.contains(&name.as_str()))
            .filter_map(|(pid, _)| procs::path(pid).map(|path| (pid, path)))
            .collect();
        let pids = selectors_in(&running, dir);
        if !pids.is_empty() {
            let targets: Vec<(u32, u64)> =
                pids.iter().filter_map(|&pid| procs::created(pid).map(|created| (pid, created))).collect();
            let ended = procs::terminate(&targets, 3_000);
            state::log(&format!("fx: closed Equalizer APO device window: {ended:?}"));
            return;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tweakstate::tests::TempDir;
    use opti_core::audio::denoise::PLUGIN_FILE;
    use opti_core::audio::fx::{PRE_MIX, SFX};
    use opti_win::reg::{self, Hive};

    /// `REG_SZ` з WinAPI.
    const REG_SZ: u32 = 1;
    const RENDER: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render";
    const CAPTURE: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Capture";
    const NV_SFX: &str = "{C9453E73-8C5C-4463-9984-AF8BAB2F5447}";

    /// Власні пісочниця реєстру й тимчасова тека тесту (`data` — тека даних, `apo` — тека
    /// встановлення Equalizer APO). Прибираються й тоді, коли тест упав.
    struct Scratch {
        key: String,
        dir: PathBuf,
    }

    impl Scratch {
        fn new(test: &str) -> Scratch {
            let pid = std::process::id();
            let key = format!(r"{}\test-fxdevices-{test}-{pid}", fxreg::SANDBOX);
            let dir = std::env::temp_dir().join(format!("opti-fxdevices-{test}-{pid}"));
            reg::delete_tree(Hive::CurrentUser, &key).expect("старі залишки");
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("data")).expect("тека даних");
            std::fs::create_dir_all(dir.join("apo")).expect("тека Equalizer APO");
            Scratch { key, dir }
        }

        fn root(&self) -> Root {
            Root::Sandbox(self.key.clone())
        }

        fn data(&self) -> PathBuf {
            self.dir.join("data")
        }

        fn apo(&self) -> PathBuf {
            self.dir.join("apo")
        }

        /// Рядок у ключі пристрою: шлях `HKLM` → той самий шлях у пісочниці.
        fn write(&self, path: &str, name: &str, text: &str) {
            let data: Vec<u8> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            reg::set_value(Hive::CurrentUser, &format!(r"{}\{path}", self.key), name, REG_SZ, &data)
                .expect("запис у пісочницю");
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = reg::delete_tree(Hive::CurrentUser, &self.key);
            // Спільний ключ пісочниці — лише якщо в ньому вже нічого немає (інші тести не зачіпаються).
            let _ = reg::delete_key(Hive::CurrentUser, fxreg::SANDBOX);
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn change(flow: Flow, guid: &str, enable: bool) -> Change {
        Change { flow, guid: guid.to_string(), enable }
    }

    fn errors(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter().map(|(id, key)| (id.to_string(), key.to_string())).collect()
    }

    #[test]
    fn helper_paths_accept_only_the_data_folder() {
        let temp = TempDir::new("fx-helper-paths");
        let data = temp.folder(r"u\AppData\Local\Opti\v3");
        let real = data.canonicalize().expect("справжній шлях");
        let paths = helper_paths(&data.join(RESULT_FILE), &data).expect("тека даних");
        assert_eq!(paths, (real.clone(), real.join(RESULT_FILE)));
        // Тека даних іншого облікового запису (UAC з іншим адміністратором).
        let other = temp.folder(r"admin\AppData\Local\Opti\v3");
        assert_eq!(helper_paths(&other.join(RESULT_FILE), &data).map(|p| p.0), other.canonicalize().ok());
        assert!(helper_paths(&data.join("evil.json"), &data).is_none());
        // Файл результату виконавця оптимізацій — не цьому виконавцю.
        assert!(helper_paths(&data.join("tweak-result.json"), &data).is_none());
        assert!(helper_paths(Path::new(r"C:\Windows\System32\fx-result.json"), &data).is_none());
        // З'єднання замість теки даних (див. `tweakstate::helper_dir`).
        let link = temp.junction(r"evil\AppData\Local\Opti\v3", &temp.folder("target"));
        assert!(helper_paths(&link.join(RESULT_FILE), &data).is_none());
        assert!(helper_paths(&link.join(RESULT_FILE), &link).is_none());
    }

    #[test]
    fn helper_fails_when_it_cannot_write_the_result() {
        let temp = TempDir::new("fx-helper-write");
        let file = temp.folder(r"Opti\v3").join(RESULT_FILE);
        // Жодного пристрою: виконавець нічого не змінює, лише пише результат.
        let request = helperfile::encode(&Task::Devices(Vec::new())).expect("запит");
        let held = tweakstate::tests::locked(&file, "старий");
        assert!(run_helper(&file.to_string_lossy(), &request).is_err());
        drop(held);
        assert!(run_helper(&file.to_string_lossy(), &request).is_ok());
        assert!(serde_json::from_str::<Outcome>(&std::fs::read_to_string(&file).expect("результат")).is_ok());
    }

    #[test]
    fn plugin_source_must_be_inside_the_data_folder() {
        let s = Scratch::new("plugin");
        let target = s.apo().join("VSTPlugins").join("Opti");
        let outside = s.dir.join("outside.dll");
        std::fs::write(&outside, b"MZ").expect("файл поза текою даних");
        for from in [
            PathBuf::from(r"C:\Windows\x.dll"),
            outside.clone(),
            s.data().join("..").join("outside.dll"),
            // Тека, а не файл.
            s.data(),
        ] {
            let outcome = run_at(&s.root(), &s.data(), Some(&s.apo()), &Task::InstallPlugin { from: from.clone() });
            assert!(outcome.done.is_empty(), "{from:?}");
            assert_eq!(outcome.errors.len(), 1, "{from:?}");
            assert_eq!(outcome.errors[0].1, ERR_PLUGIN, "{from:?}");
        }
        assert!(!target.exists(), "нічого не скопійовано");

        // Файл із теки даних із правильним хешем копіюється, тека `VSTPlugins\Opti` створюється.
        // Ім'я в теці Equalizer APO — завжди `PLUGIN_FILE`, хоч яке ім'я в запиті.
        let dll = s.data().join("plugins").join("rnnoise.dll");
        std::fs::create_dir_all(s.data().join("plugins")).expect("тека плагінів");
        std::fs::write(&dll, b"MZ plugin").expect("плагін");
        let right = opti_win::hash::hex(&opti_win::hash::sha256(b"MZ plugin").expect("хеш"));
        assert_eq!(install_plugin(&dll, &s.data(), Some(&s.apo()), &right), Ok(()));
        let written: Vec<_> =
            std::fs::read_dir(&target).expect("тека").filter_map(|e| e.ok()).map(|e| e.file_name()).collect();
        assert_eq!(written, [PLUGIN_FILE]);
        assert_eq!(std::fs::read(target.join(PLUGIN_FILE)).expect("копія"), b"MZ plugin");

        // З'єднання замість `VSTPlugins\Opti` — відмова, крізь нього нічого не записано.
        let temp = TempDir::new("fx-plugin-link");
        let elsewhere = temp.folder("elsewhere");
        let apo = temp
            .junction(r"apo\VSTPlugins\Opti", &elsewhere)
            .parent()
            .and_then(Path::parent)
            .expect("тека")
            .to_path_buf();
        assert!(install_plugin(&dll, &s.data(), Some(&apo), &right).is_err());
        assert_eq!(std::fs::read_dir(&elsewhere).expect("тека").count(), 0);

        // Equalizer APO не знайдено — помилка.
        assert!(install_plugin(&dll, &s.data(), None, &right).is_err());
    }

    #[test]
    fn plugin_with_a_wrong_hash_is_refused() {
        let s = Scratch::new("plugin-hash");
        let dll = s.data().join("plugins").join(PLUGIN_FILE);
        std::fs::create_dir_all(s.data().join("plugins")).expect("тека плагінів");
        std::fs::write(&dll, b"MZ not the real plugin").expect("плагін");
        let outcome = run_at(&s.root(), &s.data(), Some(&s.apo()), &Task::InstallPlugin { from: dll });
        assert_eq!(outcome.errors, errors(&[(PLUGIN_FILE, ERR_PLUGIN)]));
        assert!(outcome.done.is_empty());
        assert!(!s.apo().join("VSTPlugins").exists(), "у теці Equalizer APO нічого не з'явилося");
    }

    #[test]
    fn refusals_become_readable_errors() {
        let mut outcome = Outcome::default();
        refused(&mut outcome, "{a}", Refusal::LegacyInstall);
        refused(&mut outcome, "{b}", Refusal::NewerVersion);
        // Стан уже такий, як просили.
        refused(&mut outcome, "{c}", Refusal::AlreadyInstalled);
        refused(&mut outcome, "{d}", Refusal::NotInstalled);
        assert_eq!(outcome.errors, errors(&[("{a}", ERR_LEGACY), ("{b}", ERR_NEWER)]));
        assert_eq!(outcome.done, ["{c}", "{d}"]);
        // Кожен ключ помилки має переклад в обох словниках (англійський без ключа взяв би український).
        for key in [ERR_LEGACY, ERR_NEWER, ERR_UNUSUAL, ERR_WRITE, ERR_INCOMPLETE, ERR_PLUGIN] {
            let (uk, en) = (opti_core::i18n::tl("uk", key), opti_core::i18n::tl("en", key));
            assert!(uk != key && en != key && en != uk, "{key}: {uk} / {en}");
        }
    }

    #[test]
    fn sandbox_runs_without_uac_and_without_service_restart() {
        let s = Scratch::new("sandbox");
        let fresh = "{00000000-0000-0000-0000-0000000000c1}";
        let legacy = "{00000000-0000-0000-0000-0000000000c2}";
        let bare = "{00000000-0000-0000-0000-0000000000c3}";
        let absent = "{00000000-0000-0000-0000-0000000000c5}";
        s.write(&format!(r"{RENDER}\{fresh}\FxProperties"), SFX, NV_SFX);
        // Equalizer APO без запису в `Child APOs` — встановлено старим форматом.
        s.write(&format!(r"{RENDER}\{legacy}\FxProperties"), SFX, PRE_MIX);
        // Мікрофон без `FxProperties`: пристрій є, Equalizer APO немає.
        s.write(&format!(r"{CAPTURE}\{bare}\Properties"), "{a45c254e-df1c-4efd-8020-67d146a850e0},2", "Мікрофон");
        let task = Task::Devices(vec![
            change(Flow::Render, fresh, true),
            change(Flow::Render, legacy, false),
            change(Flow::Capture, bare, false),
            // Пристрою немає зовсім: його ключі не створюються.
            change(Flow::Render, absent, true),
        ]);
        // Без прав: у пісочниці — тут-таки, у справжньому реєстрі — через UAC.
        assert!(!needs_uac(&task, &s.root(), false, false));
        assert!(needs_uac(&task, &Root::Real, false, false));
        assert!(!needs_uac(&task, &Root::Real, false, true));

        let outcome = run_at(&s.root(), &s.data(), None, &task);
        assert_eq!(outcome.done, [fresh, bare]);
        assert_eq!(outcome.errors, errors(&[(legacy, ERR_LEGACY), (absent, ERR_WRITE)]));
        assert!(!fxreg::endpoint_exists_at(&s.root(), Flow::Render, absent), "ключ пристрою не створено");
        assert!(!outcome.restarted && !outcome.restart_failed && !outcome.cancelled);
        assert!(fxreg::installed_at(&s.root(), Flow::Render, fresh));

        // Резервна копія — лише для зміненого пристрою і зі станом до зміни.
        let backups: Vec<PathBuf> = std::fs::read_dir(s.data().join("fx-backup"))
            .expect("тека резервних копій")
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .collect();
        assert_eq!(backups.len(), 1, "{backups:?}");
        let name = backups[0].file_name().expect("ім'я").to_string_lossy().into_owned();
        assert!(name.starts_with(&format!("{fresh}-")) && name.ends_with(".json"), "{name}");
        let backup: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&backups[0]).expect("копія")).expect("JSON");
        assert_eq!(backup["guid"], fresh);
        let values = backup["keys"][0]["values"].as_array().expect("значення FxProperties");
        assert!(values.iter().any(|v| v["name"] == SFX && v["text"] == NV_SFX), "{values:?}");

        // Вимкнення повертає пристрій як був; друга копія не затирає першу.
        let outcome = run_at(&s.root(), &s.data(), None, &Task::Devices(vec![change(Flow::Render, fresh, false)]));
        assert_eq!(outcome, Outcome { done: vec![fresh.into()], ..Default::default() });
        assert!(!fxreg::installed_at(&s.root(), Flow::Render, fresh));
        assert_eq!(std::fs::read_dir(s.data().join("fx-backup")).expect("тека").count(), 2);

        // Неправильний ідентифікатор — помилка, без резервної копії й без запису.
        let bad = r"{00000000-0000-0000-0000-0000000000c1}\..\x";
        let outcome = run_at(&s.root(), &s.data(), None, &Task::Devices(vec![change(Flow::Render, bad, false)]));
        assert_eq!(outcome.errors, errors(&[(bad, ERR_WRITE)]));
        assert!(outcome.done.is_empty());
    }

    #[test]
    fn disabling_an_orphan_child_record_cleans_it_up() {
        let s = Scratch::new("orphan");
        let guid = "{00000000-0000-0000-0000-0000000000c7}";
        s.write(&format!(r"{CAPTURE}\{guid}\FxProperties"), "{e4870e26-3cc5-4cd2-ba46-ca0a9a70ed04},0", "Мікрофон");
        // Увімкнення зупинилося після запису в `Child APOs`: Equalizer APO в `FxProperties` немає.
        let child = format!(r"SOFTWARE\EqualizerAPO\Child APOs\{guid}");
        s.write(&child, "PreMixChild", "");
        s.write(&child, "Version", "2");
        assert!(!fxreg::installed_at(&s.root(), Flow::Capture, guid), "вікно покаже «вимкнено»");

        let outcome = run_at(&s.root(), &s.data(), None, &Task::Devices(vec![change(Flow::Capture, guid, false)]));
        assert_eq!(outcome, Outcome { done: vec![guid.into()], ..Default::default() });
        let after = fxreg::backup_at(&s.root(), Flow::Capture, guid).expect("копія").snapshot;
        assert_eq!(after.child, None, "запис прибрано");
        assert!(after.fx_exists && after.fx.len() == 1, "FxProperties не зачеплено: {after:?}");
    }

    #[test]
    fn backup_folder_link_stops_the_change() {
        let s = Scratch::new("backup-link");
        let guid = "{00000000-0000-0000-0000-0000000000c6}";
        s.write(&format!(r"{RENDER}\{guid}\FxProperties"), SFX, NV_SFX);
        let temp = TempDir::new("fx-backup-link");
        let elsewhere = temp.folder("elsewhere");
        let link = temp.junction("fx-backup", &elsewhere);
        // `fx-backup` у теці даних — з'єднання з чужою текою.
        let data = link.parent().expect("тека даних");
        let outcome = run_at(&s.root(), data, None, &Task::Devices(vec![change(Flow::Render, guid, true)]));
        assert_eq!(outcome.errors, errors(&[(guid, ERR_WRITE)]));
        assert_eq!(std::fs::read_dir(&elsewhere).expect("тека").count(), 0, "крізь посилання нічого не записано");
        assert!(!fxreg::installed_at(&s.root(), Flow::Render, guid), "без копії не змінено");
    }

    #[test]
    fn unusual_device_is_a_readable_error() {
        let s = Scratch::new("unusual");
        let guid = "{00000000-0000-0000-0000-0000000000c4}";
        let path = format!(r"{}\{RENDER}\{guid}\FxProperties", s.key);
        // SFX драйвера записано не рядком (Ruling F).
        reg::set_value(Hive::CurrentUser, &path, SFX, 3, &[1, 2, 3]).expect("запис у пісочницю");
        let outcome = run_at(&s.root(), &s.data(), None, &Task::Devices(vec![change(Flow::Render, guid, true)]));
        assert_eq!(outcome.errors, errors(&[(guid, ERR_UNUSUAL)]));
        assert!(!s.data().join("fx-backup").exists(), "без резервної копії — нічого не змінювали");
    }

    #[test]
    fn cancelled_or_silent_helper_is_not_success() {
        let asked = [change(Flow::Render, "{a}", true), change(Flow::Capture, "{b}", false)];
        let real = Outcome { done: vec!["{a}".into(), "{b}".into()], restarted: true, ..Default::default() };
        let text = serde_json::to_string(&real).expect("JSON");

        // UAC скасовано: результат, навіть якщо файл лишився від когось іншого, не читається.
        for result in [None, Some(text.as_str())] {
            assert_eq!(
                outcome_from(system::Launch::Cancelled, result, &asked),
                Outcome { cancelled: true, ..Default::default() }
            );
        }
        let failed = outcome_from(system::Launch::Failed(2), Some(&text), &asked);
        assert!(!failed.cancelled);
        assert_eq!(failed.errors.len(), 2);
        // Виконавець завершився, але результату немає або він зіпсований.
        for result in [None, Some(""), Some("{зіпсовано")] {
            let outcome = outcome_from(system::Launch::Exited(0), result, &asked);
            assert!(outcome.done.is_empty() && !outcome.cancelled, "{result:?}");
            assert_eq!(outcome.errors, errors(&[("{a}", ERR_WRITE), ("{b}", ERR_WRITE)]), "{result:?}");
        }
        // Код виходу не 0 — результат не читається, навіть справжній.
        let outcome = outcome_from(system::Launch::Exited(1), Some(&text), &asked);
        assert_eq!(outcome.errors, errors(&[("{a}", ERR_WRITE), ("{b}", ERR_WRITE)]));
        assert!(outcome.done.is_empty());
        assert_eq!(outcome_from(system::Launch::Exited(0), Some(&text), &asked), real);
    }

    /// Installer bytes in the data folder and their SHA-256.
    fn installer(s: &Scratch, bytes: &[u8]) -> (PathBuf, String) {
        let dir = s.data().join("apo-setup");
        std::fs::create_dir_all(&dir).expect("installer folder");
        let file = dir.join("EqualizerAPO-x64-1.4.2.exe");
        std::fs::write(&file, bytes).expect("installer");
        (file, hash::hex(&hash::sha256(bytes).expect("hash")))
    }

    #[test]
    fn apo_installer_runs_only_when_checked_and_absent() {
        let s = Scratch::new("apo-install");
        let (file, right) = installer(&s, b"MZ fake installer");
        let ran = std::cell::Cell::new(0);
        let run = |_: &Path| {
            ran.set(ran.get() + 1);
            Some(0)
        };
        // Already installed: someone else's installation is never touched.
        assert_eq!(install_apo(&file, &s.data(), true, &right, run), Err(ERR_APO_PRESENT));
        // Bytes that do not match the hash in the code are never run.
        assert_eq!(install_apo(&file, &s.data(), false, apoinstall::SHA256, run), Err(ERR_APO_CHECK));
        // Only a file inside the data folder.
        let outside = s.dir.join("outside.exe");
        std::fs::write(&outside, b"MZ fake installer").expect("outside file");
        assert_eq!(install_apo(&outside, &s.data(), false, &right, run), Err(ERR_APO_CHECK));
        let sneaky = s.data().join(r"..\outside.exe");
        assert_eq!(install_apo(&sneaky, &s.data(), false, &right, run), Err(ERR_APO_CHECK));
        assert_eq!(ran.get(), 0, "nothing was run");
        // Checked and absent: runs once; a non-zero exit code or a timeout is a failure.
        assert_eq!(install_apo(&file, &s.data(), false, &right, run), Ok(()));
        assert_eq!(ran.get(), 1);
        assert_eq!(install_apo(&file, &s.data(), false, &right, |_| Some(2)), Err(ERR_APO_RUN));
        assert_eq!(install_apo(&file, &s.data(), false, &right, |_| None), Err(ERR_APO_RUN));
    }

    #[test]
    fn apo_installer_cannot_be_swapped_but_still_runs() {
        let s = Scratch::new("apo-lock");
        // A real program stands in for the installer: it must start while the file is held.
        let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let bytes = std::fs::read(format!(r"{system}\System32\hostname.exe")).expect("hostname.exe");
        let (file, right) = installer(&s, &bytes);
        let started = std::cell::Cell::new(None);
        let result = install_apo(&file, &s.data(), false, &right, |path| {
            assert!(std::fs::OpenOptions::new().write(true).open(path).is_err(), "writable while checked");
            assert!(std::fs::remove_file(path).is_err(), "deletable while checked");
            let code = run_installer(path);
            started.set(Some(code.is_some()));
            code
        });
        assert_eq!(started.get(), Some(true), "the held file still runs: {result:?}");
        // After the run the file is free again.
        assert!(std::fs::OpenOptions::new().write(true).open(&file).is_ok());
    }

    #[test]
    fn only_device_windows_from_the_new_folder_are_closed() {
        let dir = Path::new(r"C:\Program Files\EqualizerAPO");
        let running = [
            (1, r"C:\Program Files\EqualizerAPO\DeviceSelector.exe".to_string()),
            (2, r"c:\program files\equalizerapo\configurator.exe".to_string()),
            (3, r"D:\Programs\Equalizer APO\DeviceSelector.exe".to_string()),
            (4, r"C:\Program Files\EqualizerAPO\Editor.exe".to_string()),
            (5, r"C:\Program Files\EqualizerAPO2\DeviceSelector.exe".to_string()),
            (6, r"C:\Program Files\EqualizerAPO\sub\DeviceSelector.exe".to_string()),
        ];
        assert_eq!(selectors_in(&running, dir), [1, 2, 6]);
        assert_eq!(selectors_in(&running, Path::new(r"C:\Program Files\EqualizerAPO\")), [1, 2, 6]);
    }

    #[test]
    fn apo_install_always_asks_for_rights_without_them() {
        let task = Task::InstallApo { from: PathBuf::from("x.exe"), device: None };
        assert!(needs_uac(&task, &Root::Sandbox("k".into()), true, false));
        assert!(!needs_uac(&task, &Root::Real, false, true));
    }

    #[test]
    fn verbatim_paths_become_plain() {
        assert_eq!(plain_path(Path::new(r"\\?\C:\Users\a.exe")), PathBuf::from(r"C:\Users\a.exe"));
        assert_eq!(plain_path(Path::new(r"\\?\UNC\srv\a.exe")), PathBuf::from(r"\\?\UNC\srv\a.exe"));
        assert_eq!(plain_path(Path::new(r"C:\a.exe")), PathBuf::from(r"C:\a.exe"));
    }
}
