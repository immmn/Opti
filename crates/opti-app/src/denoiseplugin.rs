//! Плагін шумоприглушення RNNoise (werman/noise-suppression-for-voice, GPL-3.0): завантаження
//! на вимогу й установлення в `<InstallPath>\VSTPlugins\Opti\`.
//!
//! Архів звіряється з SHA-256 у коді ще до розпакування, а DLL — з власним SHA-256 у ту мить,
//! коли її байти пишуться в теку (див. [`write_verified`]).

use crate::{fxdevices, state, tweakstate};
use opti_core::audio::denoise::PLUGIN_FILE;
use opti_win::{apo, hash, tweaksys};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Сторінка проєкту (ліцензія GPL-3.0) — посилання на картці «Мікрофон».
pub const PAGE_URL: &str = "https://github.com/werman/noise-suppression-for-voice";
pub const URL: &str = "https://github.com/werman/noise-suppression-for-voice/releases/download/v1.10/win-rnnoise.zip";
/// SHA-256 архіву v1.10 (36 МБ), порахований 16.11.2026.
pub const SHA256: &str = "e4dcc186102850f8dcebeb766ad1bf34c24f6280bd614ef84b72dae4783fc517";
/// 64-бітна VST2-DLL стерео в архіві (PE-машина `0x8664`, експорт `VSTPluginMain`).
pub const DLL_IN_ZIP: &str = r"win-rnnoise\vst\rnnoise_stereo.dll";
/// SHA-256 самої DLL — перевіряється щоразу, коли її байти пишуться в теку.
pub const DLL_SHA256: &str = "b2cd23b388bd95cc7a1a3a084b0bd9873992c54f379eed8935e1dc1c3ad07bfe";

/// Скільки можуть працювати `curl.exe` і `tar.exe`, поки їх не вб'ють. Завантаження, що
/// застрягло, `curl.exe` обриває сам (див. `install_via`); це — крайня межа.
const TOOL_TIMEOUT: Duration = Duration::from_secs(600);
/// Архів і тека розпакування в тимчасовій теці. `curl.exe` і `tar.exe` запускаються в ній
/// і отримують лише ці відносні ASCII-імена: з кирилицею в `%TEMP%` (ім'я користувача
/// Windows) самі програми могли б не впоратися.
const ZIP_NAME: &str = "win-rnnoise.zip";
const UNPACKED: &str = "unpacked";

/// Чому плагін не встановлено.
#[derive(Debug, PartialEq)]
pub enum Fail {
    /// Архів не завантажено (немає мережі, `curl.exe` чи сторінки релізу).
    Download,
    /// Архів або DLL не збігаються з хешем у коді.
    Hash,
    /// `tar.exe` не розпакував архів.
    Unpack,
    /// У розпакованому архіві немає DLL на очікуваному місці.
    Missing,
    /// Не скопійовано (причина — для журналу).
    Copy(String),
    /// Користувач відмовився в запиті UAC.
    Cancelled,
}

impl Fail {
    /// Ключ короткого тексту для користувача. Подробиці `Copy` — лише для журналу.
    pub fn message_key(&self) -> &'static str {
        match self {
            Fail::Download => "mic.dn.err.download",
            Fail::Hash | Fail::Missing => "mic.dn.err.check",
            Fail::Cancelled => "mic.dn.err.cancelled",
            Fail::Unpack | Fail::Copy(_) => "mic.dn.err.install",
        }
    }
}

/// Чи плагін уже в `<InstallPath>\VSTPlugins\Opti\`.
pub fn installed() -> bool {
    apo::install_dir().is_some_and(|dir| fxdevices::plugin_dir(&dir).join(PLUGIN_FILE).is_file())
}

/// Завантажує, перевіряє й установлює плагін. Блокує (до кількох хвилин), тож — із фонового потоку.
pub fn install() -> Result<(), Fail> {
    // Ім'я з випадковим хвостом і лише нова тека: чужа тека з передбаченим ім'ям не підійде.
    let temp = std::env::temp_dir().join(format!("opti-rnnoise-{}-{}", std::process::id(), random_suffix()));
    let result = match std::fs::create_dir(&temp) {
        Ok(()) => {
            let result = install_via(&temp);
            let _ = std::fs::remove_dir_all(&temp);
            result
        }
        Err(e) => Err(Fail::Copy(e.to_string())),
    };
    if let Err(fail) = &result {
        state::log(&format!("denoise: plugin not installed: {fail:?}"));
    }
    result
}

