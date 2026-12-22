//! Файлові дрібниці: обхід тек без переходу за посиланнями й точками з'єднання
//! (junction) і читання/запис JSON-файлів даних.
//!
//! Обхід — головний запобіжник очищення: точка з'єднання в теці кешу може вести,
//! наприклад, у «Документи», і наївний обхід видалив би звідти файли.

use serde::de::DeserializeOwned;
use serde::Serialize;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};
use std::{fs, io};

/// Читає JSON; відсутній або зіпсований файл — `None`.
pub fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok())
}

/// Лише відсутній журнал можна почати з нуля. Пошкоджений лишаємо на місці.
pub(crate) fn read_journal<T: DeserializeOwned + Default>(path: &Path) -> io::Result<T> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e),
    }
}

/// Що вийшло з читання файла даних.
#[derive(Debug, PartialEq, Eq)]
pub enum Load<T> {
    /// Файла немає — звичайний перший запуск.
    Missing,
    Ok(T),
    /// Файл є, але його не вдалося прочитати (зайнятий) чи розібрати (зіпсований). Зіпсований
    /// відкладено поруч як `<ім'я>.broken-<секунди>`, щоб наступне збереження не стерло дані.
    Broken,
}

/// Читає JSON, розрізняючи «файла немає» і «файл зіпсований».
pub fn load_json<T: DeserializeOwned>(path: &Path) -> Load<T> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Load::Missing,
        Err(_) => return Load::Broken,
    };
    match serde_json::from_slice(&bytes) {
        Ok(value) => Load::Ok(value),
        Err(_) => {
            set_aside(path);
            Load::Broken
        }
    }
}

/// Як [`load_json`], але для запуску програми: файл, що лежить на місці, проте не прочитався
/// (його саме тримає антивірус чи резервне копіювання), пробуємо прочитати ще кілька разів.
/// Інакше в пам'яті опинилися б типові значення, і перше ж збереження стерло б файл користувача.
pub fn load_json_patiently<T: DeserializeOwned>(path: &Path) -> Load<T> {
    const TRIES: u32 = 5;
    const PAUSE: Duration = Duration::from_millis(100);
    let mut load = load_json(path);
    // Зіпсований файл уже відкладено поруч (його на місці немає) — повторювати нічого.
    for _ in 1..TRIES {
        if !matches!(load, Load::Broken) || !path.exists() {
            break;
        }
        std::thread::sleep(PAUSE);
        load = load_json(path);
    }
    load
}

/// Перейменовує зіпсований файл на `<ім'я>.broken-<секунди>`.
fn set_aside(path: &Path) {
    let seconds = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or_default();
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".broken-{seconds}"));
    let _ = fs::rename(path, path.with_file_name(name));
}

/// Пише JSON цілком або ніяк: у тимчасовий файл поруч, потім перейменування.
/// Обрив посеред запису не лишає напівзаписаного файлу.
pub fn write_json<T: Serialize + ?Sized>(path: &Path, value: &T) -> io::Result<()> {
    // One writer at a time: two threads saving the same file would share its temporary file.
    static WRITING: Mutex<()> = Mutex::new(());
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(value).map_err(io::Error::other)?;
    let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = path.with_extension("json.tmp");
    // Посилання, підкладене на місце tmp, не має отримати запис: файл видаляємо й створюємо наново.
    match fs::remove_file(&tmp) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, path)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub path: PathBuf,
    pub size: u64,
    /// Коли файл з'явився тут або востаннє змінився — що пізніше: розпаковане з архіву має стару
    /// дату зміни, але свіжу дату створення.
    pub touched: SystemTime,
}

/// Див. [`FileEntry::touched`]; для тек — так само.
pub fn touched(meta: &fs::Metadata) -> Option<SystemTime> {
    let modified = meta.modified().ok()?;
    Some(meta.created().map_or(modified, |created| created.max(modified)))
}

#[cfg(windows)]
fn is_link(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_link(meta: &fs::Metadata) -> bool {
    meta.file_type().is_symlink()
}

pub fn is_reparse_point(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| is_link(&m))
}

pub(crate) fn has_link(path: &Path) -> bool {
    path.ancestors().any(is_reparse_point)
}

/// Усі файли під `root` і теки (найглибші — першими, щоб порожні можна було прибрати знизу вгору).
/// Якщо `root` — файл, повертає лише його. Посилання й точки з'єднання пропускаються.
pub fn walk(root: &Path) -> (Vec<FileEntry>, Vec<PathBuf>) {
    let (mut files, mut dirs) = (Vec::new(), Vec::new());
    visit(root, &mut |file| files.push(file), &mut |dir| dirs.push(dir));
    dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    (files, dirs)
}

