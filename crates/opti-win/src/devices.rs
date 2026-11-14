//! Пристрої виводу звуку: який грає зараз і які взагалі є.
//!
//! Список береться з реєстру (`MMDevices\Audio\Render`), а які з пристроїв мають Equalizer APO —
//! з його ключа `Child APOs`. «Що грає зараз» запитується в системи разово, у момент дії:
//! два рукописні vtable (`IMMDeviceEnumerator`, `IMMDevice`) на наявному `windows-sys`,
//! без нових залежностей. Запит коштує близько 0,3 МБ і не росте (замір — у
//! `docs/sound-per-device-plan.md`).

use crate::reg::{self, Hive, Value};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::core::GUID;
use windows_sys::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
};

/// Змінна середовища для розробки й тестів: ідентифікатор пристрою, що «грає»
/// (порожня — «невідомо»). Без неї питаємо систему.
pub const PLAYING_ENV: &str = "OPTI_PLAYING_DEVICE";

const RENDER: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render";
const CHILD_APOS: &str = r"SOFTWARE\EqualizerAPO\Child APOs";
/// Початок ідентифікатора кінцевої точки виводу (`{0.0.1…}` — запис).
const ENDPOINT_PREFIX: &str = "{0.0.0.00000000}.";
/// Значення в `Properties`: опис («Динаміки») і назва адаптера («Realtek(R) Audio»).
const PROP_DESCRIPTION: &str = "{a45c254e-df1c-4efd-8020-67d146a850e0},2";
const PROP_ADAPTER: &str = "{b3f8fa53-0004-438e-9003-51a46e139bfc},6";

/// Пристрій виводу.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// Ідентифікатор кінцевої точки: `{0.0.0.00000000}.{guid}`.
    pub id: String,
    pub name: String,
    /// На пристрої встановлено Equalizer APO — лише на такий можна закріпити пресет.
    pub apo: bool,
}

/// Усі підключені пристрої виводу, упорядковані за назвою. Без реєстру — порожньо.
pub fn list() -> Vec<Device> {
    endpoints(true)
}

/// Ідентифікатори всіх пристроїв виводу з Equalizer APO, зокрема вимкнених і від'єднаних:
/// загальна секція конфігу має діяти й на пристрій, який підключать пізніше.
pub fn apo_ids_all() -> Vec<String> {
    apo_ids(&endpoints(false))
}

/// Пристрої виводу; `active_only` — лише ті, що зараз доступні.
fn endpoints(active_only: bool) -> Vec<Device> {
    let Some(render) = reg::open(Hive::LocalMachine, RENDER, false) else { return Vec::new() };
    let with_apo: Vec<String> = reg::open(Hive::LocalMachine, CHILD_APOS, false)
        .map(|key| key.subkeys())
        .unwrap_or_default()
        .iter()
        .map(|guid| guid.to_ascii_lowercase())
        .collect();
    let mut devices: Vec<Device> = render
        .subkeys()
        .into_iter()
        .filter_map(|guid| {
            let key = reg::open(Hive::LocalMachine, &format!(r"{RENDER}\{guid}"), false)?;
            if active_only && !is_active(key.dword("DeviceState")?) {
                return None;
            }
            let props = reg::open(Hive::LocalMachine, &format!(r"{RENDER}\{guid}\Properties"), false)?;
            let text = |name: &str| match props.values().into_iter().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
                Some((_, Value::Str(s))) => Some(s),
                _ => None,
            };
            Some(Device {
                id: endpoint_id(&guid),
                name: display_name(text(PROP_DESCRIPTION).as_deref(), text(PROP_ADAPTER).as_deref()),
                apo: with_apo.contains(&guid.to_ascii_lowercase()),
            })
        })
        .collect();
    devices.sort_by_key(|d| d.name.to_lowercase());
    devices
}

/// Ідентифікатори пристроїв, що мають Equalizer APO: на них діє загальний пресет.
pub fn apo_ids(devices: &[Device]) -> Vec<String> {
    devices.iter().filter(|d| d.apo).map(|d| d.id.clone()).collect()
}

