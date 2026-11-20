//! Wi-Fi через wlanapi і події WLAN AutoConfig (8001/8003) з журналу.
//! Стан читається наживо при кожному виклику.
//!
//! З Windows 11 24H2 без дозволу на розташування `WlanQueryInterface(current_connection)`,
//! `WlanGetNetworkBssList`, `WlanGetAvailableNetworkList` і `WlanScan` відповідають
//! `ERROR_ACCESS_DENIED`, а з дозволом — світять значок розташування. Тож сторож, що опитує
//! кожні 2 с, бере лише [`interface`] (без цих викликів); [`current`] і [`visible`] — для вкладки,
//! поки її видно.

use std::ffi::c_void;
use std::panic::AssertUnwindSafe;
use std::ptr::{null, null_mut};
use std::sync::{Mutex, PoisonError};
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::NetworkManagement::WiFi::{
    dot11_BSS_type_any, dot11_BSS_type_infrastructure, dot11_radio_state_on, wlan_connection_mode_profile,
    wlan_interface_state_connected, wlan_intf_opcode_channel_number, wlan_intf_opcode_current_connection,
    wlan_intf_opcode_radio_state, WlanCloseHandle, WlanConnect, WlanEnumInterfaces, WlanFreeMemory,
    WlanGetNetworkBssList, WlanGetProfile, WlanGetProfileList, WlanOpenHandle, WlanQueryInterface, WlanSetProfile,
    DOT11_SSID, WLAN_BSS_ENTRY, WLAN_BSS_LIST, WLAN_CONNECTION_ATTRIBUTES, WLAN_CONNECTION_PARAMETERS,
    WLAN_INTERFACE_INFO_LIST, WLAN_INTF_OPCODE, WLAN_PROFILE_INFO_LIST, WLAN_PROFILE_USER, WLAN_RADIO_STATE,
};
use windows_sys::Win32::System::EventLog::{
    EvtClose, EvtNext, EvtQuery, EvtQueryChannelPath, EvtQueryReverseDirection, EvtRender, EvtRenderEventXml,
    EvtSubscribe, EvtSubscribeActionDeliver, EvtSubscribeToFutureEvents, EVT_HANDLE, EVT_SUBSCRIBE_NOTIFY_ACTION,
};

const CHANNEL: &str = "Microsoft-Windows-WLAN-AutoConfig/Operational";
const QUERY: &str = "*[System[(EventID=8001 or EventID=8003)]]";
const CONNECTED_QUERY: &str = "*[System[(EventID=8001)]]";
/// Скільки останніх подій 8001 переглянути, шукаючи свій інтерфейс.
const CONNECTED_SCAN: usize = 64;
/// Скільки чекати на кожну подію запиту, мс.
const CONNECTED_WAIT_MS: u32 = 1000;
const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_INVALID_DATA: u32 = 13;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INVALID_STATE: u32 = 5023;

/// Перший Wi-Fi-інтерфейс без викликів, що потребують дозволу на розташування.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Iface {
    /// `{XXXXXXXX-…}` великими літерами — як `netinfo::Adapter::guid`.
    pub guid: String,
    pub connected: bool,
    pub radio_on: bool,
}

/// Стан першого Wi-Fi-інтерфейсу.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wifi {
    /// `{XXXXXXXX-…}` великими літерами — як `netinfo::Adapter::guid`.
    pub guid: String,
    pub ssid: String,
    pub profile: String,
    /// Якість сигналу, %.
    pub signal: u32,
    /// Частота поточної точки; 0 — невідома.
    pub mhz: u32,
    pub connected: bool,
    pub radio_on: bool,
    /// Windows не дала подробиць підключення (SSID, сигнал, частоту) — немає дозволу на
    /// розташування. Стан `connected` тоді — з інтерфейсу, і він правдивий.
    pub denied: bool,
}

/// Подробиці поточного підключення (запит, що потребує дозволу на розташування).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Connection {
    ssid: String,
    profile: String,
    signal: u32,
    mhz: u32,
}

/// Видима точка доступу.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bss {
    pub ssid: String,
    pub mhz: u32,
    /// Якість сигналу, %.
    pub signal: u32,
}

/// Збережений профіль Wi-Fi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    /// `<connectionMode>auto` — Windows підключається сама.
    pub auto: bool,
    pub all_users: bool,
}

/// Подія журналу WLAN AutoConfig: 8001 — підключено, 8003 — відключено. `ssid` — порожньо,
/// якщо в події його немає.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Connected { profile: String, ssid: String },
    Disconnected { profile: String, ssid: String, code: u32, reason: String },
}

/// Діапазон у ГГц: 2, 5 або 6.
pub fn band(mhz: u32) -> u8 {
    if mhz >= 5925 {
        6
    } else if mhz >= 4900 {
        5
    } else {
        2
    }
}

// ---- wlanapi ----

