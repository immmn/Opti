//! Виправлення Wi-Fi у системі: енергозбереження бездротового адаптера в схемах живлення,
//! `PnPCapabilities` адаптера («Дозволити вимикати пристрій») і перезапуск адаптера.
//!
//! Читати може будь-хто; записують і перезапускають лише в процесі з правами
//! (`Opti.exe --net-elevated`), решта Opti цих функцій запису не викликає.

use crate::power::{self, parse_guid};
use crate::reg::{self, Hive};
use crate::wide;
use std::ptr::null_mut;
use std::time::Duration;
use windows_sys::core::GUID;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Disable_DevNode, CM_Enable_DevNode, CM_Locate_DevNodeW, CM_MapCrToWin32Err, CM_DISABLE_UI_NOT_OK,
    CM_LOCATE_DEVNODE_NORMAL, CR_SUCCESS,
};
use windows_sys::Win32::System::Power::{
    PowerReadACValueIndex, PowerReadDCValueIndex, PowerWriteACValueIndex, PowerWriteDCValueIndex,
};
use windows_sys::Win32::System::Registry::REG_DWORD;

/// Підгрупа «Параметри бездротового адаптера».
const SUBGROUP: &str = "19cbb8fa-5279-450e-9fac-8a3d5fedd0c1";
/// Параметр «Режим енергозбереження»; 0 — «Максимальна продуктивність».
const SETTING: &str = "12bbebe6-58d6-4636-95bb-3217ef867c1a";
/// Ключ класу мережевих адаптерів; під ним `0000`, `0001`, … — по ключу на адаптер.
const CLASS: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e972-e325-11ce-bfc1-08002be10318}";
const PNP_VALUE: &str = "PnPCapabilities";
/// Коди помилок Windows.
const ERROR_GEN_FAILURE: u32 = 31;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_NOT_FOUND: u32 = 1168;

/// Значення параметра енергозбереження в одній схемі.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemeValue {
    /// GUID схеми, як у [`power::format_guid`].
    pub scheme: String,
    /// Від мережі.
    pub ac: u32,
    /// Від батареї.
    pub dc: u32,
}

/// Енергозбереження бездротового адаптера в кожній схемі, де його вдалося прочитати.
pub fn power_values() -> Vec<SchemeValue> {
    let Some((subgroup, setting)) = setting_guids() else { return Vec::new() };
    let mut out = Vec::new();
    for (scheme, _) in power::schemes() {
        let Some(g) = parse_guid(&scheme) else { continue };
        let (mut ac, mut dc) = (0u32, 0u32);
        // SAFETY: GUID-и локальні й живі на час виклику; результат — у локальні змінні.
        let read = unsafe {
            PowerReadACValueIndex(null_mut(), &g, &subgroup, &setting, &mut ac) == 0
                && PowerReadDCValueIndex(null_mut(), &g, &subgroup, &setting, &mut dc) == 0
        };
        if read {
            out.push(SchemeValue { scheme, ac, dc });
        }
    }
    out
}

/// Записати значення в схеми й застосувати до активної. Помилка однієї схеми не зупиняє інші;
/// `Err` — код першої помилки.
pub fn set_power(values: &[SchemeValue]) -> Result<(), u32> {
    let (subgroup, setting) = setting_guids().ok_or(ERROR_INVALID_PARAMETER)?;
    let mut first_error = None;
    for value in values {
        let code = match parse_guid(&value.scheme) {
            // SAFETY: GUID-и локальні й живі на час виклику.
            Some(g) => unsafe {
                match PowerWriteACValueIndex(null_mut(), &g, &subgroup, &setting, value.ac) {
                    0 => PowerWriteDCValueIndex(null_mut(), &g, &subgroup, &setting, value.dc),
                    code => code,
                }
            },
            None => ERROR_INVALID_PARAMETER,
        };
        if code != 0 {
            first_error.get_or_insert(code);
        }
    }
    // Записане в активну схему діє лише після її повторної активації.
    if let Some(active) = power::active() {
        if values.iter().any(|v| v.scheme == active) && !power::set_active(&active) {
            first_error.get_or_insert(ERROR_GEN_FAILURE);
        }
    }
    first_error.map_or(Ok(()), Err)
}

/// `PnPCapabilities` адаптера: зовнішній `None` — ключа адаптера не знайдено,
/// внутрішній — значення немає.
pub fn pnp(guid: &str) -> Option<Option<u32>> {
    let path = class_key(guid)?;
    let key = reg::open(Hive::LocalMachine, &path, false)?;
    Some(key.dword(PNP_VALUE))
}

