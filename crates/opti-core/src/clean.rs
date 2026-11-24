//! Очищення тимчасових файлів, кешів і сміття. Категорії й правила — як у Python-версії.
//!
//! Безпека:
//! - видаляються лише файли під відомими теками кешів, ніколи — самі ці теки;
//! - посилання й точки з'єднання не обходяться (`fsutil::walk`);
//! - свіжі файли (молодші за `min_age` категорії) пропускаються — вони можуть бути в роботі;
//! - зайнятий файл — не помилка: його пропускаємо й рахуємо.

use crate::fsutil::{walk, FileEntry};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Базові теки системи. У тестах (і для перевірки вживу через `OPTI_CLEAN_ROOT`)
/// усі вони переносяться в одну тимчасову теку.
#[derive(Debug, Clone)]
pub struct Env {
    pub local: PathBuf,
    pub roaming: PathBuf,
    pub temp: PathBuf,
    pub windir: PathBuf,
    pub progdata: PathBuf,
    /// Корінь системного диска: `C:\`.
    pub system_root: PathBuf,
    /// Тека Steam (з реєстру), якщо встановлено.
    pub steam: Option<PathBuf>,
}

impl Env {
    /// Справжні теки з змінних середовища.
    pub fn from_system(steam: Option<PathBuf>) -> Env {
        let var =
            |name: &str, fallback: &str| std::env::var_os(name).map(PathBuf::from).unwrap_or_else(|| fallback.into());
        let home = var("USERPROFILE", r"C:\Users\Default");
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        Env {
            local: std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| home.join(r"AppData\Local")),
            roaming: std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| home.join(r"AppData\Roaming")),
            temp: std::env::var_os("TEMP").map(PathBuf::from).unwrap_or_else(|| home.join(r"AppData\Local\Temp")),
            windir: var("SystemRoot", r"C:\Windows"),
            progdata: var("ProgramData", r"C:\ProgramData"),
            system_root: PathBuf::from(format!("{drive}\\")),
            steam,
        }
    }

    /// Усі теки — всередині `root` (для перевірки очищення без ризику для справжніх даних).
    pub fn sandbox(root: &Path) -> Env {
        Env {
            local: root.join("Local"),
            roaming: root.join("Roaming"),
            temp: root.join(r"Local\Temp"),
            windir: root.join("Windows"),
            progdata: root.join("ProgramData"),
            system_root: root.join("Drive"),
            steam: Some(root.join("Steam")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Files,
    /// Кошик чистить система (`SHEmptyRecycleBinW`), не обхід файлів.
    RecycleBin,
}

#[derive(Debug, Clone, Copy)]
pub struct Category {
    pub key: &'static str,
    /// Позначена за замовчуванням.
    pub default_on: bool,
    /// Повністю очищується лише з правами адміністратора.
    pub admin: bool,
    /// Свіжіші файли пропускаються.
    pub min_age: Duration,
    pub kind: Kind,
    paths: fn(&Env) -> Vec<PathBuf>,
}

impl Category {
    pub fn name_key(&self) -> String {
        format!("clean.{}.name", self.key)
    }
    pub fn desc_key(&self) -> String {
        format!("clean.{}.desc", self.key)
    }
    pub fn paths(&self, env: &Env) -> Vec<PathBuf> {
        (self.paths)(env)
    }
}

const HOUR: Duration = Duration::from_secs(3600);

/// Підтеки `dir`, ім'я яких відповідає умові.
fn children(dir: &Path, matches: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .map(|entries| {
            entries.flatten().filter(|e| matches(&e.file_name().to_string_lossy())).map(|e| e.path()).collect()
        })
        .unwrap_or_default()
}

/// Кеші всіх профілів браузера на рушії Chromium.
fn chromium_caches(user_data: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for profile in children(user_data, |n| n == "Default" || n.starts_with("Profile ") || n == "Guest Profile") {
        for sub in ["Cache", "Code Cache", "GPUCache", r"Service Worker\CacheStorage"] {
            paths.push(profile.join(sub));
        }
    }
    for sub in ["GrShaderCache", "ShaderCache"] {
        paths.push(user_data.join(sub));
    }
    paths
}

fn browsers(e: &Env) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for user_data in [
        r"Google\Chrome\User Data",
        r"Microsoft\Edge\User Data",
        r"BraveSoftware\Brave-Browser\User Data",
        r"Yandex\YandexBrowser\User Data",
        r"Vivaldi\User Data",
        r"Chromium\User Data",
    ] {
        paths.extend(chromium_caches(&e.local.join(user_data)));
    }
    for opera in ["Opera Stable", "Opera GX Stable"] {
        for root in [&e.local, &e.roaming] {
            let base = root.join("Opera Software").join(opera);
            for sub in ["Cache", "Code Cache", "GPUCache", r"Default\Cache", r"Default\Code Cache"] {
                paths.push(base.join(sub));
            }
        }
    }
    for profile in children(&e.local.join(r"Mozilla\Firefox\Profiles"), |_| true) {
        paths.push(profile.join("cache2"));
        paths.push(profile.join("startupCache"));
    }
    paths
}

fn apps(e: &Env) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for app in ["discord", "Slack", "Code", "Microsoft Teams", "Spotify"] {
        for sub in ["Cache", "Code Cache", "GPUCache"] {
            paths.push(e.roaming.join(app).join(sub));
        }
    }
    paths.extend([
        e.local.join(r"Spotify\Data"),
        e.local.join(r"Steam\htmlcache"),
        e.local.join(r"pip\cache"),
        e.local.join(r"npm-cache\_cacache"),
        e.roaming.join(r"npm-cache\_cacache"),
    ]);
    paths
}