/// Дескриптор клієнта wlanapi; закривається в `Drop`.
struct Client(HANDLE);

impl Client {
    fn open() -> Result<Client, u32> {
        let (mut version, mut handle) = (0u32, null_mut());
        // SAFETY: обидва вихідні вказівники — локальні змінні.
        let status = unsafe { WlanOpenHandle(2, null(), &mut version, &mut handle) };
        if status == 0 {
            Ok(Client(handle))
        } else {
            Err(status)
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // SAFETY: дескриптор відкрив WlanOpenHandle, і закривається він лише тут.
        unsafe { WlanCloseHandle(self.0, null()) };
    }
}

/// Пам'ять, яку виділив wlanapi; звільняється `WlanFreeMemory` у `Drop`.
struct WlanMem<T>(*mut T);

impl<T> Drop for WlanMem<T> {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: вказівник дав wlanapi, і звільняється він лише тут.
            unsafe { WlanFreeMemory(self.0.cast()) };
        }
    }
}

/// Елементи списку змінної довжини wlanapi (масив `[T; 1]` у кінці структури).
///
/// # Safety
/// `first` вказує на початок масиву з `count` живих елементів, що живуть довше за результат.
unsafe fn items<'a, T>(first: *const [T; 1], count: u32) -> &'a [T] {
    // SAFETY: за умовою функції за `first` лежать `count` елементів.
    unsafe { std::slice::from_raw_parts(first.cast::<T>(), count as usize) }
}

/// Значення `WlanQueryInterface`; `Err` — код, з яким система його не дала (немає підключення,
/// радіо вимкнене, немає дозволу на розташування).
fn query<T>(client: &Client, guid: &GUID, opcode: WLAN_INTF_OPCODE) -> Result<WlanMem<T>, u32> {
    let (mut size, mut data, mut kind) = (0u32, null_mut(), 0);
    // SAFETY: вихідні вказівники локальні; пам'ять, яку дала система, звільнить WlanMem.
    let status = unsafe { WlanQueryInterface(client.0, guid, opcode, null(), &mut size, &mut data, &mut kind) };
    let data = WlanMem(data.cast::<T>());
    match status {
        0 if !data.0.is_null() && size as usize >= size_of::<T>() => Ok(data),
        0 => Err(ERROR_INVALID_DATA),
        status => Err(status),
    }
}

/// GUID з тексту `{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}` (дужки й регістр — будь-які).
fn parse_guid(text: &str) -> Option<GUID> {
    let bare = text.trim_start_matches('{').trim_end_matches('}');
    let lengths: Vec<usize> = bare.split('-').map(str::len).collect();
    let hex: String = bare.split('-').collect();
    if lengths != [8, 4, 4, 4, 12] || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u128::from_str_radix(&hex, 16).ok().map(GUID::from_u128)
}

fn guid_text(guid: &GUID) -> String {
    let d = guid.data4;
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        guid.data1, guid.data2, guid.data3, d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]
    )
}

fn ssid_text(ssid: &DOT11_SSID) -> String {
    let len = (ssid.uSSIDLength as usize).min(ssid.ucSSID.len());
    String::from_utf8_lossy(&ssid.ucSSID[..len]).into_owned()
}

/// Рядок із масиву UTF-16 до першого нуля.
fn wide_text(text: &[u16]) -> String {
    String::from_utf16_lossy(&text[..text.iter().position(|&c| c == 0).unwrap_or(text.len())])
}

/// Частота за номером каналу — лише коли точки немає в списку BSS (6 ГГц так не розрізнити).
fn channel_mhz(channel: u32) -> u32 {
    match channel {
        14 => 2484,
        1..=13 => 2407 + 5 * channel,
        _ => 5000 + 5 * channel,
    }
}

/// Перший Wi-Fi-інтерфейс (стан і GUID для запитів); `None` — адаптера немає або служба WLAN не працює.
fn first_interface(client: &Client) -> Option<(Iface, GUID)> {
    let mut list = null_mut();
    // SAFETY: вихідний вказівник локальний; список звільнить WlanMem.
    let status = unsafe { WlanEnumInterfaces(client.0, null(), &mut list) };
    let list = WlanMem::<WLAN_INTERFACE_INFO_LIST>(list);
    if status != 0 || list.0.is_null() {
        return None;
    }
    // SAFETY: список живий до кінця функції, у ньому `dwNumberOfItems` елементів.
    let info = unsafe { items(&raw const (*list.0).InterfaceInfo, (*list.0).dwNumberOfItems) }.first()?;
    let (guid, connected) = (info.InterfaceGuid, info.isState == wlan_interface_state_connected);
    let radio_on = query::<WLAN_RADIO_STATE>(client, &guid, wlan_intf_opcode_radio_state).is_ok_and(|radio| {
        // SAFETY: query перевірила, що даних не менше за розмір структури.
        let radio = unsafe { &*radio.0 };
        let phys = (radio.dwNumberOfPhys as usize).min(radio.PhyRadioState.len());
        radio.PhyRadioState[..phys].iter().any(|phy| {
            phy.dot11SoftwareRadioState == dot11_radio_state_on && phy.dot11HardwareRadioState == dot11_radio_state_on
        })
    });
    Some((Iface { guid: guid_text(&guid), connected, radio_on }, guid))
}