/// Пристрій виводу за замовчуванням — той, що зараз грає. `None` — не вдалося дізнатись.
pub fn playing() -> Option<String> {
    if let Some(forced) = std::env::var_os(PLAYING_ENV) {
        let forced = forced.to_string_lossy().trim().to_string();
        return (!forced.is_empty()).then_some(forced);
    }
    default_render_id()
}

/// `{guid}` з реєстру → повний ідентифікатор кінцевої точки.
fn endpoint_id(guid: &str) -> String {
    format!("{ENDPOINT_PREFIX}{guid}")
}

/// Опис і назва адаптера → «Динаміки (Realtek(R) Audio)», як показує Windows.
fn display_name(description: Option<&str>, adapter: Option<&str>) -> String {
    match (description.map(str::trim).filter(|s| !s.is_empty()), adapter.map(str::trim).filter(|s| !s.is_empty())) {
        (Some(d), Some(a)) => format!("{d} ({a})"),
        (Some(d), None) => d.to_string(),
        (None, Some(a)) => a.to_string(),
        (None, None) => String::new(),
    }
}

/// `DeviceState`: молодші чотири біти — стан (1 — працює, 2 — вимкнено, 4 — немає, 8 — від'єднано);
/// старші біти Windows використовує для власних прапорців.
fn is_active(state: u32) -> bool {
    state & 0xF == 1
}

// ------------------------------------------------------------------ COM

const CLSID_MM_DEVICE_ENUMERATOR: GUID = GUID::from_u128(0xBCDE0395_E52F_467C_8E3D_C4579291692E);
const IID_IMM_DEVICE_ENUMERATOR: GUID = GUID::from_u128(0xA95664D2_9614_4F35_A746_DE8DB63617E6);
/// `eRender`, `eConsole`.
const E_RENDER: i32 = 0;
const E_CONSOLE: i32 = 0;
/// Двічі викликати `CoInitializeEx` з іншою моделлю в потоці — не помилка програми.
const RPC_E_CHANGED_MODE: i32 = 0x8001_0106_u32 as i32;

