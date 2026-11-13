//! Керування конфігом Equalizer APO.
//!
//! Equalizer APO сам перечитує `config.txt` після кожної зміни — звук міняється одразу.
//! Opti кладе пресет у `opti-preset.txt` і підключає його з `config.txt`. Те, що було в
//! `config.txt` до Opti (наприклад, налаштування Peace), зберігається в
//! `config.before-opti.txt` і повертається командою «від'єднати».
//!
//! Імена файлів і маркер ті самі, що й у Python-версії Opti: активний пресет після
//! оновлення програми лишається активним.

use super::apo::{self, MARKER};
use super::library::{canonical_id, Preset};
use std::path::{Path, PathBuf};
use std::{fs, io};

pub const PRESET_FILE: &str = "opti-preset.txt";
pub const BACKUP_FILE: &str = "config.before-opti.txt";
pub const CONFIG_FILE: &str = "config.txt";

const INCLUDE_LINE: &str = "Include: opti-preset.txt";
const CONFIG_TEXT: &str = "# Managed by Opti. Your previous settings are kept in config.before-opti.txt;\n\
                           # \"Restore my config\" in Opti brings them back.\n\
                           Include: opti-preset.txt\n";
const DETACHED_TEXT: &str = "# Opti preset is off\n";

/// Тека `config` Equalizer APO, з якою працює Opti.
#[derive(Debug, Clone)]
pub struct Engine {
    dir: PathBuf,
}

impl Engine {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Engine { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// Чи керує Opti конфігом просто зараз.
    pub fn is_managed(&self) -> bool {
        read(&self.path(CONFIG_FILE)).is_some_and(|text| text.lines().any(|l| l.trim() == INCLUDE_LINE))
    }

    /// Ідентифікатор активного пресета або `None`, якщо Opti конфігом не керує.
    pub fn current(&self) -> Option<String> {
        if !self.is_managed() {
            return None;
        }
        let text = read(&self.path(PRESET_FILE))?;
        let id = text.lines().next()?.strip_prefix(MARKER)?.trim();
        (!id.is_empty()).then(|| canonical_id(id).to_string())
    }

    /// Чи може програма писати в теку без прав адміністратора.
    pub fn writable(&self) -> bool {
        let probe = self.path(".opti-write-test");
        let ok = fs::write(&probe, b"").is_ok();
        let _ = fs::remove_file(&probe);
        ok
    }

    /// Вмикає пресет. Коли Opti підключається вперше, зберігає конфіг користувача.
    pub fn apply(&self, preset: &Preset) -> io::Result<()> {
        if !self.is_managed() && !self.path(BACKUP_FILE).exists() {
            let before = read(&self.path(CONFIG_FILE)).unwrap_or_default();
            write_atomic(&self.path(BACKUP_FILE), &before)?;
        }
        write_atomic(&self.path(PRESET_FILE), &apo::render(preset))?;
        // config.txt переписуємо щоразу: Equalizer APO стежить саме за ним і може
        // не помітити зміну підключеного файла.
        write_atomic(&self.path(CONFIG_FILE), CONFIG_TEXT)
    }