/// Перший Wi-Fi-інтерфейс без викликів, що потребують дозволу на розташування (для сторожа);
/// `None` — адаптера немає або служба WLAN не працює.
pub fn interface() -> Option<Iface> {
    first_interface(&Client::open().ok()?).map(|(iface, _)| iface)
}

/// Перший Wi-Fi-інтерфейс із подробицями підключення; `None` — адаптера немає або служба WLAN не
/// працює. Без дозволу на розташування подробиць немає (`denied`). Лише для вкладки, поки її видно.
pub fn current() -> Option<Wifi> {
    let client = Client::open().ok()?;
    let (iface, guid) = first_interface(&client)?;
    let connection =
        query::<WLAN_CONNECTION_ATTRIBUTES>(&client, &guid, wlan_intf_opcode_current_connection).and_then(|data| {
            // SAFETY: query перевірила, що даних не менше за розмір структури.
            let connection = unsafe { &*data.0 };
            if connection.isState != wlan_interface_state_connected {
                return Err(ERROR_INVALID_STATE);
            }
            let association = &connection.wlanAssociationAttributes;
            let mhz = bss_entries(&client, &guid)
                .iter()
                .find(|bss| bss.dot11Bssid == association.dot11Bssid)
                .map(|bss| bss.ulChCenterFrequency / 1000)
                .or_else(|| {
                    // SAFETY: query перевірила, що даних не менше за u32.
                    query::<u32>(&client, &guid, wlan_intf_opcode_channel_number)
                        .ok()
                        .map(|ch| channel_mhz(unsafe { *ch.0 }))
                })
                .unwrap_or(0);
            Ok(Connection {
                ssid: ssid_text(&association.dot11Ssid),
                profile: wide_text(&connection.strProfileName),
                signal: association.wlanSignalQuality.min(100),
                mhz,
            })
        });
    Some(wifi_from(iface, connection))
}

/// Стан інтерфейсу й відповідь на запит підключення → [`Wifi`]. Відмова в доступі — це «немає
/// дозволу на розташування», а не «не підключено»: тоді правду про підключення каже інтерфейс.
fn wifi_from(iface: Iface, connection: Result<Connection, u32>) -> Wifi {
    let Iface { guid, connected, radio_on } = iface;
    let mut wifi = Wifi {
        guid,
        ssid: String::new(),
        profile: String::new(),
        signal: 0,
        mhz: 0,
        connected,
        radio_on,
        denied: false,
    };
    match connection {
        Ok(c) => {
            wifi.connected = true;
            (wifi.ssid, wifi.profile, wifi.signal, wifi.mhz) = (c.ssid, c.profile, c.signal, c.mhz);
        }
        Err(status) => wifi.denied = status == ERROR_ACCESS_DENIED,
    }
    wifi
}

/// GUID-и всіх Wi-Fi-інтерфейсів (`{XXXXXXXX-…}` великими літерами); порожньо — немає або
/// служба WLAN не працює.
pub fn interfaces() -> Vec<String> {
    let Ok(client) = Client::open() else { return Vec::new() };
    let mut list = null_mut();
    // SAFETY: вихідний вказівник локальний; список звільнить WlanMem.
    let status = unsafe { WlanEnumInterfaces(client.0, null(), &mut list) };
    let list = WlanMem::<WLAN_INTERFACE_INFO_LIST>(list);
    if status != 0 || list.0.is_null() {
        return Vec::new();
    }
    // SAFETY: список живий до кінця функції, у ньому `dwNumberOfItems` елементів.
    let infos = unsafe { items(&raw const (*list.0).InterfaceInfo, (*list.0).dwNumberOfItems) };
    infos.iter().map(|info| guid_text(&info.InterfaceGuid)).collect()
}

/// Підключитися за збереженим профілем. `true` — запит прийнято (саме підключення асинхронне).
pub fn connect(guid: &str, profile: &str) -> bool {
    let (Some(guid), Ok(client)) = (parse_guid(guid), Client::open()) else { return false };
    let name = crate::wide(profile);
    let parameters = WLAN_CONNECTION_PARAMETERS {
        wlanConnectionMode: wlan_connection_mode_profile,
        strProfile: name.as_ptr(),
        pDot11Ssid: null_mut(),
        pDesiredBssidList: null_mut(),
        dot11BssType: dot11_BSS_type_infrastructure,
        dwFlags: 0,
    };
    // SAFETY: GUID, параметри й ім'я профілю (з нулем) живі на час виклику.
    unsafe { WlanConnect(client.0, &guid, &parameters, null()) == 0 }
}

