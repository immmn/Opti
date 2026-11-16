//! Пошук встановленого Equalizer APO.

use crate::system::read_hklm_string;
use std::path::PathBuf;

pub const DOWNLOAD_URL: &str = "https://sourceforge.net/projects/equalizerapo/";

/// Змінна середовища для розробки й тестів: тека, яку вважати текою `config`.
pub const OVERRIDE_ENV: &str = "OPTI_APO_DIR";

/// Тека встановлення Equalizer APO (`InstallPath`; у ній `VSTPlugins`, `DeviceSelector.exe`).
/// З [`OVERRIDE_ENV`] — батьківська тека підставної `config`. `None` — теки немає.
pub fn install_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(OVERRIDE_ENV).map(PathBuf::from) {
        return dir.parent().filter(|parent| parent.is_dir()).map(PathBuf::from);
    }
    registered_install_dir()
}

/// Тека встановлення лише з реєстру (`HKLM\SOFTWARE\EqualizerAPO\InstallPath`), без
/// [`OVERRIDE_ENV`] — для виконавця з правами адміністратора, якому змінні середовища не указ.
pub fn registered_install_dir() -> Option<PathBuf> {
    [false, true]
        .into_iter()
        .filter_map(|view32| read_hklm_string(r"SOFTWARE\EqualizerAPO", "InstallPath", view32))
        .map(PathBuf::from)
        .find(|dir| dir.is_dir())
}

/// Тека `config` Equalizer APO або `None`, якщо його не встановлено.
pub fn locate() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(OVERRIDE_ENV).map(PathBuf::from) {
        return dir.is_dir().then_some(dir);
    }
    for view32 in [false, true] {
        if let Some(dir) = read_hklm_string(r"SOFTWARE\EqualizerAPO", "ConfigPath", view32).map(PathBuf::from) {
            if dir.is_dir() {
                return Some(dir);
            }
        }
        if let Some(dir) = read_hklm_string(r"SOFTWARE\EqualizerAPO", "InstallPath", view32) {
            let dir = PathBuf::from(dir).join("config");
            if dir.is_dir() {
                return Some(dir);
            }
        }
    }
    // ProgramW6432 — справжній Program Files навіть для 32-бітної збірки Opti.
    ["ProgramW6432", "ProgramFiles"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|root| PathBuf::from(root).join("EqualizerAPO").join("config"))
        .find(|dir| dir.is_dir())
}
