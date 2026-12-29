//! Керування конфігом Equalizer APO.
//!
//! Equalizer APO сам перечитує `config.txt` після кожної зміни — звук міняється одразу.
//! Opti кладе пресет у `opti-preset.txt` і підключає його з `config.txt`. Те, що було в
//! `config.txt` до Opti (наприклад, налаштування Peace), зберігається в
//! `config.before-opti.txt` і повертається командою «від'єднати».
//!
//! Імена файлів і маркер ті самі, що й у Python-версії Opti: активний пресет після
//! оновлення програми лишається активним.

use super::apo::{self, Layout, LAYOUT_MARKER, MARKER};
use super::library::{canonical_id, Preset, FLAT};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::{fs, io};

pub const PRESET_FILE: &str = "opti-preset.txt";
pub const BACKUP_FILE: &str = "config.before-opti.txt";
pub const CONFIG_FILE: &str = "config.txt";

const INCLUDE_LINE: &str = "Include: opti-preset.txt";
const CONFIG_HEAD: &str = "# Managed by Opti. Your previous settings are kept in config.before-opti.txt;\n\
                           # \"Restore my config\" in Opti brings them back.\n";
pub(crate) const CONFIG_TEXT: &str = "# Managed by Opti. Your previous settings are kept in config.before-opti.txt;\n\
                           # \"Restore my config\" in Opti brings them back.\n\
                           Include: opti-preset.txt\n";
/// Після цих рядків у конфігу із секціями — дописане кимось іншим. Воно діє на всі пристрої, як у
/// звичайному конфігу, а не лише на пристрій останньої секції.
const EVERYWHERE: &str = "Device: all\nStage: post-mix capture\n";
const LAYOUT_END: &str = "# Opti ends here. Lines you add below this one are kept.";
/// Рядок у `config.txt`: там чернетка редактора, а не пресети з бібліотеки.
const DRAFT_MARKER: &str = "# Opti draft";
/// Рядок у файлі пресета з чернеткою: який загальний пресет був до неї або [`USER_CONFIG`].
const DRAFT_OVER: &str = "# Opti draft over: ";
/// Opti конфігом не керувала. Пробіл — щоб не сплутати з ідентифікатором пресета.
const USER_CONFIG: &str = "user config";
const DETACHED_TEXT: &str = "# Opti preset is off\n";

/// Що було в конфігу до чернетки редактора.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Before {
    /// Загальний пресет.
    Preset(String),
    /// Конфіг користувача: Opti ним не керувала.
    UserConfig,
}

/// Файли теки `config`, з якими працює Opti (див. [`Engine::snapshot`]).
pub struct Snapshot {
    managed: bool,
    files: [(&'static str, Option<Vec<u8>>); 3],
}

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
        read_bytes(&self.path(CONFIG_FILE)).ok().flatten().is_some_and(|bytes| managed(&bytes))
    }

    /// Ідентифікатор активного пресета або `None`, якщо Opti конфігом не керує.
    pub fn current(&self) -> Option<String> {
        self.current_checked().ok().flatten()
    }

    /// Під час відкату зайнятий файл не означає, що користувач від'єднав Opti.
    pub fn current_checked(&self) -> io::Result<Option<String>> {
        if !read_bytes(&self.path(CONFIG_FILE))?.is_some_and(|bytes| managed(&bytes)) {
            return Ok(None);
        }
        Ok(preset_id(&fs::read_to_string(self.path(PRESET_FILE))?))
    }

    /// Те саме, але замість чернетки редактора — те, що було до неї.
    pub fn settled(&self) -> io::Result<Option<String>> {
        match self.draft()? {
            Some(Before::Preset(id)) => Ok(Some(id)),
            Some(Before::UserConfig) => Ok(None),
            None => self.current_checked(),
        }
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
        self.apply_layout(&Layout { general: preset, pinned: Vec::new(), rest: &[], mic: None })
    }

    /// Вмикає розкладку: загальний пресет і власні пресети закріплених пристроїв.
    /// Без закріплених пристроїв конфіг виходить таким самим, як після [`Engine::apply`].
    pub fn apply_layout(&self, layout: &Layout) -> io::Result<()> {
        self.write_layout(layout, false)
    }

    /// Те саме для чернетки редактора: обидва файли позначено, щоб після збою живлення її прибрати.
    /// Файл пресета ще й пам'ятає, що було до першої чернетки. Позначки знімає наступний
    /// [`Engine::apply_layout`].
    pub fn apply_draft(&self, layout: &Layout) -> io::Result<()> {
        self.write_layout(layout, true)
    }