/// Список BSS з кешу системи (без нового сканування).
fn bss_entries(client: &Client, guid: &GUID) -> Vec<WLAN_BSS_ENTRY> {
    let mut list = null_mut();
    // SAFETY: SSID не задано — беруться всі точки; список звільнить WlanMem.
    let status = unsafe { WlanGetNetworkBssList(client.0, guid, null(), dot11_BSS_type_any, 0, null(), &mut list) };
    let list = WlanMem::<WLAN_BSS_LIST>(list);
    if status != 0 || list.0.is_null() {
        return Vec::new();
    }
    // SAFETY: список живий, поки копіюємо елементи; у ньому `dwNumberOfItems` записів.
    unsafe { items(&raw const (*list.0).wlanBssEntries, (*list.0).dwNumberOfItems) }.to_vec()
}

/// Видимі точки доступу інтерфейсу.
pub fn visible(guid: &str) -> Vec<Bss> {
    let (Some(guid), Ok(client)) = (parse_guid(guid), Client::open()) else { return Vec::new() };
    bss_entries(&client, &guid)
        .iter()
        .map(|bss| Bss {
            ssid: ssid_text(&bss.dot11Ssid),
            mhz: bss.ulChCenterFrequency / 1000,
            signal: bss.uLinkQuality.min(100),
        })
        .collect()
}

/// XML профілю (ключ — зашифрований) і його прапорці.
fn profile_xml(client: &Client, guid: &GUID, name: &str) -> Result<(String, u32), u32> {
    let name = crate::wide(name);
    let (mut xml, mut flags, mut access) = (null_mut(), 0u32, 0u32);
    // SAFETY: ім'я з нулем; вихідні вказівники локальні; рядок XML звільнить WlanMem.
    let status = unsafe { WlanGetProfile(client.0, guid, name.as_ptr(), null(), &mut xml, &mut flags, &mut access) };
    let xml = WlanMem(xml);
    if status != 0 || xml.0.is_null() {
        return Err(status);
    }
    // SAFETY: система повернула рядок із нулем у кінці; він живий до виходу з функції.
    let len = unsafe { (0..).take_while(|&i| *xml.0.add(i) != 0).count() };
    // SAFETY: як вище — `len` символів до нуля.
    Ok((String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(xml.0, len) }), flags))
}

/// Збережені профілі інтерфейсу.
pub fn profiles(guid: &str) -> Vec<Profile> {
    let (Some(guid), Ok(client)) = (parse_guid(guid), Client::open()) else { return Vec::new() };
    let mut list = null_mut();
    // SAFETY: вихідний вказівник локальний; список звільнить WlanMem.
    let status = unsafe { WlanGetProfileList(client.0, &guid, null(), &mut list) };
    let list = WlanMem::<WLAN_PROFILE_INFO_LIST>(list);
    if status != 0 || list.0.is_null() {
        return Vec::new();
    }
    // SAFETY: список живий до кінця функції, у ньому `dwNumberOfItems` елементів.
    let infos = unsafe { items(&raw const (*list.0).ProfileInfo, (*list.0).dwNumberOfItems) };
    infos
        .iter()
        .map(|info| {
            let name = wide_text(&info.strProfileName);
            Profile {
                // XML не прочитався — вважаємо типовим для Windows «auto».
                auto: profile_xml(&client, &guid, &name).map_or(true, |(xml, _)| mode_is_auto(&xml)),
                all_users: info.dwFlags & WLAN_PROFILE_USER == 0,
                name,
            }
        })
        .collect()
}

/// Перемкнути `connectionMode` профілю. Лише для процесу з правами (`--net-elevated`).
pub fn set_profile_auto(guid: &str, name: &str, auto: bool) -> Result<(), u32> {
    let guid = parse_guid(guid).ok_or(ERROR_INVALID_PARAMETER)?;
    let client = Client::open()?;
    let (xml, flags) = profile_xml(&client, &guid, name)?;
    let xml = crate::wide(&replace_mode(&xml, auto));
    let mut reason = 0u32;
    // SAFETY: GUID і XML (з нулем) живі на час виклику; дескриптор безпеки не задано — лишається як був.
    let status = unsafe {
        WlanSetProfile(client.0, &guid, flags & WLAN_PROFILE_USER, xml.as_ptr(), null(), 1, null(), &mut reason)
    };
    if status == 0 {
        Ok(())
    } else {
        Err(status)
    }
}

// ---- XML ----

/// Текст першого елемента `<tag>…</tag>` (або `<tag атрибути>…`).
fn element<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}");
    let mut from = 0;
    loop {
        let start = from + xml[from..].find(&open)? + open.len();
        let rest = &xml[start..];
        if rest.starts_with(['>', ' ']) {
            let body = &rest[rest.find('>')? + 1..];
            return body.get(..body.find('<')?);
        }
        from = start;
    }
}