fn crash(e: &Env) -> Vec<PathBuf> {
    vec![
        e.local.join("CrashDumps"),
        e.local.join(r"Microsoft\Windows\WER"),
        e.progdata.join(r"Microsoft\Windows\WER\ReportArchive"),
        e.progdata.join(r"Microsoft\Windows\WER\ReportQueue"),
        e.windir.join("Minidump"),
        e.windir.join("LiveKernelReports"),
        e.windir.join("MEMORY.DMP"),
    ]
}

fn launchers(e: &Env) -> Vec<PathBuf> {
    let mut paths = children(&e.local.join(r"EpicGamesLauncher\Saved"), |n| n.to_lowercase().starts_with("webcache"));
    paths.extend([
        e.local.join(r"Battle.net\Cache"),
        e.local.join(r"Blizzard Entertainment\Battle.net\Cache"),
        e.progdata.join(r"Battle.net\Agent\data\cache"),
        e.local.join(r"Riot Games\Riot Client\Cache"),
        e.local.join(r"EA Desktop\cache"),
        e.local.join(r"GOG.com\Galaxy\webcache"),
    ]);
    if let Some(steam) = &e.steam {
        paths.push(steam.join(r"appcache\httpcache"));
        paths.push(steam.join("logs"));
    }
    paths
}

fn thumbs(e: &Env) -> Vec<PathBuf> {
    children(&e.local.join(r"Microsoft\Windows\Explorer"), |n| {
        let n = n.to_lowercase();
        (n.starts_with("thumbcache_") || n.starts_with("iconcache_")) && n.ends_with(".db")
    })
}