    /// Повертає конфіг, який був до Opti. Резервну копію після цього прибирає,
    /// щоб наступне підключення зберегло вже свіжий конфіг користувача.
    pub fn detach(&self) -> io::Result<()> {
        if !self.is_managed() {
            return Ok(());
        }
        let before = read(&self.path(BACKUP_FILE)).unwrap_or_default();
        write_atomic(&self.path(CONFIG_FILE), &before)?;
        write_atomic(&self.path(PRESET_FILE), DETACHED_TEXT)?;
        match fs::remove_file(self.path(BACKUP_FILE)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

/// Читає текст; BOM на початку (його лишає Блокнот) відкидає.
fn read(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    Some(text.strip_prefix('\u{feff}').map(str::to_string).unwrap_or(text))
}

/// Пише файл цілком або ніяк: Equalizer APO не повинен побачити половину конфігу.
fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    let tmp = path.with_extension("opti-tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::Library;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    /// Тимчасова тека «config», яка прибирає за собою.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("opti-engine-{}-{n}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("тимчасова тека");
            TempDir(dir)
        }
        fn engine(&self) -> Engine {
            Engine::new(&self.0)
        }
        fn read(&self, name: &str) -> String {
            fs::read_to_string(self.0.join(name)).expect(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn fresh_folder_is_not_managed() {
        let dir = TempDir::new();
        assert!(!dir.engine().is_managed());
        assert_eq!(dir.engine().current(), None);
    }

    #[test]
    fn apply_activates_the_preset() {
        let (dir, lib) = (TempDir::new(), Library::builtin());
        dir.engine().apply(lib.get("bass").expect("є")).expect("запис");
        assert_eq!(dir.engine().current().as_deref(), Some("bass"));
        assert!(dir.read(CONFIG_FILE).contains("Include: opti-preset.txt"));
        assert!(dir.read(PRESET_FILE).contains("Filter: ON LSC"));
    }

    #[test]
    fn first_apply_keeps_the_users_config() {
        let (dir, lib) = (TempDir::new(), Library::builtin());
        fs::write(dir.0.join(CONFIG_FILE), "Include: peace.txt\n").expect("запис");
        dir.engine().apply(lib.get("bass").expect("є")).expect("запис");
        assert_eq!(dir.read(BACKUP_FILE), "Include: peace.txt\n");
    }

    #[test]
    fn switching_presets_does_not_overwrite_the_backup() {
        let (dir, lib) = (TempDir::new(), Library::builtin());
        fs::write(dir.0.join(CONFIG_FILE), "Include: peace.txt\n").expect("запис");
        dir.engine().apply(lib.get("bass").expect("є")).expect("запис");
        dir.engine().apply(lib.get("steps").expect("є")).expect("запис");
        assert_eq!(dir.read(BACKUP_FILE), "Include: peace.txt\n");
        assert_eq!(dir.engine().current().as_deref(), Some("steps"));
    }

    #[test]
    fn detach_restores_the_users_config() {
        let (dir, lib) = (TempDir::new(), Library::builtin());
        fs::write(dir.0.join(CONFIG_FILE), "Include: peace.txt\n").expect("запис");
        dir.engine().apply(lib.get("bass").expect("є")).expect("запис");
        dir.engine().detach().expect("запис");
        assert_eq!(dir.read(CONFIG_FILE), "Include: peace.txt\n");
        assert_eq!(dir.engine().current(), None);
    }

    #[test]
    fn reattach_takes_a_fresh_backup() {
        // У Python-версії резервна копія лишалася назавжди, і друге «вимкнути»
        // повертало давно застарілий конфіг.
        let (dir, lib) = (TempDir::new(), Library::builtin());
        fs::write(dir.0.join(CONFIG_FILE), "old\n").expect("запис");
        dir.engine().apply(lib.get("bass").expect("є")).expect("запис");
        dir.engine().detach().expect("запис");
        fs::write(dir.0.join(CONFIG_FILE), "new\n").expect("запис");
        dir.engine().apply(lib.get("bass").expect("є")).expect("запис");
        dir.engine().detach().expect("запис");
        assert_eq!(dir.read(CONFIG_FILE), "new\n");
    }

    #[test]
    fn detach_without_attach_changes_nothing() {
        let dir = TempDir::new();
        fs::write(dir.0.join(CONFIG_FILE), "mine\n").expect("запис");
        dir.engine().detach().expect("нічого не робить");
        assert_eq!(dir.read(CONFIG_FILE), "mine\n");
        assert!(!dir.0.join(PRESET_FILE).exists());
    }

    #[test]
    fn preset_left_by_the_python_version_is_recognised() {
        let dir = TempDir::new();
        fs::write(
            dir.0.join(CONFIG_FILE),
            "# Цим файлом керує Opti. Попередні налаштування — у config.before-opti.txt\nInclude: opti-preset.txt\n",
        )
        .expect("запис");
        fs::write(dir.0.join(PRESET_FILE), "# Opti: music\n# Музика — профіль Opti.\nPreamp: -5 dB\n").expect("запис");
        assert_eq!(dir.engine().current().as_deref(), Some("vshape"));
    }

    #[test]
    fn config_with_byte_order_mark_is_understood() {
        let dir = TempDir::new();
        fs::write(dir.0.join(CONFIG_FILE), "\u{feff}Include: opti-preset.txt\n").expect("запис");
        fs::write(dir.0.join(PRESET_FILE), "\u{feff}# Opti: bass\n").expect("запис");
        assert_eq!(dir.engine().current().as_deref(), Some("bass"));
    }

    #[test]
    fn no_temporary_files_are_left_behind() {
        let (dir, lib) = (TempDir::new(), Library::builtin());
        dir.engine().apply(lib.get("bass").expect("є")).expect("запис");
        assert!(dir.engine().writable());
        let names: Vec<String> = fs::read_dir(&dir.0)
            .expect("тека")
            .map(|e| e.expect("запис").file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names.len(), 3, "{names:?}");
    }

    #[test]
    fn missing_folder_reports_an_error_and_is_not_writable() {
        let engine = Engine::new(std::env::temp_dir().join("opti-engine-does-not-exist"));
        assert!(!engine.writable());
        assert!(engine.apply(Library::builtin().get("bass").expect("є")).is_err());
    }
}