/// SSID з XML профілю (`<SSIDConfig><SSID><name>`). `None` — SSID не знайдено, порожній чи профіль
/// прихованої мережі (`<nonBroadcast>true`): її в списку видимих немає, і це не «поза зоною».
fn ssid_of(xml: &str) -> Option<String> {
    let config = &xml[xml.find("<SSIDConfig")?..];
    if element(config, "nonBroadcast").is_some_and(|v| v.trim() == "true") {
        return None;
    }
    let ssid = element(&config[config.find("<SSID>")?..], "name")?;
    let ssid = ssid
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&");
    (!ssid.is_empty()).then_some(ssid)
}

/// Справжній SSID профілю, який можна шукати серед видимих (лише читання, `WlanGetProfile`).
pub fn profile_ssid(guid: &str, name: &str) -> Option<String> {
    let (guid, client) = (parse_guid(guid)?, Client::open().ok()?);
    ssid_of(&profile_xml(&client, &guid, name).ok()?.0)
}

/// Режим `connectionMode`; без елемента — «auto», як у Windows за замовчуванням.
fn mode_is_auto(xml: &str) -> bool {
    element(xml, "connectionMode").is_none_or(|mode| mode.trim() != "manual")
}

/// XML профілю з іншим `connectionMode` (замінюється перший; немає — додається після `connectionType`).
fn replace_mode(xml: &str, auto: bool) -> String {
    const OPEN: &str = "<connectionMode>";
    const CLOSE: &str = "</connectionMode>";
    const AFTER: &str = "</connectionType>";
    let mode = if auto { "auto" } else { "manual" };
    if let Some(start) = xml.find(OPEN).map(|i| i + OPEN.len()) {
        if let Some(len) = xml[start..].find(CLOSE) {
            return format!("{}{mode}{}", &xml[..start], &xml[start + len..]);
        }
    }
    match xml.find(AFTER).map(|i| i + AFTER.len()) {
        Some(at) => format!("{}{OPEN}{mode}{CLOSE}{}", &xml[..at], &xml[at..]),
        None => xml.to_string(),
    }
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// Значення `<Data Name='name'>…</Data>` з `EventData`; `<Data Name='name'/>` — порожнє.
fn data(xml: &str, name: &str) -> Option<String> {
    let start = xml.find(&format!("<Data Name='{name}'")).or_else(|| xml.find(&format!("<Data Name=\"{name}\"")))?;
    let rest = &xml[start..];
    let close = rest.find('>')?;
    if rest[..close].ends_with('/') {
        return Some(String::new());
    }
    let value = &rest[close + 1..];
    Some(unescape(&value[..value.find('<')?]))
}

/// Подія 8001/8003 з її XML; інші події й неповний XML — `None`.
pub fn parse_event(xml: &str) -> Option<Event> {
    let id = element(xml, "EventID")?.trim();
    if id != "8001" && id != "8003" {
        return None;
    }
    let profile = data(xml, "ProfileName")?;
    let ssid = data(xml, "SSID").unwrap_or_default();
    if id == "8001" {
        return Some(Event::Connected { profile, ssid });
    }
    let code = data(xml, "ReasonCode")?.trim().parse().ok()?;
    Some(Event::Disconnected { profile, ssid, code, reason: data(xml, "Reason").unwrap_or_default() })
}

/// Подія 8001 цього інтерфейсу (`guid` — `{…}`, регістр будь-який); інакше `None`.
fn connected_on(xml: &str, guid: &str) -> Option<Event> {
    let interface = data(xml, "InterfaceGuid")?;
    if !interface.trim().eq_ignore_ascii_case(guid) {
        return None;
    }
    parse_event(xml).filter(|event| matches!(event, Event::Connected { .. }))
}

/// Останнє підключення інтерфейсу `guid` з журналу WLAN AutoConfig (найновіша подія 8001) —
/// щоб знати мережу, коли Opti запустилась уже підключеною. Лише читання журналу; дозволу на
/// розташування не потребує.
pub fn last_connected(guid: &str) -> Option<Event> {
    let (channel, query) = (crate::wide(CHANNEL), crate::wide(CONNECTED_QUERY));
    // SAFETY: рядки з нулем живі на час виклику; дескриптор запиту закривається нижче.
    let results =
        unsafe { EvtQuery(0, channel.as_ptr(), query.as_ptr(), EvtQueryChannelPath | EvtQueryReverseDirection) };
    if results == 0 {
        return None;
    }
    let mut found = None;
    for _ in 0..CONNECTED_SCAN {
        let (mut event, mut returned) = (0isize, 0u32);
        // SAFETY: одна подія в локальну змінну; її дескриптор закривається одразу після читання.
        let next = unsafe { EvtNext(results, 1, &mut event, CONNECTED_WAIT_MS, 0, &mut returned) };
        if next == 0 || returned == 0 {
            break;
        }
        // SAFETY: дескриптор події щойно дав EvtNext; закривається тут і лише тут.
        let xml = unsafe {
            let xml = render_xml(event);
            EvtClose(event);
            xml
        };
        found = xml.and_then(|xml| connected_on(&xml, guid));
        if found.is_some() {
            break;
        }
    }
    // SAFETY: дескриптор запиту відкрив EvtQuery.
    unsafe { EvtClose(results) };
    found
}

// ---- Підписка на журнал ----

type Callback = Mutex<Box<dyn Fn(Event) + Send>>;

/// Підписка на нові події 8001/8003; `Drop` закриває її.
pub struct Subscription {
    handle: EVT_HANDLE,
    context: *mut Callback,
}

// SAFETY: дескриптор підписки й контекст не прив'язані до потоку; контекст захищений Mutex.
unsafe impl Send for Subscription {}

impl Drop for Subscription {
    fn drop(&mut self) {
        // SAFETY: EvtClose дочікується зворотних викликів, що вже йдуть, і нових після нього немає;
        // лише тоді звільняємо контекст, який створив `subscribe`.
        unsafe {
            EvtClose(self.handle);
            drop(Box::from_raw(self.context));
        }
    }
}

/// Підписатися на майбутні події 8001/8003 (історія не повторюється). `on_event` викликається
/// в системному потоці — він не повинен блокувати.
pub fn subscribe(on_event: impl Fn(Event) + Send + 'static) -> Option<Subscription> {
    let callback: Box<dyn Fn(Event) + Send> = Box::new(on_event);
    let context = Box::into_raw(Box::new(Mutex::new(callback)));
    let (channel, query) = (crate::wide(CHANNEL), crate::wide(QUERY));
    // SAFETY: рядки з нулем; контекст живе до Drop підписки (або звільняється тут, якщо її немає).
    let handle = unsafe {
        EvtSubscribe(
            0,
            null_mut(),
            channel.as_ptr(),
            query.as_ptr(),
            0,
            context.cast_const().cast(),
            Some(deliver),
            EvtSubscribeToFutureEvents,
        )
    };
    if handle == 0 {
        // SAFETY: підписки немає — контекст більше ніхто не бачить.
        drop(unsafe { Box::from_raw(context) });
        return None;
    }
    Some(Subscription { handle, context })
}

/// XML події.
///
/// # Safety
/// `event` — живий дескриптор події.
unsafe fn render_xml(event: EVT_HANDLE) -> Option<String> {
    let (mut used, mut count) = (0u32, 0u32);
    // SAFETY: перший виклик лише питає розмір; буфер — стільки байтів, скільки просить система.
    unsafe {
        EvtRender(0, event, EvtRenderEventXml, 0, null_mut(), &mut used, &mut count);
        let mut buffer = vec![0u16; (used as usize).div_ceil(2).max(1)];
        let size = (buffer.len() * 2) as u32;
        let ok = EvtRender(0, event, EvtRenderEventXml, size, buffer.as_mut_ptr().cast(), &mut used, &mut count);
        (ok != 0).then(|| String::from_utf16_lossy(&buffer).trim_end_matches('\0').to_string())
    }
}

/// Зворотний виклик EvtSubscribe (системний потік): розбирає подію й передає її далі, не панікуючи назовні.
unsafe extern "system" fn deliver(
    action: EVT_SUBSCRIBE_NOTIFY_ACTION,
    context: *const c_void,
    event: EVT_HANDLE,
) -> u32 {
    if action != EvtSubscribeActionDeliver {
        return 0;
    }
    // SAFETY: дескриптор події живий на час виклику (закриває його система).
    let Some(parsed) = unsafe { render_xml(event) }.and_then(|xml| parse_event(&xml)) else { return 0 };
    // SAFETY: контекст — Callback із `subscribe`; він живе, доки EvtClose не дочекався цього виклику.
    let callback = unsafe { &*context.cast::<Callback>() };
    let _ = std::panic::catch_unwind(AssertUnwindSafe(|| {
        let on_event = callback.lock().unwrap_or_else(PoisonError::into_inner);
        (*on_event)(parsed)
    }));
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISCONNECT_EVENT: &str = "<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System>\
<Provider Name='Microsoft-Windows-WLAN-AutoConfig' Guid='{9580d7dd-0379-4658-9870-d5be7d52d6de}'/>\
<EventID>8003</EventID><Version>0</Version><Level>4</Level><Task>24010</Task><Opcode>192</Opcode>\
<Keywords>0x8000000000000600</Keywords><TimeCreated SystemTime='2026-11-06T07:15:34.2448208Z'/>\
<EventRecordID>1535</EventRecordID><Correlation/><Execution ProcessID='2324' ThreadID='3232'/>\
<Channel>Microsoft-Windows-WLAN-AutoConfig/Operational</Channel><Computer>PC</Computer>\
<Security UserID='S-1-5-18'/></System><EventData>\
<Data Name='InterfaceGuid'>{00000000-0000-0000-0000-000000000001}</Data>\
<Data Name='InterfaceDescription'>Realtek 8852CE WiFi 6E PCI-E NIC</Data>\
<Data Name='ConnectionMode'>Автоматическое подключение с использованием профиля</Data>\
<Data Name='ProfileName'>iPhone</Data><Data Name='SSID'>iPhone</Data><Data Name='BSSType'>Infrastructure</Data>\
<Data Name='Reason'>Сеть отключена драйвером.</Data><Data Name='ConnectionId'>0x2</Data>\
<Data Name='ReasonCode'>0</Data></EventData></Event>";

    const CONNECT_EVENT: &str = "<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System>\
<Provider Name='Microsoft-Windows-WLAN-AutoConfig' Guid='{9580d7dd-0379-4658-9870-d5be7d52d6de}'/>\
<EventID>8001</EventID><Version>0</Version><Level>4</Level><Task>24010</Task><Opcode>190</Opcode>\
<Keywords>0x8000000000000600</Keywords><TimeCreated SystemTime='2026-11-06T07:15:33.7083191Z'/>\
<EventRecordID>1533</EventRecordID><Correlation/><Execution ProcessID='2324' ThreadID='14572'/>\
<Channel>Microsoft-Windows-WLAN-AutoConfig/Operational</Channel><Computer>PC</Computer>\
<Security UserID='S-1-5-18'/></System><EventData>\
<Data Name='InterfaceGuid'>{00000000-0000-0000-0000-000000000001}</Data>\
<Data Name='InterfaceDescription'>Realtek 8852CE WiFi 6E PCI-E NIC</Data>\
<Data Name='ConnectionMode'>Автоматическое подключение с использованием профиля</Data>\
<Data Name='ProfileName'>iPhone</Data><Data Name='SSID'>iPhone</Data><Data Name='BSSType'>Infrastructure</Data>\
<Data Name='PHYType'>802.11ac</Data><Data Name='AuthenticationAlgorithm'>WPA2-Personal</Data>\
<Data Name='CipherAlgorithm'>AES-CCMP</Data><Data Name='OnexEnabled'>0</Data>\
<Data Name='ConnectionId'>0x2</Data><Data Name='NonBroadcast'>false</Data></EventData></Event>";

    const OTHER_EVENT: &str = "<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System>\
<Provider Name='Microsoft-Windows-WLAN-AutoConfig'/><EventID>11004</EventID></System><EventData>\
<Data Name='ProfileName'>iPhone</Data><Data Name='ReasonCode'>0</Data></EventData></Event>";

    #[test]
    fn parse_disconnect_event_reads_code_and_reason() {
        assert_eq!(
            parse_event(DISCONNECT_EVENT),
            Some(Event::Disconnected {
                profile: "iPhone".into(),
                ssid: "iPhone".into(),
                code: 0,
                reason: "Сеть отключена драйвером.".into()
            })
        );
    }

    #[test]
    fn parse_connect_event_reads_profile() {
        let xml = CONNECT_EVENT.replace("<Data Name='SSID'>iPhone", "<Data Name='SSID'>iPhone 5G");
        assert_eq!(parse_event(&xml), Some(Event::Connected { profile: "iPhone".into(), ssid: "iPhone 5G".into() }));
    }

    #[test]
    fn parse_unrelated_event_is_none() {
        assert_eq!(parse_event(OTHER_EVENT), None);
    }

    #[test]
    fn parse_unescapes_profile_name() {
        let xml = CONNECT_EVENT.replace("<Data Name='ProfileName'>iPhone", "<Data Name='ProfileName'>A &amp; B");
        assert_eq!(parse_event(&xml), Some(Event::Connected { profile: "A & B".into(), ssid: "iPhone".into() }));
    }

    #[test]
    fn last_connection_is_the_interfaces_8001() {
        let guid = "{00000000-0000-0000-0000-000000000001}";
        let connected = Some(Event::Connected { profile: "iPhone".into(), ssid: "iPhone".into() });
        assert_eq!(connected_on(CONNECT_EVENT, guid), connected);
        assert_eq!(connected_on(CONNECT_EVENT, &guid.to_lowercase()), connected);
        // Інший інтерфейс і подія відключення — ні.
        assert_eq!(connected_on(CONNECT_EVENT, "{00000000-0000-0000-0000-000000000002}"), None);
        assert_eq!(connected_on(DISCONNECT_EVENT, guid), None);
    }

    #[test]
    fn last_connected_only_reads() {
        // Лише читання журналу; на ПК без Wi-Fi чи без подій — `None`.
        if let Some(i) = interface() {
            assert!(matches!(last_connected(&i.guid), None | Some(Event::Connected { .. })));
        }
        assert_eq!(last_connected("{00000000-0000-0000-0000-00000000dead}"), None);
    }

    #[test]
    fn band_by_frequency() {
        assert_eq!(band(2412), 2);
        assert_eq!(band(5180), 5);
        assert_eq!(band(5955), 6);
    }

    #[test]
    fn connection_mode_is_replaced_once() {
        let manual = replace_mode("<connectionMode>auto</connectionMode>", false);
        assert!(manual.contains("manual"));
        assert!(!manual.contains("auto</connectionMode>"));
        assert_eq!(replace_mode(&manual, true), "<connectionMode>auto</connectionMode>");
    }

    fn profile(name: &str, ssid: &str, hidden: &str) -> String {
        format!(
            "<WLANProfile><name>{name}</name><SSIDConfig><SSID><name>{ssid}</name></SSID>{hidden}</SSIDConfig><connectionType>ESS</connectionType></WLANProfile>"
        )
    }

    #[test]
    fn renamed_profile_resolves_to_its_real_ssid() {
        assert_eq!(ssid_of(&profile("Home 2", "Home", "")).as_deref(), Some("Home"));
        assert_eq!(ssid_of(&profile("a", "Caf&amp;e", "<nonBroadcast>false</nonBroadcast>")).as_deref(), Some("Caf&e"));
    }

    #[test]
    fn hidden_or_unreadable_profile_has_no_ssid_to_check() {
        assert_eq!(ssid_of(&profile("Home", "Home", "<nonBroadcast>true</nonBroadcast>")), None);
        assert_eq!(ssid_of("<WLANProfile><name>x</name></WLANProfile>"), None);
        assert_eq!(ssid_of(&profile("x", "", "")), None);
    }

    #[test]
    fn connection_mode_is_added_when_missing() {
        let xml = "<WLANProfile><name>iPhone</name><connectionType>ESS</connectionType><MSM/></WLANProfile>";
        assert_eq!(
            replace_mode(xml, false),
            "<WLANProfile><name>iPhone</name><connectionType>ESS</connectionType>\
<connectionMode>manual</connectionMode><MSM/></WLANProfile>"
        );
        assert!(mode_is_auto(xml));
        assert!(!mode_is_auto(&replace_mode(xml, false)));
    }

    #[test]
    fn guid_round_trip() {
        let text = "{0A1B2C3D-4E5F-6789-ABCD-EF0123456789}";
        let guid = parse_guid(&text.to_lowercase()).expect("GUID");
        assert_eq!(guid_text(&guid), text);
        assert!(parse_guid("not-a-guid").is_none());
    }

    fn iface(connected: bool) -> Iface {
        Iface { guid: "{00000000-0000-0000-0000-000000000001}".into(), connected, radio_on: true }
    }

    #[test]
    fn location_denied_is_not_disconnected() {
        // Без дозволу на розташування: підключено (так каже інтерфейс), а подробиць немає.
        let w = wifi_from(iface(true), Err(ERROR_ACCESS_DENIED));
        assert!(w.denied && w.connected, "{w:?}");
        assert!(w.ssid.is_empty() && w.profile.is_empty() && w.mhz == 0);
        // Не підключено — інший код: це не «немає дозволу».
        let w = wifi_from(iface(false), Err(ERROR_INVALID_STATE));
        assert!(!w.denied && !w.connected, "{w:?}");
        assert!(!wifi_from(iface(true), Err(ERROR_INVALID_PARAMETER)).denied);
        // З дозволом — подробиці як є.
        let c = Connection { ssid: "Home".into(), profile: "Home".into(), signal: 70, mhz: 5180 };
        let w = wifi_from(iface(true), Ok(c));
        assert!(!w.denied && w.connected);
        assert_eq!((w.ssid.as_str(), w.signal, w.mhz), ("Home", 70, 5180));
    }

    #[test]
    fn current_is_none_or_consistent() {
        if let Some(w) = current() {
            assert!(parse_guid(&w.guid).is_some());
            // Без дозволу на розташування SSID немає — тест не залежить від налаштувань ПК.
            if w.connected && !w.denied {
                assert!(!w.ssid.is_empty());
                assert!(w.signal <= 100);
            }
            // Лише читання: список BSS і профілів не повинен падати.
            assert!(visible(&w.guid).iter().all(|b| b.signal <= 100));
            let _ = profiles(&w.guid);
        }
    }

    #[test]
    fn interfaces_include_the_current_one() {
        let all = interfaces();
        assert!(all.iter().all(|g| parse_guid(g).is_some()), "{all:?}");
        if let Some(w) = current() {
            assert!(all.contains(&w.guid), "{} у {all:?}", w.guid);
        }
        if let Some(i) = interface() {
            assert!(all.contains(&i.guid), "{} у {all:?}", i.guid);
        }
    }

    #[test]
    fn subscription_opens_and_closes() {
        let subscription = subscribe(|_| {});
        assert!(subscription.is_some());
        drop(subscription);
    }
}