pub const CATEGORIES: &[Category] = &[
    Category {
        key: "temp",
        default_on: true,
        admin: false,
        min_age: HOUR,
        kind: Kind::Files,
        paths: |e| vec![e.temp.clone()],
    },
    Category {
        key: "wintemp",
        default_on: true,
        admin: true,
        min_age: HOUR,
        kind: Kind::Files,
        paths: |e| vec![e.windir.join("Temp")],
    },
    Category {
        key: "browsers",
        default_on: true,
        admin: false,
        min_age: Duration::ZERO,
        kind: Kind::Files,
        paths: browsers,
    },
    Category { key: "apps", default_on: true, admin: false, min_age: Duration::ZERO, kind: Kind::Files, paths: apps },
    Category {
        key: "inet",
        default_on: true,
        admin: false,
        min_age: Duration::ZERO,
        kind: Kind::Files,
        paths: |e| vec![e.local.join(r"Microsoft\Windows\INetCache")],
    },
    Category {
        key: "thumbs",
        default_on: true,
        admin: false,
        min_age: Duration::ZERO,
        kind: Kind::Files,
        paths: thumbs,
    },
    Category { key: "crash", default_on: true, admin: false, min_age: Duration::ZERO, kind: Kind::Files, paths: crash },
    Category {
        key: "update",
        default_on: true,
        admin: true,
        min_age: Duration::from_secs(24 * 3600),
        kind: Kind::Files,
        paths: |e| vec![e.windir.join(r"SoftwareDistribution\Download")],
    },
    Category {
        key: "delivery",
        default_on: true,
        admin: true,
        min_age: Duration::ZERO,
        kind: Kind::Files,
        paths: |e| {
            vec![e
                .windir
                .join(r"ServiceProfiles\NetworkService\AppData\Local\Microsoft\Windows\DeliveryOptimization\Cache")]
        },
    },
    Category {
        key: "logs",
        default_on: true,
        admin: true,
        min_age: Duration::from_secs(7 * 24 * 3600),
        kind: Kind::Files,
        paths: |e| vec![e.windir.join("Logs"), e.windir.join("Panther"), e.windir.join("debug")],
    },
    Category {
        key: "launchers",
        default_on: true,
        admin: false,
        min_age: Duration::ZERO,
        kind: Kind::Files,
        paths: launchers,
    },
    Category {
        key: "nvidia",
        default_on: true,
        admin: true,
        min_age: Duration::ZERO,
        kind: Kind::Files,
        paths: |e| vec![e.system_root.join("NVIDIA"), e.system_root.join("AMD")],
    },
    Category {
        key: "shaders",
        default_on: false,
        admin: false,
        min_age: Duration::ZERO,
        kind: Kind::Files,
        paths: |e| {
            [r"D3DSCache", r"NVIDIA\DXCache", r"NVIDIA\GLCache", r"AMD\DxCache", r"AMD\DxcCache", r"AMD\VkCache"]
                .iter()
                .map(|p| e.local.join(p))
                .collect()
        },
    },
    Category {
        key: "recycle",
        default_on: false,
        admin: false,
        min_age: Duration::ZERO,
        kind: Kind::RecycleBin,
        paths: |_| Vec::new(),
    },
];

pub fn category(key: &str) -> Option<&'static Category> {
    CATEGORIES.iter().find(|c| c.key == key)
}

/// Наявні шляхи категорії без повторів. Шлях без літери диска (відносний) відкидається:
/// видаляти відносно поточної теки не можна.
pub fn unique_paths(cat: &Category, env: &Env) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    cat.paths(env)
        .into_iter()
        .filter(|p| p.is_absolute() && p.exists())
        .filter(|p| seen.insert(p.to_string_lossy().to_lowercase()))
        .collect()
}