    fn write_layout(&self, layout: &Layout, draft: bool) -> io::Result<()> {
        // Конфіг читаємо один раз: і рішення «наш чи ні», і копія — з тих самих байтів. Друге читання
        // могло б дати інше (файл саме зайняли) і затерти копію конфігу користувача нашим конфігом.
        // Якщо прочитати не вдалося (файл зайнятий), нічого не перезаписуємо.
        let config = read_bytes(&self.path(CONFIG_FILE))?.unwrap_or_default();
        // Порожній файл чи самі нулі лишає збій живлення посеред запису: наявна копія цінніша.
        let blank = config.iter().all(|&b| b == 0);
        if !managed(&config) && !(blank && self.path(BACKUP_FILE).exists()) {
            // Конфіг не наш — отже, це найсвіжіший конфіг користувача: Opti підключається вперше
            // або його переписала інша програма (Peace). Копіюємо байти як є, з будь-яким кодуванням і BOM.
            write_atomic(&self.path(BACKUP_FILE), &config)?;
        }
        // Файл загального пресета пишеться в обох режимах: за його першим рядком
        // Opti (і стара Python-версія) впізнає, який пресет активний.
        let preset = self.path(PRESET_FILE);
        let previous = read_bytes(&preset)?;
        let (mut preset_text, mut text) = (apo::render(layout.general), config_text(layout));
        if draft {
            let over = if managed(&config) {
                before_draft(&String::from_utf8_lossy(previous.as_deref().unwrap_or_default()))
            } else {
                USER_CONFIG.to_string()
            };
            // Після першого рядка: за ним упізнають активний пресет.
            preset_text = preset_text.replacen('\n', &format!("\n{DRAFT_OVER}{over}\n"), 1);
            // Одразу після заголовка: `Device:` і рядок із його пристроєм лишаються поруч.
            text = text.replacen(CONFIG_HEAD, &format!("{CONFIG_HEAD}{DRAFT_MARKER}\n"), 1);
        }
        let (above, below) = added(&config);
        let text = [above, text.into_bytes(), below].concat();
        write_atomic(&preset, preset_text)?;
        // config.txt переписуємо щоразу: Equalizer APO стежить саме за ним і може
        // не помітити зміну підключеного файла.
        if let Err(error) = write_atomic(&self.path(CONFIG_FILE), text) {
            let rollback = match previous {
                Some(bytes) => write_atomic(&preset, bytes),
                None => fs::remove_file(&preset),
            };
            if let Err(e) = rollback {
                return Err(io::Error::other(format!("{error}, preset rollback: {e}")));
            }
            return Err(error);
        }
        Ok(())
    }

    /// Що було до чернетки редактора, яка грає зараз (див. [`Engine::apply_draft`]); `None` — чернетки
    /// немає. Файл пресета пишеться першим, тож після збою між двома записами правда — в ньому.
    pub fn draft(&self) -> io::Result<Option<Before>> {
        let config = read_bytes(&self.path(CONFIG_FILE))?.unwrap_or_default();
        if !managed(&config) {
            return Ok(None);
        }
        let preset = read_bytes(&self.path(PRESET_FILE))?.unwrap_or_default();
        let preset = String::from_utf8_lossy(&preset);
        // Попередня версія Opti позначала лише `config.txt`.
        let marked = String::from_utf8_lossy(&config).lines().any(|l| l.trim() == DRAFT_MARKER);
        Ok((marked || draft_over(&preset).is_some()).then(|| match before_draft(&preset) {
            over if over == USER_CONFIG => Before::UserConfig,
            id => Before::Preset(id),
        }))
    }

    /// Запам'ятовує файли, щоб повернути їх через [`Engine::put_back`], коли решта дії не вдасться.
    pub fn snapshot(&self) -> io::Result<Snapshot> {
        let read = |name| Ok::<_, io::Error>((name, read_bytes(&self.path(name))?));
        let files = [read(CONFIG_FILE)?, read(PRESET_FILE)?, read(BACKUP_FILE)?];
        Ok(Snapshot { managed: files[0].1.as_deref().is_some_and(managed), files })
    }