/// Кроки `install` у тимчасовій теці `temp` (її прибирає викликач).
fn install_via(temp: &Path) -> Result<(), Fail> {
    let (zip, unpacked) = (temp.join(ZIP_NAME), temp.join(UNPACKED));
    std::fs::create_dir(&unpacked).map_err(|e| Fail::Copy(e.to_string()))?;
    tool("curl.exe", &curl_args(), temp).ok_or(Fail::Download)?;
    // Чужий архів не розпаковується зовсім.
    if !zip_matches(&zip, SHA256) {
        return Err(Fail::Hash);
    }
    tool("tar.exe", &tar_args(), temp).ok_or(Fail::Unpack)?;
    let dll = verify_and_pick(&zip, &unpacked, SHA256)?;
    // Копія в теці даних — джерело для виконавця з правами (він бере файли лише звідти).
    let plugins = state::data_dir().join("plugins");
    write_verified(&dll, &plugins, DLL_SHA256)?;
    let staged = plugins.join(PLUGIN_FILE);
    let target =
        fxdevices::plugin_dir(&apo::install_dir().ok_or_else(|| Fail::Copy("Equalizer APO не знайдено".into()))?);
    if writable(&target) {
        return write_verified(&staged, &target, DLL_SHA256);
    }
    let outcome = fxdevices::run(fxdevices::Task::InstallPlugin { from: staged });
    if outcome.cancelled {
        Err(Fail::Cancelled)
    } else if outcome.errors.is_empty() && !outcome.done.is_empty() {
        Ok(())
    } else {
        Err(Fail::Copy(format!("помічник: {:?}", outcome.errors)))
    }
}

/// Аргументи `curl.exe`: завантажити архів у [`ZIP_NAME`] робочої теки.
fn curl_args() -> Vec<&'static str> {
    // Повільне, але живе завантаження не обривається; застрягле (менше 10 КБ/с 30 с) — так.
    let stall = ["--connect-timeout", "15", "--speed-limit", "10000", "--speed-time", "30"];
    let fixed = ["-L", "--fail", "--silent", "--show-error"];
    fixed.into_iter().chain(stall).chain(["-o", ZIP_NAME, URL]).collect()
}

/// Аргументи `tar.exe`: розпакувати [`ZIP_NAME`] у [`UNPACKED`] робочої теки.
fn tar_args() -> [&'static str; 4] {
    ["-xf", ZIP_NAME, "-C", UNPACKED]
}

/// Запускає програму з System32 без вікна консолі в теці `dir`; `Some` — завершилась із кодом 0.
pub(crate) fn tool(name: &str, args: &[&str], dir: &Path) -> Option<()> {
    // Повний шлях: інакше Windows спершу шукала б програму в теці Opti.exe (і в робочій теці).
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let (code, text) = tweaksys::run_limited_in(&format!(r"{root}\System32\{name}"), args, Some(dir), TOOL_TIMEOUT);
    if code != 0 {
        state::log(&format!("tool: {name} exited with {code}: {}", text.trim()));
    }
    (code == 0).then_some(())
}

/// Чи SHA-256 файлу — `expected`.
fn zip_matches(zip: &Path, expected: &str) -> bool {
    hash::sha256_file(zip).is_some_and(|digest| hash::hex(&digest).eq_ignore_ascii_case(expected))
}

/// Звіряє архів із хешем і повертає DLL плагіна в розпакованій теці. DLL, що за посиланням
/// веде за межі `unpacked`, — так само, як її відсутність.
pub(crate) fn verify_and_pick(zip: &Path, unpacked: &Path, expected: &str) -> Result<PathBuf, Fail> {
    if !zip_matches(zip, expected) {
        return Err(Fail::Hash);
    }
    let root = unpacked.canonicalize().map_err(|_| Fail::Unpack)?;
    let dll = unpacked.join(DLL_IN_ZIP).canonicalize().map_err(|_| Fail::Missing)?;
    if !dll.starts_with(&root) || !dll.is_file() {
        return Err(Fail::Missing);
    }
    Ok(dll)
}

