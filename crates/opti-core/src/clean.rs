//! Очищення тимчасових файлів, кешів і сміття. Категорії й правила — як у Python-версії.
//!
//! Безпека:
//! - видаляються лише файли під відомими теками кешів, ніколи — самі ці теки;
//! - посилання й точки з'єднання не обходяться (`fsutil::walk`);
//! - свіжі файли (молодші за `min_age` категорії) пропускаються — вони можуть бути в роботі;
//! - зайнятий файл — не помилка: його пропускаємо й рахуємо.

use crate::fsutil::{for_each_file, has_link, is_reparse_point, touched, walk, FileEntry};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Базові теки системи. У тестах (і для перевірки вживу через `OPTI_CLEAN_ROOT`)
/// усі вони переносяться в одну тимчасову теку.
#[derive(Debug, Clone)]
pub struct Env {
    pub profile: PathBuf,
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
            profile: home,
            windir: var("SystemRoot", r"C:\Windows"),
            progdata: var("ProgramData", r"C:\ProgramData"),
            system_root: PathBuf::from(format!("{drive}\\")),
            steam,
        }
    }

    /// Усі теки — всередині `root` (для перевірки очищення без ризику для справжніх даних).
    pub fn sandbox(root: &Path) -> Env {
        Env {
            profile: root.into(),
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
const DAY: Duration = Duration::from_secs(24 * 3600);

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
        // Завантажені раз інсталятори розширень VS Code і скомпільований код самої програми.
        e.roaming.join(r"Code\CachedExtensionVSIXs"),
        e.roaming.join(r"Code\CachedData"),
        e.local.join(r"Spotify\Data"),
        e.local.join(r"Steam\htmlcache"),
        e.local.join(r"pip\cache"),
        e.local.join(r"npm-cache\_cacache"),
        e.roaming.join(r"npm-cache\_cacache"),
    ]);
    paths
}

fn crash(e: &Env) -> Vec<PathBuf> {
    vec![e.local.join("CrashDumps"), e.local.join(r"Microsoft\Windows\WER")]
}