    /// Повертає файли, якими вони були. Конфіг користувача весь час є на диску: спершу пишеться
    /// файл, що його тримає, — `config.txt`, а коли ним керувала Opti, то копія.
    pub fn put_back(&self, snapshot: &Snapshot) -> io::Result<()> {
        let mut files: Vec<_> = snapshot.files.iter().collect();
        if snapshot.managed {
            files.reverse();
        }
        for (name, bytes) in files {
            match bytes {
                Some(bytes) => write_atomic(&self.path(name), bytes)?,
                None => remove(&self.path(name))?,
            }
        }
        Ok(())
    }

    /// Закріплені пристрої в чинному конфігу: (пристрій, пресет). Порожньо, якщо Opti
    /// конфігом не керує або власних пресетів немає.
    pub fn device_presets(&self) -> Vec<(String, String)> {
        read(&self.path(CONFIG_FILE))
            .filter(|text| text.lines().any(|l| l.trim() == LAYOUT_MARKER))
            .map(|text| apo::parse_layout(&text))
            .unwrap_or_default()
    }

    /// Пресет мікрофона в чинному конфігу. `None`, якщо Opti конфігом не керує або секції немає.
    pub fn mic_current(&self) -> Option<String> {
        read(&self.path(CONFIG_FILE))
            .filter(|text| text.lines().any(|l| l.trim() == LAYOUT_MARKER))
            .and_then(|text| apo::parse_mic(&text))
    }

    /// Повертає конфіг, який був до Opti. Резервну копію після цього прибирає,
    /// щоб наступне підключення зберегло вже свіжий конфіг користувача. Рядки, дописані в конфіг
    /// Opti, лишаються (крім копії в UTF-16: рядки в іншому кодуванні її зіпсували б).
    pub fn detach(&self) -> io::Result<()> {
        let config = read_bytes(&self.path(CONFIG_FILE))?.unwrap_or_default();
        if !managed(&config) {
            return Ok(());
        }
        let mut before = fs::read(self.path(BACKUP_FILE))?;
        if std::str::from_utf8(&before).is_ok() {
            let known: Vec<Vec<u8>> = before.split(|b| *b == b'\n').map(|l| l.trim_ascii().to_vec()).collect();
            let new = |lines: Vec<u8>| -> Vec<u8> {
                let lines = lines.split_inclusive(|b| *b == b'\n');
                lines.filter(|l| !known.iter().any(|k| k == l.trim_ascii())).collect::<Vec<_>>().concat()
            };
            let (above, below) = added(&config);
            let (above, below) = (new(above), new(below));
            if !below.is_empty() && !before.is_empty() && !before.ends_with(b"\n") {
                before.push(b'\n');
            }
            before = [above, before, below].concat();
        }
        write_atomic(&self.path(CONFIG_FILE), &before)?;
        write_atomic(&self.path(PRESET_FILE), DETACHED_TEXT)?;
        remove(&self.path(BACKUP_FILE))
    }
}

/// Ідентифікатор із першого рядка файла пресета.
fn preset_id(text: &str) -> Option<String> {
    let line = text.trim_start_matches('\u{feff}').lines().next()?;
    let id = line.strip_prefix(MARKER)?.trim();
    (!id.is_empty()).then(|| canonical_id(id).to_string())
}

/// Запис про те, що було до чернетки, у файлі пресета.
fn draft_over(text: &str) -> Option<&str> {
    text.lines().find_map(|line| line.strip_prefix(DRAFT_OVER)).map(str::trim)
}

/// Що було до чернетки, за файлом пресета в конфігу Opti: запис про це, інакше сам пресет.
/// Без файла пресета Equalizer APO нічого не обробляє.
fn before_draft(text: &str) -> String {
    draft_over(text).map(str::to_string).or_else(|| preset_id(text)).unwrap_or_else(|| FLAT.to_string())
}

/// Вміст `config.txt` для розкладки.
fn config_text(layout: &Layout) -> String {
    let sections = apo::render_layout(layout);
    if sections.is_empty() {
        CONFIG_TEXT.to_string()
    } else {
        // Із секціями загальний файл не підключається: він наклався б на пристрої зі своїм пресетом.
        format!("{CONFIG_HEAD}{LAYOUT_MARKER}\n{sections}{EVERYWHERE}{LAYOUT_END}\n")
    }
}

/// Чи це конфіг, записаний Opti: звичайний (підключає файл пресета) або із секціями пристроїв.
/// Байти не в UTF-8 (хтось дописав їх у наш конфіг) не роблять конфіг чужим — інакше наступне
/// ввімкнення затерло б ним копію конфігу користувача.
fn managed(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    text.lines().map(str::trim).any(|l| l == INCLUDE_LINE || l == LAYOUT_MARKER)
}