#[repr(C)]
struct Unknown {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

/// `IMMDeviceEnumerator`: IUnknown (3) + `EnumAudioEndpoints` (3) + `GetDefaultAudioEndpoint` (4).
#[repr(C)]
struct EnumeratorVtbl {
    base: Unknown,
    enum_audio_endpoints: usize,
    get_default_audio_endpoint: unsafe extern "system" fn(*mut c_void, i32, i32, *mut *mut c_void) -> i32,
}

/// `IMMDevice`: IUnknown (3) + `Activate` (3) + `OpenPropertyStore` (4) + `GetId` (5).
#[repr(C)]
struct DeviceVtbl {
    base: Unknown,
    activate: usize,
    open_property_store: usize,
    get_id: unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> i32,
}

fn default_render_id() -> Option<String> {
    // SAFETY: COM-вказівники живуть лише в цій функції; кожен отриманий інтерфейс
    // звільняється рівно раз, а ініціалізація COM — парна з `CoUninitialize`.
    unsafe {
        let hr = CoInitializeEx(null(), COINIT_MULTITHREADED as u32);
        // Потік уже в іншій моделі COM (наприклад, у потоці інтерфейсу) — користуємось нею й не знімаємо.
        let owns_com = hr >= 0;
        if !owns_com && hr != RPC_E_CHANGED_MODE {
            return None;
        }
        let id = query_default();
        if owns_com {
            CoUninitialize();
        }
        id
    }
}

/// # Safety
/// COM має бути ініціалізовано в поточному потоці.
unsafe fn query_default() -> Option<String> {
    // SAFETY: за умовою функції COM ініціалізовано; розкладка vtable збігається з mmdeviceapi.h.
    unsafe {
        let mut enumerator: *mut c_void = null_mut();
        let hr = CoCreateInstance(
            &CLSID_MM_DEVICE_ENUMERATOR,
            null_mut(),
            CLSCTX_ALL,
            &IID_IMM_DEVICE_ENUMERATOR,
            &mut enumerator,
        );
        if hr < 0 || enumerator.is_null() {
            return None;
        }
        let enumerator_vtbl = *(enumerator as *mut *const EnumeratorVtbl);
        let mut device: *mut c_void = null_mut();
        let hr = ((*enumerator_vtbl).get_default_audio_endpoint)(enumerator, E_RENDER, E_CONSOLE, &mut device);
        let mut id = None;
        if hr >= 0 && !device.is_null() {
            let device_vtbl = *(device as *mut *const DeviceVtbl);
            let mut text: *mut u16 = null_mut();
            if ((*device_vtbl).get_id)(device, &mut text) >= 0 && !text.is_null() {
                let len = (0..).take_while(|&i| *text.add(i) != 0).count();
                id = Some(String::from_utf16_lossy(std::slice::from_raw_parts(text, len)));
                CoTaskMemFree(text.cast());
            }
            ((*device_vtbl).base.release)(device);
        }
        ((*enumerator_vtbl).base.release)(enumerator);
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_id_has_the_render_prefix() {
        assert_eq!(
            endpoint_id("{2671aa9f-6aaa-4767-bc2c-a0b124f6a944}"),
            "{0.0.0.00000000}.{2671aa9f-6aaa-4767-bc2c-a0b124f6a944}"
        );
    }

    #[test]
    fn name_joins_description_and_adapter_like_windows_does() {
        assert_eq!(display_name(Some("Динаміки"), Some("Realtek(R) Audio")), "Динаміки (Realtek(R) Audio)");
        assert_eq!(display_name(Some("Динаміки"), None), "Динаміки");
        assert_eq!(display_name(None, Some(" Realtek ")), "Realtek");
        assert_eq!(display_name(Some("  "), None), "");
    }

    #[test]
    fn only_working_devices_are_active_whatever_the_high_flags() {
        assert!(is_active(1));
        assert!(is_active(0x1000_0001)); // так це значення лежить у цього ПК
        assert!(!is_active(2));
        assert!(!is_active(4));
        assert!(!is_active(8));
        assert!(!is_active(0x1000_0004));
    }

    #[test]
    fn apo_ids_keep_only_devices_with_equalizer_apo() {
        let device = |id: &str, apo| Device { id: id.into(), name: id.into(), apo };
        let all = [device("a", true), device("b", false), device("c", true)];
        assert_eq!(apo_ids(&all), ["a", "c"]);
    }

    #[test]
    fn apo_ids_all_contains_every_active_apo_device() {
        let all = apo_ids_all();
        assert!(apo_ids(&list()).iter().all(|id| all.contains(id)));
    }

    #[test]
    fn listed_devices_are_well_formed() {
        // На будь-якому ПК: що б не лежало в реєстрі, ідентифікатори й назви придатні для використання.
        for device in list() {
            assert!(device.id.starts_with(ENDPOINT_PREFIX), "{device:?}");
            assert!(!device.name.is_empty(), "{device:?}");
        }
    }

    #[test]
    fn the_system_names_the_playing_device_in_the_same_form_as_the_registry() {
        // Без звукових пристроїв (сервер збірки) відповіді немає — це не помилка.
        if let Some(id) = default_render_id() {
            assert!(id.starts_with(ENDPOINT_PREFIX), "{id}");
            // Пристрій за замовчуванням є серед підключених.
            let listed = list();
            assert!(listed.is_empty() || listed.iter().any(|d| d.id.eq_ignore_ascii_case(&id)), "{id} не в {listed:?}");
        }
    }

    #[test]
    fn repeated_queries_agree() {
        assert_eq!(default_render_id(), default_render_id());
    }

    #[test]
    fn playing_device_can_be_forced_for_tests() {
        std::env::set_var(PLAYING_ENV, " {0.0.0.00000000}.{abc} ");
        assert_eq!(playing().as_deref(), Some("{0.0.0.00000000}.{abc}"));
        std::env::set_var(PLAYING_ENV, "");
        assert_eq!(playing(), None);
        std::env::remove_var(PLAYING_ENV);
    }
}