/// Читає DLL один раз, звіряє SHA-256 її байтів з `expected` і пише саме ці байти
/// в `target_dir\PLUGIN_FILE` (тека створюється). Перевіряються й пишуться ті самі байти
/// в пам'яті: файл, підмінений між перевіркою й записом, у теку не потрапить. Ім'я файлу —
/// завжди [`PLUGIN_FILE`], хоч як зветься джерело: виконавець із правами бере джерело із запиту.
///
/// `target_dir` чи тека над нею — посилання: відмова, нічого не створюється й не пишеться.
/// Запис — у новий тимчасовий файл поруч і перейменування поверх старого: перерваний запис
/// не лишає зіпсованої DLL, а посилання на місці файлу просто замінюється.
pub(crate) fn write_verified(source: &Path, target_dir: &Path, expected: &str) -> Result<(), Fail> {
    let bytes = std::fs::read(source).map_err(|_| Fail::Missing)?;
    if !hash::sha256(&bytes).is_some_and(|digest| hash::hex(&digest).eq_ignore_ascii_case(expected)) {
        return Err(Fail::Hash);
    }
    let linked = || target_dir.ancestors().take(2).any(tweakstate::is_reparse_point);
    if linked() {
        return Err(Fail::Copy(format!("{target_dir:?} — посилання, а не тека")));
    }
    std::fs::create_dir_all(target_dir).map_err(|e| Fail::Copy(e.to_string()))?;
    // Ще раз — на випадок, якщо посилання підставили, поки тека створювалась.
    if linked() {
        return Err(Fail::Copy(format!("{target_dir:?} — посилання, а не тека")));
    }
    let temp = target_dir.join(format!(".{PLUGIN_FILE}.{}.tmp", random_suffix()));
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .and_then(|mut file| std::io::Write::write_all(&mut file, &bytes).and_then(|()| file.sync_all()))
        .and_then(|()| std::fs::rename(&temp, target_dir.join(PLUGIN_FILE)));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&temp);
        return Err(Fail::Copy(e.to_string()));
    }
    Ok(())
}

/// Непередбачуваний хвіст імені: ключі `RandomState` std бере з генератора випадкових чисел ОС.
pub(crate) fn random_suffix() -> String {
    use std::hash::{BuildHasher, Hasher};
    format!("{:016x}", std::collections::hash_map::RandomState::new().build_hasher().finish())
}