/// Рядки, дописані в конфіг Opti: вище за її заголовок і нижче за її частину.
fn added(config: &[u8]) -> (Vec<u8>, Vec<u8>) {
    if !managed(config) {
        return Default::default();
    }
    let config = config.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(config);
    let lines: Vec<&[u8]> = config.split_inclusive(|b| *b == b'\n').collect();
    let find = |lines: &[&[u8]], text: &str| lines.iter().position(|l| l.trim_ascii() == text.as_bytes());
    let head = CONFIG_HEAD.lines().next().unwrap_or_default();
    let (above, own) = lines.split_at(find(&lines, head).unwrap_or(0));
    let below = if find(own, LAYOUT_MARKER).is_some() {
        // Де закінчується конфіг старої версії, невідомо: вона рядка-межі не писала.
        find(own, LAYOUT_END).map(|end| own[end + 1..].concat()).unwrap_or_default()
    } else {
        let ours = |l: &[u8]| l.is_empty() || l == DRAFT_MARKER.as_bytes() || find(&[l], INCLUDE_LINE).is_some();
        let ours = |l: &[u8]| ours(l) || CONFIG_HEAD.lines().any(|h| l == h.as_bytes());
        own.iter().copied().filter(|l| !ours(l.trim_ascii())).collect::<Vec<_>>().concat()
    };
    (above.concat(), below)
}

/// Читає текст; BOM на початку (його лишає Блокнот) відкидає.
fn read(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    Some(text.strip_prefix('\u{feff}').map(str::to_string).unwrap_or(text))
}