fn system_dumps(e: &Env) -> Vec<PathBuf> {
    vec![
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

/// Усе, крім теки Outlook: змінене там вкладення може існувати лише в ній. Кеш, що сам є посиланням,
/// не чіпаємо (як у [`real_root`]): його підтеки — чужі теки, а не кеш.
fn inet(e: &Env) -> Vec<PathBuf> {
    let cache = e.local.join(r"Microsoft\Windows\INetCache");
    if is_reparse_point(&cache) {
        return Vec::new();
    }
    children(&cache, |n| !n.eq_ignore_ascii_case("Content.Outlook"))
}

fn shaders(e: &Env) -> Vec<PathBuf> {
    let low = e.profile.join(r"AppData\LocalLow");
    let local = [r"D3DSCache", r"NVIDIA\DXCache", r"NVIDIA\GLCache", r"AMD\DxCache", r"AMD\DxcCache", r"AMD\VkCache"];
    // Новіші драйвери NVIDIA й Intel тримають кеш у LocalLow.
    let moved = [r"NVIDIA\DXCache", r"NVIDIA\PerDriverVersion\DXCache", r"Intel\ShaderCache"];
    local.iter().map(|p| e.local.join(p)).chain(moved.iter().map(|p| low.join(p))).collect()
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
    Category { key: "inet", default_on: true, admin: false, min_age: Duration::ZERO, kind: Kind::Files, paths: inet },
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
        key: "sysdumps",
        default_on: true,
        admin: true,
        min_age: Duration::ZERO,
        kind: Kind::Files,
        paths: system_dumps,
    },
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
        min_age: DAY,
        kind: Kind::Files,
        paths: |e| vec![e.system_root.join("NVIDIA"), e.system_root.join("AMD")],
    },
    Category {
        key: "shaders",
        default_on: false,
        admin: false,
        min_age: Duration::ZERO,
        kind: Kind::Files,
        paths: shaders,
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

fn safe_temp(env: &Env) -> bool {
    env.temp.canonicalize().is_ok_and(|temp| temp.is_dir() && safe_place(env, &temp))
}

/// Справжній шлях `real` — не корінь диска, не тека Windows чи програм і не містить їх або профілю.
fn safe_place(env: &Env, real: &Path) -> bool {
    if real.parent().is_none() {
        return false;
    }
    // Порівнюємо справжні шляхи, зокрема для .. і коротких імен Windows.
    for dir in [&env.profile, &env.local, &env.roaming, &env.system_root] {
        if dir.canonicalize().is_ok_and(|p| p.starts_with(real)) {
            return false;
        }
    }
    for dir in [
        &env.windir,
        &env.progdata,
        &env.system_root.join("Program Files"),
        &env.system_root.join("Program Files (x86)"),
    ] {
        if dir.canonicalize().is_ok_and(|p| real.starts_with(&p) || p.starts_with(real)) {
            return false;
        }
    }
    true
}

/// Чи всі теки категорії лежать на диску з Windows: лише тоді її очищення додасть місця там.
pub fn on_system_drive(cat: &Category, env: &Env) -> bool {
    let drive = |p: &Path| p.components().next().map(|c| c.as_os_str().to_ascii_lowercase());
    unique_paths(cat, env).iter().all(|p| drive(p) == drive(&env.windir))
}

fn single_file(cat: &Category, root: &Path) -> bool {
    cat.key == "thumbs" || (cat.key == "sysdumps" && root.ends_with("MEMORY.DMP"))
}

/// Де `path` лежить насправді; `None` — чистити там не можна. Теку над кешем могли перенести на інший
/// диск з'єднанням (профіль браузера, `C:\Users`) — це звичайна річ. Але кеш, що сам є посиланням,
/// і посилання в системні теки не чіпаємо, а категорії із замком чистить помічник із правами, тож
/// там посилань не має бути зовсім: їх може підкласти будь-яка програма.
fn real_root(cat: &Category, env: &Env, path: PathBuf) -> Option<PathBuf> {
    if !has_link(&path) {
        return Some(path);
    }
    if cat.admin || is_reparse_point(&path) {
        return None;
    }
    let real = path.canonicalize().ok().filter(|real| safe_place(env, real))?;
    // `\\?\D:\…` → `D:\…`; мережеву теку (`\\?\UNC\…`) не чистимо.
    let text = real.to_str()?.strip_prefix(r"\\?\")?;
    (!text.starts_with(r"UNC\")).then(|| PathBuf::from(text))
}

/// Наявні шляхи категорії без повторів. Шлях без літери диска (відносний) відкидається:
/// видаляти відносно поточної теки не можна.
pub fn unique_paths(cat: &Category, env: &Env) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    cat.paths(env)
        .into_iter()
        .filter(|p| p.is_absolute())
        .filter_map(|p| real_root(cat, env, p))
        .filter(|_| cat.key != "temp" || safe_temp(env))
        .filter(|p| if single_file(cat, p) { p.is_file() } else { p.is_dir() })
        .filter(|p| seen.insert(p.to_string_lossy().to_lowercase()))
        .collect()
}

fn old_enough(file: &FileEntry, min_age: Duration, now: SystemTime) -> bool {
    min_age.is_zero() || now.duration_since(file.touched).is_ok_and(|age| age >= min_age)
}

fn is_old_folder(dir: &Path, min_age: Duration, now: SystemTime) -> bool {
    let touched = fs::symlink_metadata(dir).ok().and_then(|m| touched(&m));
    touched.is_some_and(|time| now.duration_since(time).is_ok_and(|age| age >= min_age))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Found {
    pub bytes: u64,
    pub files: u64,
    /// Теки й файли, які не вдалося прочитати: без них розмір менший за справжній.
    pub unreadable: u64,
}

/// Скільки можна звільнити (без кошика — його рахує система).
pub fn scan(cat: &Category, env: &Env, now: SystemTime) -> Found {
    let mut found = Found::default();
    for root in unique_paths(cat, env) {
        let unreadable = for_each_file(&root, |file| {
            if old_enough(&file, cat.min_age, now) {
                found.bytes += file.size;
                found.files += 1;
            }
        });
        found.unreadable += unreadable;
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

#[cfg(test)]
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
#[cfg(test)]
fn clean(cat: &Category, env: &Env, now: SystemTime) -> Cleaned {
    // лише порожні; непорожня — не помилка
    clean_with(
        cat,
        env,
        now,
        |_, file| {
            let size = file.metadata().ok()?.len();
            remove_file(file).then_some(size)
        },
        |_, dir| fs::remove_dir(dir).is_ok(),
    )
}

/// Видалення через дескриптор повертає розмір фактично видаленого файла.
pub fn clean_with(
    cat: &Category,
    env: &Env,
    now: SystemTime,
    delete_file: impl Fn(&Path, &Path) -> Option<u64>,
    delete_dir: impl Fn(&Path, &Path) -> bool,
) -> Cleaned {
    let mut result = Cleaned::default();
    for root in unique_paths(cat, env) {
        // Справжнє ім'я теки: TEMP буває коротким (`VITALI~1`), а видалення звіряє шляхи дослівно.
        let root = root.canonicalize().unwrap_or(root);
        let (files, mut dirs) = walk(&root);
        if single_file(cat, &root) != files.first().is_some_and(|f| f.path == root) {
            continue;
        }
        // Час тек дивимось до видалення файлів: воно його оновлює. Свіжу порожню теку міг щойно створити інсталятор.
        dirs.retain(|d| cat.min_age.is_zero() || is_old_folder(d, cat.min_age, now));
        for file in files.iter().filter(|f| old_enough(f, cat.min_age, now)) {
            if let Some(size) = delete_file(&root, &file.path) {
                result.freed += size;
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

    #[cfg(windows)]
    #[test]
    fn closed_folders_are_reported() {
        use crate::testutil::set_readable;
        let sb = Sandbox::new();
        let unreadable = |key: &str, file: &str| {
            let dir = sb.file(file, 1).parent().expect("тека").to_path_buf();
            set_readable(&dir, false);
            let found = scan(category(key).expect("категорія"), &sb.env(), later(24 * 30));
            set_readable(&dir, true);
            found.unreadable
        };
        assert_eq!(unreadable("temp", r"Local\Temp\closed\a.tmp"), 1);
        assert_eq!(unreadable("logs", r"Windows\Logs\closed\a.log"), 1);
        assert_eq!(unreadable("sysdumps", r"Windows\LiveKernelReports\a.dmp"), 1);
    }

    /// Теку, яку щойно створив інсталятор, не чіпаємо; спорожнілу стару — прибираємо.
    #[test]
    fn a_fresh_empty_folder_stays() {
        let sb = Sandbox::new();
        let temp = category("temp").expect("є");
        let old = sb.file(r"Local\Temp\old\a.tmp", 1);
        let fresh = sb.env().temp.join("fresh");
        fs::create_dir_all(&fresh).expect("тека");
        clean(temp, &sb.env(), SystemTime::now());
        assert!(fresh.is_dir() && old.is_file());
        clean(temp, &sb.env(), later(2));
        assert!(!fresh.exists() && !old.parent().expect("тека").exists());
    }

    #[test]
    fn every_category_has_a_unique_key() {
        let keys: HashSet<_> = CATEGORIES.iter().map(|c| c.key).collect();
        assert_eq!(keys.len(), CATEGORIES.len());
        assert_eq!(CATEGORIES.len(), 15);
        assert!(category("recycle").is_some_and(|c| c.kind == Kind::RecycleBin && !c.default_on));
    }

    #[test]
    fn temp_must_be_a_separate_directory() {
        let sb = Sandbox::new();
        let mut env = sb.env();
        let cat = category("temp").expect("є");
        sb.file(r"Local\Temp\a", 1);
        sb.file(r"Windows\System32\b", 1);
        sb.file(r"Drive\Program Files\c", 1);
        sb.file(r"ProgramData\d", 1);
        for path in [
            "",
            "Drive",
            "Local",
            r"Local\Temp\..",
            "Windows",
            r"Windows\System32",
            r"Drive\Program Files",
            "ProgramData",
        ] {
            env.temp = sb.0.join(path);
            assert!(unique_paths(cat, &env).is_empty(), "{path:?}");
        }
        env.temp = PathBuf::from(r"C:\");
        assert!(unique_paths(cat, &env).is_empty());
        env.temp = sb.0.join("Scratch");
        sb.file(r"Scratch\ok", 7);
        assert_eq!(scan(cat, &env, later(2)), Found { bytes: 7, files: 1, unreadable: 0 });
    }

    #[test]
    fn a_category_with_a_folder_on_another_drive_is_not_on_the_system_one() {
        let sb = Sandbox::new();
        let cat = category("temp").expect("є");
        sb.file(r"Local\Temp\a", 1);
        let mut env = sb.env();
        assert!(on_system_drive(cat, &env));
        env.windir = PathBuf::from(r"Q:\Windows");
        assert!(!on_system_drive(cat, &env));
    }

    #[test]
    fn single_file_category_never_walks_a_replacement_folder() {
        let sb = Sandbox::new();
        sb.file(r"Windows\MEMORY.DMP\keep", 1);
        assert_eq!(scan(category("sysdumps").expect("є"), &sb.env(), later(2)), Found::default());
    }

    #[test]
    fn scan_counts_only_files_old_enough() {
        let sb = Sandbox::new();
        sb.file(r"Local\Temp\a.tmp", 100);
        sb.file(r"Local\Temp\sub\b.tmp", 50);
        let temp = category("temp").expect("є");
        assert_eq!(scan(temp, &sb.env(), SystemTime::now()), Found::default(), "свіжі файли пропускаються");
        assert_eq!(scan(temp, &sb.env(), later(2)), Found { bytes: 150, files: 2, unreadable: 0 });
    }

    #[test]
    fn driver_installers_are_kept_for_a_day() {
        let sb = Sandbox::new();
        sb.file(r"Drive\NVIDIA\setup.exe", 10);
        sb.file(r"Drive\AMD\setup.exe", 20);
        let cat = category("nvidia").expect("є");
        assert!(cat.default_on);
        assert_eq!(scan(cat, &sb.env(), later(23)), Found::default());
        assert_eq!(clean(cat, &sb.env(), later(23)).deleted, 0);
        assert_eq!(clean(cat, &sb.env(), later(24)).deleted, 2);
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
        assert_eq!(scan(cat, &sb.env(), SystemTime::now()), Found { bytes: 60, files: 3, unreadable: 0 });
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
        let cat = category("sysdumps").expect("є");
        assert_eq!(scan(cat, &sb.env(), SystemTime::now()), Found { bytes: 1000, files: 1, unreadable: 0 });
        assert_eq!(clean(cat, &sb.env(), SystemTime::now()).freed, 1000);
    }

    /// Розпаковане з архіву має давню дату зміни, але щойно з'явилося: ним може користуватися інсталятор.
    #[test]
    fn a_fresh_file_with_an_old_date_stays() {
        let sb = Sandbox::new();
        let path = sb.file(r"Local\Temp\setup\data.cab", 10);
        let file = fs::OpenOptions::new().write(true).open(&path).expect("файл");
        file.set_modified(SystemTime::now() - DAY * 300).expect("дата");
        drop(file);
        let temp = category("temp").expect("є");
        assert_eq!(scan(temp, &sb.env(), SystemTime::now()), Found::default());
        assert_eq!(scan(temp, &sb.env(), later(2)).files, 1);
    }

    #[test]
    fn attachments_edited_from_outlook_are_kept() {
        let sb = Sandbox::new();
        let edited = sb.file(r"Local\Microsoft\Windows\INetCache\Content.Outlook\AB12\report.docx", 10);
        sb.file(r"Local\Microsoft\Windows\INetCache\IE\x.js", 5);
        let result = clean(category("inet").expect("є"), &sb.env(), later(2));
        assert_eq!(result, Cleaned { freed: 5, deleted: 1, skipped: 0 });
        assert!(edited.exists());
    }

    /// `INetCache`, що сам є з'єднанням, веде в чужу теку: її вміст — не кеш.
    #[cfg(windows)]
    #[test]
    fn a_linked_internet_cache_is_not_cleaned() {
        let sb = Sandbox::new();
        let report = sb.file(r"Scratch\Project\report.docx", 10);
        let link = sb.0.join(r"Local\Microsoft\Windows\INetCache");
        fs::create_dir_all(link.parent().expect("тека")).expect("тека");
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&link)
            .arg(sb.0.join("Scratch"))
            .output()
            .is_ok_and(|o| o.status.success());
        assert!(made, "mklink /J не спрацював");
        let inet = category("inet").expect("є");
        let found = scan(inet, &sb.env(), later(2));
        let result = clean(inet, &sb.env(), later(2));
        fs::remove_dir(&link).expect("з'єднання прибрано");
        assert_eq!((found, result), (Found::default(), Cleaned::default()));
        assert!(report.exists());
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