/// Записати `PnPCapabilities` (`None` — видалити значення).
pub fn set_pnp(guid: &str, value: Option<u32>) -> Result<(), u32> {
    let path = class_key(guid).ok_or(ERROR_NOT_FOUND)?;
    match value {
        Some(v) => reg::set_value(Hive::LocalMachine, &path, PNP_VALUE, REG_DWORD, &v.to_le_bytes()),
        None => reg::delete_value(Hive::LocalMachine, &path, PNP_VALUE),
    }
}

/// Вимкнути й знову ввімкнути адаптер, щоб він перечитав `PnPCapabilities`.
pub fn restart_adapter(guid: &str) -> Result<(), u32> {
    // Вимкнений адаптер — це Wi-Fi без зв'язку, тож увімкнути пробуємо кілька разів.
    const ENABLE_TRIES: u32 = 3;
    let path = class_key(guid).ok_or(ERROR_NOT_FOUND)?;
    let id = reg::open(Hive::LocalMachine, &path, false)
        .and_then(|key| key.string("DeviceInstanceID"))
        .ok_or(ERROR_NOT_FOUND)?;
    let id = wide(&id);
    let mut node = 0u32;
    // SAFETY: рядок з нулем живий на час виклику; номер вузла — у локальну змінну.
    let found = unsafe { CM_Locate_DevNodeW(&mut node, id.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) };
    if found != CR_SUCCESS {
        return Err(cr_error(found));
    }
    // Без CM_DISABLE_PERSIST: якщо ввімкнути не вдасться, адаптер повернеться після перезавантаження.
    // SAFETY: вузол щойно знайдено; виклик лише з номером і прапорцями.
    let disabled = unsafe { CM_Disable_DevNode(node, CM_DISABLE_UI_NOT_OK) };
    if disabled != CR_SUCCESS {
        return Err(cr_error(disabled));
    }
    let mut enabled = CR_SUCCESS;
    for attempt in 0..ENABLE_TRIES {
        if attempt > 0 {
            std::thread::sleep(Duration::from_secs(1));
        }
        // SAFETY: той самий вузол; виклик лише з номером і прапорцями.
        enabled = unsafe { CM_Enable_DevNode(node, 0) };
        if enabled == CR_SUCCESS {
            return Ok(());
        }
    }
    Err(cr_error(enabled))
}

/// GUID-и підгрупи й параметра енергозбереження.
fn setting_guids() -> Option<(GUID, GUID)> {
    Some((parse_guid(SUBGROUP)?, parse_guid(SETTING)?))
}

/// Ключ класу адаптера (`…\Class\{…}\NNNN`), де `NetCfgInstanceId` — цей GUID.
fn class_key(guid: &str) -> Option<String> {
    let class = reg::open(Hive::LocalMachine, CLASS, false)?;
    class.subkeys().into_iter().find_map(|name| {
        let path = format!("{CLASS}\\{name}");
        // Деякі підключі (`Properties`) закриті навіть для читання — їх пропускаємо.
        let id = reg::open(Hive::LocalMachine, &path, false)?.string("NetCfgInstanceId")?;
        id.eq_ignore_ascii_case(guid).then_some(path)
    })
}

/// Код CONFIGRET → код помилки Windows.
fn cr_error(code: u32) -> u32 {
    // SAFETY: лише перетворення чисел.
    unsafe { CM_MapCrToWin32Err(code, ERROR_GEN_FAILURE) }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Лише читання: жоден тест не пише схеми, реєстр і не перезапускає адаптер.

    #[test]
    fn power_values_cover_active_scheme() {
        let Some(active) = power::active() else { return };
        let values = power_values();
        assert!(!values.is_empty());
        assert!(values.iter().any(|v| v.scheme == active), "{active} у {values:?}");
    }

    #[test]
    fn unknown_adapter_has_no_class_key() {
        assert_eq!(pnp("{00000000-0000-0000-0000-000000000000}"), None);
        assert_eq!(pnp("не GUID"), None);
    }

    #[test]
    fn every_adapter_with_a_class_key_is_found() {
        // На ПК без мережевих адаптерів перевіряти нічого — тест не залежить від заліза.
        for adapter in crate::netinfo::adapters() {
            if let Some(path) = class_key(&adapter.guid) {
                assert!(path.starts_with(CLASS), "{path}");
                assert!(pnp(&adapter.guid).is_some(), "{}", adapter.guid);
            }
        }
    }
}