/// Чи можна писати в теку (її буде створено): пробний файл створюється й одразу видаляється.
fn writable(dir: &Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(format!(".opti-probe-{}", std::process::id()));
    let ok = std::fs::OpenOptions::new().write(true).create_new(true).open(&probe).is_ok();
    if ok {
        let _ = std::fs::remove_file(&probe);
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tweakstate::tests::TempDir;
    use opti_core::i18n;

    #[test]
    fn failures_have_short_texts_without_details() {
        let expected = [
            (Fail::Download, "mic.dn.err.download"),
            (Fail::Hash, "mic.dn.err.check"),
            (Fail::Missing, "mic.dn.err.check"),
            (Fail::Cancelled, "mic.dn.err.cancelled"),
            (Fail::Unpack, "mic.dn.err.install"),
            (Fail::Copy(r"C:\secret\path: access denied".into()), "mic.dn.err.install"),
        ];
        for (fail, key) in expected {
            assert_eq!(fail.message_key(), key, "{fail:?}");
            let text = i18n::t(key);
            assert_ne!(text, key, "немає перекладу");
            assert!(!text.contains("secret"), "подробиці — лише в журнал");
        }
    }

    /// Підставний архів і розпакована тека з «DLL» на місці [`DLL_IN_ZIP`].
    fn fake(temp: &TempDir) -> (PathBuf, PathBuf) {
        let zip = temp.0.join("win-rnnoise.zip");
        std::fs::write(&zip, b"PK fake archive").expect("архів");
        let unpacked = temp.folder("unpacked");
        let dll = unpacked.join(DLL_IN_ZIP);
        std::fs::create_dir_all(dll.parent().expect("тека DLL")).expect("тека DLL");
        std::fs::write(&dll, b"MZ fake plugin").expect("DLL");
        (zip, unpacked)
    }

    #[test]
    fn wrong_hash_is_rejected_and_nothing_is_copied() {
        let temp = TempDir::new("denoise-hash");
        let (zip, unpacked) = fake(&temp);
        assert_eq!(verify_and_pick(&zip, &unpacked, SHA256), Err(Fail::Hash));
        // Справжній хеш підставного архіву — DLL знайдено.
        let right = hash::hex(&hash::sha256(b"PK fake archive").expect("хеш"));
        let dll = verify_and_pick(&zip, &unpacked, &right).expect("DLL");
        assert_eq!(dll, unpacked.join(DLL_IN_ZIP).canonicalize().expect("справжній шлях"));

        // DLL з чужим хешем не пишеться, і тека для неї не створюється.
        let target = temp.0.join("target");
        assert_eq!(write_verified(&dll, &target, DLL_SHA256), Err(Fail::Hash));
        assert!(!target.exists(), "нічого не скопійовано");
        let right = hash::hex(&hash::sha256(b"MZ fake plugin").expect("хеш"));
        assert_eq!(write_verified(&dll, &target, &right), Ok(()));
        assert_eq!(std::fs::read(target.join(PLUGIN_FILE)).expect("копія"), b"MZ fake plugin");
    }

    #[test]
    fn dll_missing_or_outside_the_unpacked_folder_is_refused() {
        let temp = TempDir::new("denoise-pick");
        let (zip, unpacked) = fake(&temp);
        let right = hash::hex(&hash::sha256(b"PK fake archive").expect("хеш"));
        // Тека з DLL — з'єднання з текою поза `unpacked`, де лежить DLL з тим самим ім'ям.
        let vst = unpacked.join(DLL_IN_ZIP).parent().expect("тека DLL").to_path_buf();
        std::fs::remove_dir_all(&vst).expect("тека DLL");
        let outside = temp.folder("outside");
        std::fs::write(outside.join(PLUGIN_FILE), b"MZ").expect("чужа DLL");
        let rel = vst.strip_prefix(&temp.0).expect("відносний шлях").to_string_lossy().into_owned();
        temp.junction(&rel, &outside);
        assert_eq!(verify_and_pick(&zip, &unpacked, &right), Err(Fail::Missing));
        // DLL немає зовсім.
        std::fs::remove_file(outside.join(PLUGIN_FILE)).expect("чужа DLL");
        assert_eq!(verify_and_pick(&zip, &unpacked, &right), Err(Fail::Missing));
    }

    /// Імена файлів у теці.
    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .expect("тека")
            .filter_map(|entry| entry.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
            .collect();
        names.sort();
        names
    }

    #[test]
    fn plugin_is_always_written_as_plugin_file() {
        let temp = TempDir::new("denoise-name");
        // Справжні байти під чужим ім'ям: у теці з'являється лише `PLUGIN_FILE`.
        let source = temp.0.join("evil.dll");
        std::fs::write(&source, b"MZ fake plugin").expect("джерело");
        let right = hash::hex(&hash::sha256(b"MZ fake plugin").expect("хеш"));
        let target = temp.0.join("target");
        assert_eq!(write_verified(&source, &target, &right), Ok(()));
        assert_eq!(names(&target), [PLUGIN_FILE]);
        // Заміна наявного файлу — без тимчасових файлів поруч.
        std::fs::write(&source, b"MZ newer").expect("джерело");
        let newer = hash::hex(&hash::sha256(b"MZ newer").expect("хеш"));
        assert_eq!(write_verified(&source, &target, &newer), Ok(()));
        assert_eq!(std::fs::read(target.join(PLUGIN_FILE)).expect("копія"), b"MZ newer");
        assert_eq!(names(&target), [PLUGIN_FILE]);
        // Запис не вдався (на місці файлу — тека): тимчасовий файл прибрано.
        let blocked = temp.0.join("blocked");
        std::fs::create_dir_all(blocked.join(PLUGIN_FILE)).expect("тека замість файлу");
        assert!(matches!(write_verified(&source, &blocked, &newer), Err(Fail::Copy(_))));
        assert_eq!(names(&blocked), [PLUGIN_FILE]);
    }

    #[test]
    fn link_in_the_target_path_is_refused() {
        let temp = TempDir::new("denoise-link");
        let source = temp.0.join("source.dll");
        std::fs::write(&source, b"MZ fake plugin").expect("джерело");
        let right = hash::hex(&hash::sha256(b"MZ fake plugin").expect("хеш"));
        let elsewhere = temp.folder("elsewhere");
        // З'єднання замість `VSTPlugins\Opti` і замість `VSTPlugins`.
        let opti = temp.junction(r"a\VSTPlugins\Opti", &elsewhere);
        temp.junction(r"b\VSTPlugins", &elsewhere);
        for target in [opti, temp.0.join(r"b\VSTPlugins\Opti")] {
            assert!(matches!(write_verified(&source, &target, &right), Err(Fail::Copy(_))), "{target:?}");
        }
        assert!(names(&elsewhere).is_empty(), "крізь посилання нічого не записано: {:?}", names(&elsewhere));
    }

    #[test]
    fn tools_get_only_relative_ascii_names() {
        // `curl.exe` і `tar.exe` працюють у тимчасовій теці: кирилиця в `%TEMP%` до них не доходить.
        for arg in curl_args().into_iter().chain(tar_args()) {
            assert!(arg.is_ascii(), "{arg}");
            assert!(arg == URL || !(arg.contains('\\') || arg.contains('/') || arg.contains(':')), "{arg}");
        }
        let curl = curl_args();
        let out = curl.iter().position(|a| *a == "-o").expect("-o");
        assert_eq!((curl[out + 1], curl.last().copied()), (ZIP_NAME, Some(URL)));
        assert_eq!(tar_args(), ["-xf", ZIP_NAME, "-C", UNPACKED]);
    }

    #[test]
    fn dll_in_zip_has_the_plugin_name() {
        assert_eq!(Path::new(DLL_IN_ZIP).file_name().and_then(|n| n.to_str()), Some(PLUGIN_FILE));
    }
}