fn old_enough(file: &FileEntry, min_age: Duration, now: SystemTime) -> bool {
    min_age.is_zero() || now.duration_since(file.modified).is_ok_and(|age| age >= min_age)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Found {
    pub bytes: u64,
    pub files: u64,
}

/// Скільки можна звільнити (без кошика — його рахує система).
pub fn scan(cat: &Category, env: &Env, now: SystemTime) -> Found {
    let mut found = Found::default();
    for root in unique_paths(cat, env) {
        for file in walk(&root).0.iter().filter(|f| old_enough(f, cat.min_age, now)) {
            found.bytes += file.size;
            found.files += 1;
        }
    }
    found
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cleaned {
    pub freed: u64,
    pub deleted: u64,
    /// Зайняті програмами або без доступу.
    pub skipped: u64,
}

impl std::ops::AddAssign for Cleaned {
    fn add_assign(&mut self, o: Cleaned) {
        self.freed += o.freed;
        self.deleted += o.deleted;
        self.skipped += o.skipped;
    }
}

/// Видаляє файл; «лише для читання» знімає й пробує ще раз. Уже видалений — успіх.
fn remove_file(path: &Path) -> bool {
    match fs::remove_file(path) {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(_) => {
            let Ok(meta) = fs::metadata(path) else { return false };
            let mut perms = meta.permissions();
            if !perms.readonly() {
                return false;
            }
            #[allow(clippy::permissions_set_readonly_false)] // саме це й потрібно: зняти «лише для читання»
            perms.set_readonly(false);
            fs::set_permissions(path, perms).is_ok() && fs::remove_file(path).is_ok()
        }
    }
}

/// Очищає категорію. Самі кореневі теки лишаються; порожні підтеки прибираються.
pub fn clean(cat: &Category, env: &Env, now: SystemTime) -> Cleaned {
    // лише порожні; непорожня — не помилка
    clean_with(cat, env, now, |_, file| remove_file(file), |_, dir| fs::remove_dir(dir).is_ok())
}

/// Like [`clean`], with the deletion supplied by the caller: `delete(root, path)` gets the category
/// root the path was found under (the elevated helper deletes by handle within that root) and
/// returns whether the file or the empty folder is gone.
pub fn clean_with(
    cat: &Category,
    env: &Env,
    now: SystemTime,
    delete_file: impl Fn(&Path, &Path) -> bool,
    delete_dir: impl Fn(&Path, &Path) -> bool,
) -> Cleaned {
    let mut result = Cleaned::default();
    for root in unique_paths(cat, env) {
        let (files, dirs) = walk(&root);
        for file in files.iter().filter(|f| old_enough(f, cat.min_age, now)) {
            if delete_file(&root, &file.path) {
                result.freed += file.size;
                result.deleted += 1;
            } else {
                result.skipped += 1;
            }
        }
        for dir in dirs {
            // A folder that is not empty stays, and that is not an error.
            let _ = delete_dir(&root, &dir);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static N: AtomicU32 = AtomicU32::new(0);

    struct Sandbox(PathBuf);
    impl Sandbox {
        fn new() -> Sandbox {
            let dir = std::env::temp_dir().join(format!(
                "opti-clean-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("тека");
            Sandbox(dir)
        }
        fn env(&self) -> Env {
            Env::sandbox(&self.0)
        }
        fn file(&self, rel: &str, size: usize) -> PathBuf {
            let path = self.0.join(rel);
            fs::create_dir_all(path.parent().expect("тека")).expect("тека");
            fs::write(&path, vec![0u8; size]).expect("файл");
            path
        }
    }
    impl Drop for Sandbox {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn later(hours: u64) -> SystemTime {
        SystemTime::now() + Duration::from_secs(hours * 3600)
    }

    #[test]
    fn every_category_has_a_unique_key() {
        let keys: HashSet<_> = CATEGORIES.iter().map(|c| c.key).collect();
        assert_eq!(keys.len(), CATEGORIES.len());
        assert_eq!(CATEGORIES.len(), 14);
        assert!(category("recycle").is_some_and(|c| c.kind == Kind::RecycleBin && !c.default_on));
    }

    #[test]
    fn scan_counts_only_files_old_enough() {
        let sb = Sandbox::new();
        sb.file(r"Local\Temp\a.tmp", 100);
        sb.file(r"Local\Temp\sub\b.tmp", 50);
        let temp = category("temp").expect("є");
        assert_eq!(scan(temp, &sb.env(), SystemTime::now()), Found::default(), "свіжі файли пропускаються");
        assert_eq!(scan(temp, &sb.env(), later(2)), Found { bytes: 150, files: 2 });
    }

    #[test]
    fn clean_deletes_files_but_keeps_the_root_folder() {
        let sb = Sandbox::new();
        sb.file(r"Local\Temp\a.tmp", 100);
        sb.file(r"Local\Temp\sub\deep\b.tmp", 50);
        let result = clean(category("temp").expect("є"), &sb.env(), later(2));
        assert_eq!(result, Cleaned { freed: 150, deleted: 2, skipped: 0 });
        assert!(sb.0.join(r"Local\Temp").is_dir(), "кореневу теку не чіпаємо");
        assert!(!sb.0.join(r"Local\Temp\sub").exists(), "порожні підтеки прибрано");
    }

    #[test]
    fn read_only_files_are_removed_too() {
        let sb = Sandbox::new();
        let path = sb.file(r"Local\CrashDumps\app.dmp", 10);
        let mut perms = fs::metadata(&path).expect("є").permissions();
        perms.set_readonly(true);
        fs::set_permissions(&path, perms).expect("права");
        let result = clean(category("crash").expect("є"), &sb.env(), SystemTime::now());
        assert_eq!(result.deleted, 1);
        assert!(!path.exists());
    }

    #[test]
    fn browser_caches_are_found_for_every_profile_but_not_user_data() {
        let sb = Sandbox::new();
        sb.file(r"Local\Google\Chrome\User Data\Default\Cache\Cache_Data\f_1", 10);
        sb.file(r"Local\Google\Chrome\User Data\Profile 2\Code Cache\js\x", 20);
        let bookmarks = sb.file(r"Local\Google\Chrome\User Data\Default\Bookmarks", 5);
        let history = sb.file(r"Local\Google\Chrome\User Data\Default\History", 5);
        sb.file(r"Local\Mozilla\Firefox\Profiles\abc.default\cache2\entries\1", 30);
        let cat = category("browsers").expect("є");
        assert_eq!(scan(cat, &sb.env(), SystemTime::now()), Found { bytes: 60, files: 3 });
        clean(cat, &sb.env(), SystemTime::now());
        assert!(bookmarks.exists() && history.exists(), "закладки й історія лишаються");
    }

    #[test]
    fn thumbnail_cache_matches_only_cache_databases() {
        let sb = Sandbox::new();
        sb.file(r"Local\Microsoft\Windows\Explorer\thumbcache_256.db", 10);
        sb.file(r"Local\Microsoft\Windows\Explorer\iconcache_32.db", 10);
        let other = sb.file(r"Local\Microsoft\Windows\Explorer\ExplorerStartupLog.etl", 10);
        let cat = category("thumbs").expect("є");
        assert_eq!(scan(cat, &sb.env(), SystemTime::now()).files, 2);
        clean(cat, &sb.env(), SystemTime::now());
        assert!(other.exists());
    }

    #[test]
    fn single_file_paths_are_handled() {
        let sb = Sandbox::new();
        sb.file(r"Windows\MEMORY.DMP", 1000);
        let cat = category("crash").expect("є");
        assert_eq!(scan(cat, &sb.env(), SystemTime::now()), Found { bytes: 1000, files: 1 });
        assert_eq!(clean(cat, &sb.env(), SystemTime::now()).freed, 1000);
    }

    #[test]
    fn logs_keep_the_last_week() {
        let sb = Sandbox::new();
        sb.file(r"Windows\Logs\CBS\CBS.log", 10);
        let cat = category("logs").expect("є");
        assert_eq!(scan(cat, &sb.env(), later(24 * 6)).files, 0);
        assert_eq!(scan(cat, &sb.env(), later(24 * 8)).files, 1);
    }

    #[test]
    fn missing_folders_are_simply_empty() {
        let sb = Sandbox::new();
        for cat in CATEGORIES {
            assert_eq!(scan(cat, &sb.env(), SystemTime::now()), Found::default(), "{}", cat.key);
        }
    }

    #[test]
    fn same_folder_listed_twice_is_counted_once() {
        let sb = Sandbox::new();
        sb.file(r"Local\Spotify\Data\x", 10);
        let cat = Category {
            paths: |e| vec![e.local.join(r"Spotify\Data"), e.local.join(r"SPOTIFY\data")],
            ..*category("apps").expect("є")
        };
        assert_eq!(scan(&cat, &sb.env(), SystemTime::now()).files, 1);
    }
}
