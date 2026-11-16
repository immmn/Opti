//! Плагін шумоприглушення RNNoise (werman/noise-suppression-for-voice, GPL-3.0): завантаження
//! на вимогу й установлення в `<InstallPath>\VSTPlugins\Opti\`.
//!
//! Архів звіряється з SHA-256 у коді ще до розпакування, а DLL — з власним SHA-256 у ту мить,
//! коли її байти пишуться в теку (див. [`write_verified`]).

use crate::{fxdevices, state};
use opti_core::audio::denoise::PLUGIN_FILE;
use opti_win::{apo, hash, tweaksys};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const URL: &str = "https://github.com/werman/noise-suppression-for-voice/releases/download/v1.10/win-rnnoise.zip";
/// SHA-256 архіву v1.10 (36 МБ), порахований 16.11.2026.
pub const SHA256: &str = "e4dcc186102850f8dcebeb766ad1bf34c24f6280bd614ef84b72dae4783fc517";
/// 64-бітна VST2-DLL стерео в архіві (PE-машина `0x8664`, експорт `VSTPluginMain`).
pub const DLL_IN_ZIP: &str = r"win-rnnoise\vst\rnnoise_stereo.dll";
/// SHA-256 самої DLL — перевіряється щоразу, коли її байти пишуться в теку.
pub const DLL_SHA256: &str = "b2cd23b388bd95cc7a1a3a084b0bd9873992c54f379eed8935e1dc1c3ad07bfe";

/// Скільки можуть працювати `curl.exe` і `tar.exe`, поки їх не вб'ють.
const TOOL_TIMEOUT: Duration = Duration::from_secs(120);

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

/// Чи плагін уже в `<InstallPath>\VSTPlugins\Opti\`.
#[expect(dead_code, reason = "картка шумоприглушення ще не показує стан плагіна")]
pub fn installed() -> bool {
    apo::install_dir().is_some_and(|dir| dir.join(fxdevices::PLUGIN_DIR).join(PLUGIN_FILE).is_file())
}

/// Завантажує, перевіряє й установлює плагін. Блокує (до кількох хвилин), тож — із фонового потоку.
#[expect(dead_code, reason = "кнопка «Завантажити» ще не додана")]
pub fn install() -> Result<(), Fail> {
    let temp = std::env::temp_dir().join(format!("opti-rnnoise-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp);
    let result = install_via(&temp);
    let _ = std::fs::remove_dir_all(&temp);
    if let Err(fail) = &result {
        state::log(&format!("denoise: plugin not installed: {fail:?}"));
    }
    result
}

/// Кроки `install` у тимчасовій теці `temp` (її прибирає викликач).
fn install_via(temp: &Path) -> Result<(), Fail> {
    let (zip, unpacked) = (temp.join("win-rnnoise.zip"), temp.join("unpacked"));
    std::fs::create_dir_all(&unpacked).map_err(|e| Fail::Copy(e.to_string()))?;
    let zip_text = zip.to_string_lossy();
    tool("curl.exe", &["-L", "--fail", "--silent", "--show-error", "-o", &zip_text, URL]).ok_or(Fail::Download)?;
    // Чужий архів не розпаковується зовсім.
    if !zip_matches(&zip, SHA256) {
        return Err(Fail::Hash);
    }
    tool("tar.exe", &["-xf", &zip_text, "-C", &unpacked.to_string_lossy()]).ok_or(Fail::Unpack)?;
    let dll = verify_and_pick(&zip, &unpacked, SHA256)?;
    // Копія в теці даних — джерело для виконавця з правами (він бере файли лише звідти).
    let plugins = state::data_dir().join("plugins");
    write_verified(&dll, &plugins, DLL_SHA256)?;
    let staged = plugins.join(PLUGIN_FILE);
    let target =
        apo::install_dir().ok_or_else(|| Fail::Copy("Equalizer APO не знайдено".into()))?.join(fxdevices::PLUGIN_DIR);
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

/// Запускає програму з System32 без вікна консолі; `Some` — завершилась із кодом 0.
fn tool(name: &str, args: &[&str]) -> Option<()> {
    // Повний шлях: інакше Windows спершу шукала б програму в теці Opti.exe.
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let (code, text) = tweaksys::run_limited(&format!(r"{root}\System32\{name}"), args, TOOL_TIMEOUT);
    if code != 0 {
        state::log(&format!("denoise: {name} exited with {code}: {}", text.trim()));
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
/// в `target_dir` під тим самим ім'ям (тека створюється). Перевіряються й пишуться ті самі
/// байти в пам'яті: файл, підмінений між перевіркою й записом, у теку не потрапить.
pub(crate) fn write_verified(source: &Path, target_dir: &Path, expected: &str) -> Result<(), Fail> {
    let name = source.file_name().ok_or(Fail::Missing)?;
    let bytes = std::fs::read(source).map_err(|_| Fail::Missing)?;
    if !hash::hex(&hash::sha256(&bytes)).eq_ignore_ascii_case(expected) {
        return Err(Fail::Hash);
    }
    std::fs::create_dir_all(target_dir).map_err(|e| Fail::Copy(e.to_string()))?;
    std::fs::write(target_dir.join(name), &bytes).map_err(|e| Fail::Copy(e.to_string()))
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
        let right = hash::hex(&hash::sha256(b"PK fake archive"));
        let dll = verify_and_pick(&zip, &unpacked, &right).expect("DLL");
        assert_eq!(dll, unpacked.join(DLL_IN_ZIP).canonicalize().expect("справжній шлях"));

        // DLL з чужим хешем не пишеться, і тека для неї не створюється.
        let target = temp.0.join("target");
        assert_eq!(write_verified(&dll, &target, DLL_SHA256), Err(Fail::Hash));
        assert!(!target.exists(), "нічого не скопійовано");
        let right = hash::hex(&hash::sha256(b"MZ fake plugin"));
        assert_eq!(write_verified(&dll, &target, &right), Ok(()));
        assert_eq!(std::fs::read(target.join(PLUGIN_FILE)).expect("копія"), b"MZ fake plugin");
    }

    #[test]
    fn dll_missing_or_outside_the_unpacked_folder_is_refused() {
        let temp = TempDir::new("denoise-pick");
        let (zip, unpacked) = fake(&temp);
        let right = hash::hex(&hash::sha256(b"PK fake archive"));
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

    #[test]
    fn dll_in_zip_has_the_plugin_name() {
        assert_eq!(Path::new(DLL_IN_ZIP).file_name().and_then(|n| n.to_str()), Some(PLUGIN_FILE));
    }
}