/// Байти файла як є; `None` — файла немає. Інші помилки (зайнятий, немає доступу) — `Err`.
fn read_bytes(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Видаляє файл; відсутній — не помилка.
fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Пише файл цілком або ніяк: Equalizer APO не повинен побачити половину конфігу.
fn write_atomic(path: &Path, text: impl AsRef<[u8]>) -> io::Result<()> {
    let tmp = path.with_extension("opti-tmp");
    // Спершу дані на диск, потім заміна: інакше після збою живлення у файлі самі нулі.
    let written = fs::File::create(&tmp).and_then(|mut file| {
        file.write_all(text.as_ref())?;
        file.sync_all()
    });
    written.and_then(|()| replace(&tmp, path)).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// Скільки разів заміну довелося повторити з останнього [`take_retries`].
static RETRIES: AtomicU32 = AtomicU32::new(0);

/// Повтори заміни файлів з минулого виклику — для журналу: чи справді APO заважав записові.
pub fn take_retries() -> u32 {
    RETRIES.swap(0, Ordering::Relaxed)
}

/// Ставить `tmp` на місце `path`. Після кожної зміни Equalizer APO перечитує конфіг і на ці
/// мілісекунди тримає файли відкритими — Windows тоді відмовляє в заміні. Чекаємо, поки відпустить.
fn replace(tmp: &Path, path: &Path) -> io::Result<()> {
    const ATTEMPTS: u32 = 20;
    const PAUSE: std::time::Duration = std::time::Duration::from_millis(25);
    let mut attempt = 1;
    loop {
        match fs::rename(tmp, path) {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied && attempt < ATTEMPTS => {
                attempt += 1;
                RETRIES.fetch_add(1, Ordering::Relaxed);
                std::thread::sleep(PAUSE);
            }
            result => return result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::Library;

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
    fn unreadable_config_is_not_a_manual_detach_during_restore() {
        let dir = TempDir::new();
        fs::create_dir(dir.0.join(CONFIG_FILE)).expect("недоступний конфіг");
        assert!(dir.engine().current_checked().is_err());
    }

    #[test]
    fn fresh_folder_is_not_managed() {
        let dir = TempDir::new();
        assert!(!dir.engine().is_managed());
        assert_eq!(dir.engine().current(), None);
    }

    #[test]
    fn a_probe_left_by_a_crash_does_not_make_the_folder_read_only() {
        let dir = TempDir::new();
        fs::write(dir.0.join(".opti-write-test"), "").expect("запис");
        assert!(dir.engine().writable());
        assert!(!dir.0.join(".opti-write-test").exists());
    }

    #[cfg(windows)]
    #[test]
    fn failed_config_replace_restores_the_previous_preset_or_its_absence() {
        use std::os::windows::fs::OpenOptionsExt;
        for managed in [true, false] {
            let (dir, lib) = (TempDir::new(), Library::builtin());
            let engine = dir.engine();
            let path = dir.0.join(CONFIG_FILE);
            if managed {
                engine.apply(lib.get("bass").expect("є")).expect("запис");
            } else {
                fs::write(&path, "mine").expect("запис");
            }
            let config = dir.read(CONFIG_FILE);
            let preset = fs::read(dir.0.join(PRESET_FILE)).ok();
            let lock = fs::OpenOptions::new().read(true).share_mode(1).open(&path).expect("замок");
            assert!(engine.apply(lib.get("voice").expect("є")).is_err());
            drop(lock);
            assert_eq!(dir.read(CONFIG_FILE), config);
            assert_eq!(engine.current().as_deref(), managed.then_some("bass"));
            assert_eq!(fs::read(dir.0.join(PRESET_FILE)).ok(), preset);
        }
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
    fn utf16_config_survives_attach_and_detach() {
        let (dir, lib) = (TempDir::new(), Library::builtin());
        let original = [0xFF, 0xFE, 0x61, 0x00, 0x0D, 0x00, 0x0A, 0x00];
        fs::write(dir.0.join(CONFIG_FILE), original).expect("запис");
        dir.engine().apply(lib.get("bass").expect("є")).expect("запис");
        assert_eq!(fs::read(dir.0.join(BACKUP_FILE)).expect("копія"), original);
        dir.engine().detach().expect("від'єднання");
        assert_eq!(fs::read(dir.0.join(CONFIG_FILE)).expect("конфіг"), original);
    }

    #[test]
    fn bom_survives_attach_and_detach() {
        let (dir, lib) = (TempDir::new(), Library::builtin());
        let original = b"\xEF\xBB\xBFPreamp: -3 dB\r\n";
        fs::write(dir.0.join(CONFIG_FILE), original).expect("запис");
        dir.engine().apply(lib.get("bass").expect("є")).expect("запис");
        dir.engine().detach().expect("від'єднання");
        assert_eq!(fs::read(dir.0.join(CONFIG_FILE)).expect("конфіг"), original);
    }

    #[test]
    fn config_replaced_by_another_program_refreshes_the_backup() {
        let (dir, lib) = (TempDir::new(), Library::builtin());
        fs::write(dir.0.join(CONFIG_FILE), "A\n").expect("запис");
        dir.engine().apply(lib.get("bass").expect("є")).expect("запис");
        // Інша програма (Peace) переписала конфіг, а давня копія лишилась.
        fs::write(dir.0.join(CONFIG_FILE), "PEACE\n").expect("запис");
        dir.engine().apply(lib.get("rock").expect("є")).expect("запис");
        assert_eq!(dir.read(BACKUP_FILE), "PEACE\n");
        dir.engine().detach().expect("від'єднання");
        assert_eq!(dir.read(CONFIG_FILE), "PEACE\n");
    }

    /// Після збою живлення `config.txt` може лишитися з самих нулів: це не конфіг користувача.
    #[test]
    fn a_config_zeroed_by_a_power_failure_does_not_replace_the_users_copy() {
        let dir = crate::testutil::TempDir::new("opti-engine-zeroed");
        let (config, copy) = (dir.path().join(CONFIG_FILE), dir.path().join(BACKUP_FILE));
        fs::write(&config, "Include: peace.txt\n").expect("запис");
        let (engine, library) = (Engine::new(dir.path()), Library::builtin());
        let warm = library.get("warm").expect("є");
        engine.apply(warm).expect("увімкнено");
        fs::write(&config, [0u8; 390]).expect("збій");
        engine.apply(warm).expect("увімкнено знову");
        assert_eq!(fs::read_to_string(&copy).expect("копія"), "Include: peace.txt\n");
        assert_eq!(engine.current().as_deref(), Some("warm"));
    }

    /// Порожній чи зниклий `config.txt` — теж не конфіг користувача, коли копія вже є.
    #[test]
    fn an_empty_or_missing_config_does_not_replace_the_users_copy() {
        for missing in [false, true] {
            let (dir, lib) = (TempDir::new(), Library::builtin());
            fs::write(dir.0.join(CONFIG_FILE), "Include: peace.txt\n").expect("запис");
            dir.engine().apply(lib.get("bass").expect("є")).expect("увімкнено");
            if missing {
                fs::remove_file(dir.0.join(CONFIG_FILE)).expect("видалення");
            } else {
                fs::write(dir.0.join(CONFIG_FILE), "").expect("запис");
            }
            dir.engine().apply(lib.get("rock").expect("є")).expect("увімкнено знову");
            assert_eq!(dir.read(BACKUP_FILE), "Include: peace.txt\n", "{missing}");
            dir.engine().detach().expect("від'єднання");
            assert_eq!(dir.read(CONFIG_FILE), "Include: peace.txt\n", "{missing}");
        }
    }

    #[test]
    fn attaching_to_an_empty_folder_can_be_undone() {
        let (dir, lib) = (TempDir::new(), Library::builtin());
        dir.engine().apply(lib.get("bass").expect("є")).expect("увімкнено");
        dir.engine().detach().expect("від'єднання");
        assert_eq!(dir.read(CONFIG_FILE), "");
    }

    #[test]
    fn unreadable_config_is_never_overwritten() {
        let (dir, lib) = (TempDir::new(), Library::builtin());
        // Тека з іменем конфігу: прочитати її як файл не можна — як файл, зайнятий іншою програмою.
        fs::create_dir_all(dir.0.join(CONFIG_FILE)).expect("тека");
        assert!(dir.engine().apply(lib.get("bass").expect("є")).is_err());
        assert!(!dir.0.join(BACKUP_FILE).exists());
        assert!(!dir.0.join(PRESET_FILE).exists());
    }

    #[test]
    fn own_config_with_non_utf8_bytes_does_not_overwrite_the_backup() {
        let (dir, lib) = (TempDir::new(), Library::builtin());
        fs::write(dir.0.join(CONFIG_FILE), "Include: peace.txt\n").expect("запис");
        dir.engine().apply(lib.get("bass").expect("є")).expect("запис");
        // У конфіг Opti дописали байти не в UTF-8: він усе одно наш, а не користувача.
        let mut bytes = fs::read(dir.0.join(CONFIG_FILE)).expect("конфіг");
        bytes.extend_from_slice(b"# \xFF\xFE\x80\n");
        fs::write(dir.0.join(CONFIG_FILE), bytes).expect("запис");
        assert!(dir.engine().is_managed());
        dir.engine().apply(lib.get("rock").expect("є")).expect("запис");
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

    const HEADPHONES: &str = "{0.0.0.00000000}.{2671aa9f-6aaa-4767-bc2c-a0b124f6a944}";
    const SPEAKERS: &str = "{0.0.0.00000000}.{3dc975bb-cd7d-4a4e-ab23-97a6ccd3479b}";

    /// Загальний пресет + по одному закріпленому на кожну пару (пристрій, пресет).
    fn apply_layout(dir: &TempDir, general: &str, pinned: &[(&str, &str)], rest: &[&str]) {
        let lib = Library::builtin();
        let rest: Vec<String> = rest.iter().map(|s| s.to_string()).collect();
        let layout = Layout {
            general: lib.get(general).expect("є"),
            pinned: pinned.iter().map(|(device, id)| (*device, lib.get(id).expect("є"))).collect(),
            rest: &rest,
            mic: None,
        };
        dir.engine().apply_layout(&layout).expect("запис");
    }

    #[test]
    fn config_without_mic_is_byte_identical() {
        let dir = TempDir::new();
        apply_layout(&dir, "balanced", &[], &[SPEAKERS]);
        assert_eq!(dir.read(CONFIG_FILE), CONFIG_TEXT);
    }

    #[test]
    fn config_with_mic_is_managed_and_reports_both_presets() {
        let dir = TempDir::new();
        let lib = Library::builtin();
        let mut mic = lib.get("flat").expect("є").clone();
        mic.id = "mic_clean".into();
        let rest: Vec<String> = Vec::new();
        let layout = Layout {
            general: lib.get("balanced").expect("є"),
            pinned: Vec::new(),
            rest: &rest,
            mic: Some(apo::Mic { preset: &mic, plugin: None }),
        };
        dir.engine().apply_layout(&layout).expect("запис");
        assert!(dir.engine().is_managed());
        assert_eq!(dir.engine().current().as_deref(), Some("balanced"));
        assert_eq!(dir.engine().mic_current().as_deref(), Some("mic_clean"));
        assert!(dir.read(CONFIG_FILE).contains(LAYOUT_MARKER));
    }

    #[test]
    fn layout_without_pinned_devices_is_the_plain_config() {
        let (plain, layout) = (TempDir::new(), TempDir::new());
        plain.engine().apply(Library::builtin().get("bass").expect("є")).expect("запис");
        apply_layout(&layout, "bass", &[], &[SPEAKERS]);
        assert_eq!(layout.read(CONFIG_FILE), plain.read(CONFIG_FILE));
        assert_eq!(layout.read(PRESET_FILE), plain.read(PRESET_FILE));
    }

    #[test]
    fn layout_with_a_pinned_device_is_managed_by_opti() {
        let dir = TempDir::new();
        apply_layout(&dir, "balanced", &[(HEADPHONES, "bass")], &[SPEAKERS]);
        assert!(dir.engine().is_managed());
    }

    #[test]
    fn general_preset_is_still_reported_under_a_layout() {
        let dir = TempDir::new();
        apply_layout(&dir, "balanced", &[(HEADPHONES, "bass")], &[SPEAKERS]);
        assert_eq!(dir.engine().current().as_deref(), Some("balanced"));
    }

    #[test]
    fn pinned_devices_are_read_back_from_the_config() {
        let dir = TempDir::new();
        apply_layout(&dir, "balanced", &[(HEADPHONES, "bass"), (SPEAKERS, "rock")], &[]);
        let expected = vec![(HEADPHONES.to_string(), "bass".to_string()), (SPEAKERS.to_string(), "rock".to_string())];
        assert_eq!(dir.engine().device_presets(), expected);
    }

    #[test]
    fn layout_config_does_not_include_the_general_file() {
        // Інакше загальний пресет наклався б на пристрої зі своїм пресетом.
        let dir = TempDir::new();
        apply_layout(&dir, "balanced", &[(HEADPHONES, "bass")], &[SPEAKERS]);
        assert!(!dir.read(CONFIG_FILE).contains("Include"), "{}", dir.read(CONFIG_FILE));
    }

    #[test]
    fn first_layout_keeps_the_users_config() {
        let dir = TempDir::new();
        fs::write(dir.0.join(CONFIG_FILE), "Include: peace.txt\n").expect("запис");
        apply_layout(&dir, "balanced", &[(HEADPHONES, "bass")], &[SPEAKERS]);
        assert_eq!(dir.read(BACKUP_FILE), "Include: peace.txt\n");
    }

    #[test]
    fn switching_from_plain_to_layout_does_not_overwrite_the_backup() {
        let dir = TempDir::new();
        fs::write(dir.0.join(CONFIG_FILE), "Include: peace.txt\n").expect("запис");
        apply_layout(&dir, "balanced", &[], &[]);
        apply_layout(&dir, "balanced", &[(HEADPHONES, "bass")], &[SPEAKERS]);
        apply_layout(&dir, "rock", &[(HEADPHONES, "bass")], &[SPEAKERS]);
        assert_eq!(dir.read(BACKUP_FILE), "Include: peace.txt\n");
    }

    #[test]
    fn detach_from_a_layout_restores_the_users_config() {
        let dir = TempDir::new();
        fs::write(dir.0.join(CONFIG_FILE), "Include: peace.txt\n").expect("запис");
        apply_layout(&dir, "balanced", &[(HEADPHONES, "bass")], &[SPEAKERS]);
        dir.engine().detach().expect("запис");
        assert_eq!(dir.read(CONFIG_FILE), "Include: peace.txt\n");
    }

    #[test]
    fn detached_config_has_no_device_presets() {
        let dir = TempDir::new();
        apply_layout(&dir, "balanced", &[(HEADPHONES, "bass")], &[SPEAKERS]);
        dir.engine().detach().expect("запис");
        assert_eq!(dir.engine().device_presets(), Vec::new());
    }

    #[test]
    fn unpinning_the_last_device_returns_to_the_plain_config() {
        let (plain, dir) = (TempDir::new(), TempDir::new());
        plain.engine().apply(Library::builtin().get("balanced").expect("є")).expect("запис");
        apply_layout(&dir, "balanced", &[(HEADPHONES, "bass")], &[SPEAKERS]);
        apply_layout(&dir, "balanced", &[], &[SPEAKERS]);
        assert_eq!(dir.read(CONFIG_FILE), plain.read(CONFIG_FILE));
    }

    #[test]
    fn someone_elses_config_is_not_read_as_device_presets() {
        let dir = TempDir::new();
        fs::write(dir.0.join(CONFIG_FILE), format!("{}{HEADPHONES} bass\n", apo::DEVICE_MARKER)).expect("запис");
        assert_eq!(dir.engine().device_presets(), Vec::new());
    }

    /// Рядки, дописані в конфіг Opti (так робить, наприклад, HeSuVi), не зникають.
    #[test]
    fn lines_added_to_an_opti_config_survive_switching_and_detaching() {
        let pins: [&[(&str, &str)]; 2] = [&[], &[(HEADPHONES, "bass")]];
        for (first, then) in [(0, 0), (1, 1), (0, 1), (1, 0)] {
            let dir = TempDir::new();
            let path = dir.0.join(CONFIG_FILE);
            fs::write(&path, "Include: peace.txt\n").expect("запис");
            apply_layout(&dir, "balanced", pins[first], &[SPEAKERS]);
            let edited = format!("Copy: L=R\r\n{}Include: mine.txt\r\n", dir.read(CONFIG_FILE));
            fs::write(&path, edited).expect("запис");
            for id in ["rock", "warm"] {
                apply_layout(&dir, id, pins[then], &[SPEAKERS]);
                let config = dir.read(CONFIG_FILE);
                assert!(config.starts_with("Copy: L=R\r\n# Managed"), "{config}");
                assert!(config.ends_with("Include: mine.txt\r\n"), "{config}");
                assert_eq!(config.matches("Include: mine.txt").count(), 1, "{config}");
                assert_eq!(dir.engine().current().as_deref(), Some(id));
                assert_eq!(dir.engine().device_presets().len(), then);
            }
            assert_eq!(dir.read(BACKUP_FILE), "Include: peace.txt\n");
            dir.engine().detach().expect("від'єднання");
            assert_eq!(dir.read(CONFIG_FILE), "Copy: L=R\r\nInclude: peace.txt\nInclude: mine.txt\r\n");
        }
    }

    /// Дописане після секцій діє на всі пристрої, а не лише на останній.
    #[test]
    fn a_layout_ends_with_every_device_chosen_again() {
        let dir = TempDir::new();
        apply_layout(&dir, "balanced", &[(HEADPHONES, "bass")], &[SPEAKERS]);
        let config = dir.read(CONFIG_FILE);
        let last = config.lines().rfind(|l| l.starts_with("Device:") || l.starts_with("Stage:"));
        assert_eq!(last, Some("Stage: post-mix capture"), "{config}");
        assert!(config.contains("Device: all\nStage: post-mix capture\n"), "{config}");
    }

    #[test]
    fn detach_without_config_is_a_noop() {
        let dir = TempDir::new();
        dir.engine().detach().expect("немає конфігу");
        assert!(!dir.0.join(CONFIG_FILE).exists());
    }

    #[test]
    fn detach_without_backup_preserves_managed_config() {
        let dir = TempDir::new();
        fs::write(dir.0.join(CONFIG_FILE), CONFIG_TEXT).expect("запис");
        assert!(dir.engine().detach().is_err());
        assert_eq!(dir.read(CONFIG_FILE), CONFIG_TEXT);
        assert!(!dir.0.join(PRESET_FILE).exists());
    }

    #[test]
    fn detach_reports_unreadable_config() {
        let dir = TempDir::new();
        fs::create_dir(dir.0.join(CONFIG_FILE)).expect("тека замість файла");
        fs::write(dir.0.join(BACKUP_FILE), "mine").expect("копія");
        assert!(dir.engine().detach().is_err());
        assert_eq!(dir.read(BACKUP_FILE), "mine");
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

    /// Equalizer APO перечитує конфіг після кожної зміни й тримає файли відкритими без дозволу
    /// на заміну. Якщо Opti саме тоді пише новий пресет, Windows відмовляє в доступі.
    #[test]
    fn file_briefly_held_by_a_reader_is_still_replaced() {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        let (dir, lib) = (TempDir::new(), Library::builtin());
        dir.engine().apply(lib.get("bass").expect("є")).expect("запис");
        for name in [PRESET_FILE, CONFIG_FILE] {
            let held =
                fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(dir.0.join(name)).expect(name);
            let reader = std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(150));
                drop(held);
            });
            let result = dir.engine().apply(lib.get("voice").expect("є"));
            reader.join().expect("читач");
            result.unwrap_or_else(|e| panic!("{name}: {e:?}"));
            assert!(take_retries() > 0, "{name}: повтори мають потрапити в журнал");
            assert_eq!(dir.engine().current().as_deref(), Some("voice"), "{name}");
            dir.engine().apply(lib.get("bass").expect("є")).expect("запис");
        }
    }

    #[test]
    fn missing_folder_reports_an_error_and_is_not_writable() {
        let engine = Engine::new(std::env::temp_dir().join("opti-engine-does-not-exist"));
        assert!(!engine.writable());
        assert!(engine.apply(Library::builtin().get("bass").expect("є")).is_err());
    }
}