/// Ті самі файли, що й у `walk`, але по одному, без збирання списків: для підрахунку.
/// Повертає, скільки тек і файлів не вдалося прочитати.
pub fn for_each_file(root: &Path, mut on_file: impl FnMut(FileEntry)) -> u64 {
    visit(root, &mut on_file, &mut |_| {})
}

/// 1 — прочитати не вдалося; 0 — того, що зникло під час обходу, рахувати не треба.
fn unreadable(error: &io::Error) -> u64 {
    u64::from(error.kind() != io::ErrorKind::NotFound)
}

fn visit(root: &Path, on_file: &mut impl FnMut(FileEntry), on_dir: &mut impl FnMut(PathBuf)) -> u64 {
    let meta = match fs::symlink_metadata(root) {
        Ok(meta) => meta,
        Err(e) => return unreadable(&e),
    };
    if has_link(root) || meta.file_type().is_symlink() {
        return 0;
    }
    if meta.is_file() {
        if let Some(touched) = touched(&meta) {
            on_file(FileEntry { path: root.to_path_buf(), size: meta.len(), touched });
        }
        return 0;
    }
    let mut failed = 0;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        // Теки над коренем уже перевірено, тут — чи не підмінили саму теку посиланням.
        if is_reparse_point(&dir) {
            continue;
        }
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) => {
                failed += unreadable(&e);
                continue;
            }
        };
        for entry in entries {
            // `metadata` запису Windows уже дала разом з переліком: файли не відкриваються по одному.
            let read = entry.and_then(|e| e.metadata().map(|meta| (e.path(), meta)));
            let (path, meta) = match read {
                Ok(read) => read,
                Err(e) => {
                    failed += unreadable(&e);
                    continue;
                }
            };
            if is_link(&meta) {
                continue;
            }
            if meta.is_dir() {
                stack.push(path.clone());
                on_dir(path);
            } else if let Some(touched) = touched(&meta) {
                on_file(FileEntry { path, size: meta.len(), touched });
            }
        }
    }
    failed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_json_does_not_follow_a_planted_tmp_link() {
        let dir = crate::testutil::TempDir::new("opti-write-json-link");
        let victim = dir.path().join("victim.txt");
        fs::write(&victim, "keep").expect("жертва");
        // Жорстке посилання створюється без прав, і `fs::write` його теж проходить.
        fs::hard_link(&victim, dir.path().join("state.json.tmp")).expect("посилання");
        let state = dir.path().join("state.json");
        write_json(&state, &1).expect("запис");
        assert_eq!(fs::read_to_string(&victim).expect("жертва"), "keep");
        assert_eq!(fs::read_to_string(&state).expect("стан"), "1");
    }

    #[test]
    fn two_writers_of_one_file_do_not_break_each_other() {
        let dir = crate::testutil::TempDir::new("opti-write-json-two");
        let file = dir.path().join("games.json");
        let value = vec!["game".to_string(); 200];
        std::thread::scope(|s| {
            let writers: Vec<_> =
                (0..4).map(|_| s.spawn(|| (0..50).try_for_each(|_| write_json(&file, &value)))).collect();
            for writer in writers {
                writer.join().expect("потік").expect("запис");
            }
        });
        assert_eq!(read_json::<Vec<String>>(&file), Some(value));
    }

    #[test]
    fn broken_json_is_moved_aside() {
        let dir = std::env::temp_dir().join(format!("opti-broken-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("тека");
        let file = dir.join("settings.json");
        fs::write(&file, b"{\"a\":").expect("файл");
        assert_eq!(load_json::<serde_json::Value>(&file), Load::Broken);
        assert!(!file.exists());
        let aside: Vec<_> = fs::read_dir(&dir).expect("тека").flatten().map(|e| e.path()).collect();
        assert_eq!(aside.len(), 1);
        assert!(aside[0].to_string_lossy().contains("settings.json.broken-"));
        assert_eq!(fs::read(&aside[0]).expect("копія"), b"{\"a\":");
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn briefly_locked_json_is_read_after_a_retry() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("opti-locked-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("тека");
        let file = dir.join("settings.json");
        fs::write(&file, b"{\"a\":1}").expect("файл");
        // Файл тримає інша програма без спільного доступу й відпускає його за ~150 мс.
        let lock = fs::OpenOptions::new().read(true).share_mode(0).open(&file).expect("замок");
        assert_eq!(load_json::<serde_json::Value>(&file), Load::Broken, "файл має бути зайнятим");
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(150));
            drop(lock);
        });
        assert_eq!(load_json_patiently::<serde_json::Value>(&file), Load::Ok(serde_json::json!({"a": 1})));
        release.join().expect("потік");
        // Зайнятий файл не відкладається як зіпсований.
        assert_eq!(fs::read_dir(&dir).expect("тека").count(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn broken_json_is_not_retried() {
        let dir = std::env::temp_dir().join(format!("opti-broken-patient-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("тека");
        let file = dir.join("play.json");
        fs::write(&file, b"{").expect("файл");
        let started = std::time::Instant::now();
        assert_eq!(load_json_patiently::<serde_json::Value>(&file), Load::Broken);
        assert!(started.elapsed() < std::time::Duration::from_millis(100), "{:?}", started.elapsed());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_json_is_missing() {
        assert_eq!(load_json::<serde_json::Value>(Path::new("Z:/no/such/file.json")), Load::Missing);
    }

    #[test]
    fn walks_nested_folders_and_orders_dirs_deepest_first() {
        let root = std::env::temp_dir().join(format!("opti-walk-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("a/b")).expect("тека");
        fs::write(root.join("a/b/f.txt"), b"12345").expect("файл");
        fs::write(root.join("top.txt"), b"1").expect("файл");
        let (files, dirs) = walk(&root);
        assert_eq!(files.len(), 2);
        assert_eq!(files.iter().map(|f| f.size).sum::<u64>(), 6);
        assert_eq!(dirs, vec![root.join("a").join("b"), root.join("a")]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn for_each_file_sees_the_same_files_as_walk() {
        let root = crate::testutil::TempDir::new("opti-for-each");
        fs::create_dir_all(root.path().join("a/b")).expect("тека");
        fs::write(root.path().join("x.txt"), b"1").expect("файл");
        fs::write(root.path().join("a/b/f.txt"), b"12345").expect("файл");
        let mut seen = Vec::new();
        for_each_file(root.path(), |f| seen.push(f));
        let mut walked = walk(root.path()).0;
        seen.sort_by(|a, b| a.path.cmp(&b.path));
        walked.sort_by(|a, b| a.path.cmp(&b.path));
        assert_eq!(seen.len(), 2);
        assert_eq!(seen, walked);
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_without_access_is_counted_and_the_rest_is_still_seen() {
        let root = crate::testutil::TempDir::new("opti-no-access");
        let closed = root.path().join("closed");
        fs::create_dir_all(&closed).expect("тека");
        fs::write(closed.join("hidden.txt"), b"12345").expect("файл");
        fs::write(root.path().join("seen.txt"), b"1").expect("файл");
        crate::testutil::set_readable(&closed, false);
        let mut seen = 0;
        let failed = for_each_file(root.path(), |_| seen += 1);
        crate::testutil::set_readable(&closed, true);
        assert_eq!((seen, failed), (1, 1));
        assert_eq!(for_each_file(root.path(), |_| {}), 0, "доступ повернуто");
        assert_eq!(for_each_file(&root.path().join("missing"), |_| {}), 0, "теки немає — це не відмова");
    }

    #[test]
    fn single_file_root_is_returned_as_is() {
        let file = std::env::temp_dir().join(format!("opti-walk-file-{}.txt", std::process::id()));
        fs::write(&file, b"abc").expect("файл");
        let (files, dirs) = walk(&file);
        assert_eq!((files.len(), files[0].size, dirs.len()), (1, 3, 0));
        let _ = fs::remove_file(&file);
    }

    #[test]
    fn missing_root_gives_nothing() {
        assert_eq!(walk(Path::new("Z:/no/such/root")), (Vec::new(), Vec::new()));
    }

    #[cfg(windows)]
    #[test]
    fn junctions_are_not_followed() {
        // Точка з'єднання в «кеші», що веде в «документи»: файли документів не мають потрапити в обхід.
        let base = std::env::temp_dir().join(format!("opti-junction-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("cache")).expect("тека");
        fs::create_dir_all(base.join("documents")).expect("тека");
        fs::write(base.join("documents/precious.txt"), b"keep me").expect("файл");
        let link = base.join("cache").join("link");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(base.join("documents"))
            .output()
            .is_ok_and(|o| o.status.success());
        // Точку з'єднання Windows дозволяє створити без прав адміністратора: якщо не вийшло,
        // тест нічого б не перевірив — тому це помилка, а не мовчазний пропуск.
        assert!(made, "mklink /J не спрацював");
        assert!(walk(&link.join("precious.txt")).0.is_empty());
        let (files, dirs) = walk(&base.join("cache"));
        assert!(files.is_empty(), "{files:?}");
        assert!(dirs.is_empty(), "{dirs:?}");
        let _ = fs::remove_dir(&link);
        let _ = fs::remove_dir_all(&base);
    }
}
