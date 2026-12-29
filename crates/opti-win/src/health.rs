//! «Стан ПК»: збір даних із Windows без PowerShell. Кожен збирач — окрема функція зі своїм полем:
//! збій одного не валить інших, а збій запиту стає «невідомо», а не «усе гаразд».

use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use opti_core::system::health::{
    self as model, Battery, Boot, Bus, Created, Details, Disk, Gpu, Point, Problem, Product, Profile, Reliability,
    Security, Snapshot, Tpm, Unread,
};
use windows_sys::core::GUID;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_DevNode_Status, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiEnumDeviceInterfaces,
    SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW, SetupDiGetDevicePropertyW,
    SetupDiGetDeviceRegistryPropertyW, CR_SUCCESS, DIGCF_ALLCLASSES, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT,
    GUID_DEVCLASS_DISPLAY, HDEVINFO, SPDRP_DEVICEDESC, SPDRP_FRIENDLYNAME, SP_DEVICE_INTERFACE_DATA,
    SP_DEVICE_INTERFACE_DETAIL_DATA_W, SP_DEVINFO_DATA,
};
use windows_sys::Win32::Devices::Properties::{DEVPKEY_Device_DriverDate, DEVPKEY_Device_DriverVersion};
use windows_sys::Win32::Foundation::{CloseHandle, DEVPROPKEY, FILETIME, INVALID_HANDLE_VALUE, SYSTEMTIME};

use crate::reg::{self, Hive};
use crate::wmi::{Row, Session};

/// Ідентифікатор програми «Windows» для перевірки активації.
const WINDOWS_APP_ID: GUID = GUID::from_u128(0x55c92734_d682_4d71_983e_d6ec3f16059f);
/// Інтерфейс батареї (збігається з класом пристроїв).
const BATTERY_INTERFACE: GUID = GUID::from_u128(0x72631e54_78a4_11d0_bcf7_00aa00b7b32a);
const BOOT_CHANNEL: &str = "Microsoft-Windows-Diagnostics-Performance/Operational";
const SYSTEM_POLICY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System";

/// Скільки чекаємо WMI в основному. Служба, що зависла, не тримає сторінку на «Перевіряю…»:
/// після цього її частина — «не вдалося перевірити», а решта показується.
const WMI_DEADLINE: Duration = Duration::from_secs(12);
/// Те саме для WMI в детальному: детальне повертається за ~15 с.
const DETAILS_DEADLINE: Duration = Duration::from_secs(13);

/// `f` в окремому потоці; результат — з повернутого каналу. Не вдалося створити потік — канал порожній.
fn background<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (send, receive) = mpsc::channel();
    let _ = std::thread::Builder::new().name("opti-wmi".into()).spawn(move || {
        let _ = send.send(f());
    });
    receive
}

/// Результат `f`, якщо він готовий за `deadline`; інакше `None` (потік доробить сам і завершиться).
fn within<T: Send + 'static>(deadline: Duration, f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    background(f).recv_timeout(deadline).ok()
}

/// Те, що основне бере з WMI.
#[derive(Default)]
struct WmiPart {
    antivirus: Option<Vec<Product>>,
    firewall_products: Vec<Product>,
    disks: Option<Vec<Disk>>,
}

fn wmi_part() -> WmiPart {
    let Some(session) = Session::start() else { return WmiPart::default() };
    WmiPart {
        antivirus: products(&session, "AntiVirusProduct").ok(),
        firewall_products: products(&session, "FirewallProduct").ok().unwrap_or_default(),
        disks: disks(&session),
    }
}

/// Основне — без прав адміністратора. Блокує (до `WMI_DEADLINE`): лише з фонового потоку.
pub fn collect() -> Snapshot {
    // WMI — у своєму потоці (зі своєю сесією), поки тут читаються реєстр і SetupAPI.
    let wmi = background(wmi_part);
    let mut snapshot = Snapshot {
        security: security(),
        disks: None,
        problems: problems(),
        gpus: gpus(),
        activated: activated(),
        reboot: reboot_pending(),
        battery: battery(),
        support: support(),
    };
    let wmi = wmi.recv_timeout(WMI_DEADLINE).unwrap_or_default();
    snapshot.security.antivirus = wmi.antivirus;
    snapshot.security.firewall_products = wmi.firewall_products;
    snapshot.disks = wmi.disks;
    snapshot
}

/// Детальне — потребує прав адміністратора. Блокує (до `DETAILS_DEADLINE`).
pub fn details() -> Details {
    let wmi = background(|| {
        let session = Session::start();
        (session.as_ref().map(reliability).unwrap_or_default(), session.as_ref().and_then(points))
    });
    let boots = boots();
    let (reliability, points) = wmi.recv_timeout(DETAILS_DEADLINE).unwrap_or_default();
    Details { version: model::DETAILS_VERSION, reliability, points, boots, created: None }
}

/// Найновіша точка відновлення; `Err` — список не прочитався (зокрема WMI не відповів).
fn newest_point() -> Result<Option<u32>, Unread> {
    let points = within(DETAILS_DEADLINE, || Session::start().and_then(|s| points(&s))).flatten();
    points.map(|p| p.first().map(|p| p.sequence)).ok_or(Unread)
}

fn confirmed_point(
    before: Result<Option<u32>, Unread>,
    after: Result<Option<u32>, Unread>,
    result: Result<i64, u32>,
) -> Result<i64, Created> {
    let sequence = result.map_err(Created::Failed)?;
    let status = model::created(before, after, Ok(()));
    let Ok(Some(newest)) = after else { return Err(Created::Unconfirmed) };
    if sequence != i64::from(newest) || newest == 0 || before.is_ok_and(|old| old > Some(newest)) {
        return Err(Created::Unconfirmed);
    }
    match status {
        // Windows створює точку раз на добу: свіжа попередня захищає зміну так само.
        Created::Done | Created::Skipped => Ok(sequence),
        _ => Err(status),
    }
}

/// Точка відновлення перед зміною: нова або свіжа попередня (Windows пропускає другу за добу).
pub fn begin_protected_change() -> Result<i64, Created> {
    let before = newest_point();
    let result = crate::tweaksys::create_restore_point("Opti");
    let confirmed = confirmed_point(before, newest_point(), result);
    if let (Err(_), Ok(sequence)) = (confirmed, result) {
        crate::tweaksys::end_restore_point(sequence);
    }
    confirmed
}

/// Створити точку відновлення й одразу закрити її; `Created` — за `health::created`.
/// Викликати лише з правами адміністратора.
pub fn create_point() -> Created {
    let before = newest_point();
    let result = crate::tweaksys::create_restore_point("Opti");
    if let Ok(sequence) = result {
        crate::tweaksys::end_restore_point(sequence);
    }
    model::created(before, newest_point(), result.map(|_| ()))
}

// ---- Реєстр ----

fn dword(path: &str, name: &str) -> Option<u32> {
    let (kind, data) = reg::read_raw(Hive::LocalMachine, path, name)?;
    (kind == 4).then_some(())?; // REG_DWORD
    Some(u32::from_le_bytes(data.get(..4)?.try_into().ok()?))
}

fn firewall_profiles() -> Vec<(Profile, bool)> {
    const LOCAL: &str = r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy";
    // Групова політика (MS-GPFAS) сильніша за локальні параметри.
    const POLICY: &str = r"SOFTWARE\Policies\Microsoft\WindowsFirewall";
    const SERVICE_DISABLED: u32 = 4;
    let service_off = dword(r"SYSTEM\CurrentControlSet\Services\mpssvc", "Start") == Some(SERVICE_DISABLED);
    // Старий профіль політики «Standard» діє на приватні й загальнодоступні мережі, поки нових немає.
    let old_policy = !["PrivateProfile", "PublicProfile"]
        .iter()
        .any(|key| reg::key_exists(Hive::LocalMachine, &format!(r"{POLICY}\{key}")));
    [
        (Profile::Domain, "DomainProfile", "DomainProfile"),
        (Profile::Private, "StandardProfile", if old_policy { "StandardProfile" } else { "PrivateProfile" }),
        (Profile::Public, "PublicProfile", if old_policy { "StandardProfile" } else { "PublicProfile" }),
    ]
    .into_iter()
    .filter_map(|(profile, local, policy)| {
        let policy = dword(&format!(r"{POLICY}\{policy}"), "EnableFirewall");
        let local = dword(&format!(r"{LOCAL}\{local}"), "EnableFirewall");
        Some((profile, firewall_on(service_off, policy, local)?))
    })
    .collect()
}

/// Чи працює брандмауер у профілі: без служби — ні, інакше вирішує політика, а без неї — локальне значення.
fn firewall_on(service_off: bool, policy: Option<u32>, local: Option<u32>) -> Option<bool> {
    if service_off {
        return Some(false);
    }
    policy.or(local).map(|on| on != 0)
}

fn reboot_pending() -> bool {
    [
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending",
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired",
    ]
    .iter()
    .any(|path| reg::key_exists(Hive::LocalMachine, path))
}

/// До коли Microsoft підтримує цю версію Windows.
fn support() -> Option<model::Support> {
    let key = reg::open(Hive::LocalMachine, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", false)?;
    let build = key.string("CurrentBuild")?.parse().ok()?;
    // SAFETY: структура — локальна.
    let today = unsafe {
        let mut now: SYSTEMTIME = zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut now);
        (now.wYear, now.wMonth as u8, now.wDay as u8)
    };
    model::support(build, &key.string("EditionID")?, today)
}

// ---- Безпека ----

fn products(session: &Session, class: &str) -> Result<Vec<Product>, i32> {
    let wql = format!("SELECT displayName, productState FROM {class}");
    let rows = session.query(r"root\SecurityCenter2", &wql, &["displayName", "productState"])?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let name = row.text("displayName")?.to_string();
            Some(Product { name, state: u32::try_from(row.int("productState")?).ok()? })
        })
        .collect())
}

fn tpm() -> Tpm {
    /// `TBS_DEVICE_INFO`.
    #[repr(C)]
    struct DeviceInfo {
        struct_version: u32,
        tpm_version: u32,
        interface_type: u32,
        impl_revision: u32,
    }
    let mut info = DeviceInfo { struct_version: 1, tpm_version: 0, interface_type: 0, impl_revision: 0 };
    // SAFETY: буфер — повна структура вказаного розміру.
    let status = unsafe {
        windows_sys::Win32::System::TpmBaseServices::Tbsi_GetDeviceInfo(
            size_of::<DeviceInfo>() as u32,
            (&raw mut info).cast(),
        )
    };
    tpm_of(status, info.tpm_version)
}

/// Результат `Tbsi_GetDeviceInfo` і покоління TPM → стан. Покоління 0 і невідомі — `Unknown`, не `Found`.
fn tpm_of(status: u32, version: u32) -> Tpm {
    match (status, version) {
        (0, 1 | 2) => Tpm::Found(version as u8),
        (0, _) => Tpm::Unknown,
        (s, _) if s == windows_sys::Win32::Foundation::TBS_E_TPM_NOT_FOUND as u32 => Tpm::Missing,
        _ => Tpm::Unknown,
    }
}

/// Безпека без WMI; антивірус і сторонні брандмауери дописує `collect`.
fn security() -> Security {
    Security {
        antivirus: None,
        firewall_products: Vec::new(),
        firewall_profiles: firewall_profiles(),
        lua: dword(SYSTEM_POLICY, "EnableLUA"),
        consent: dword(SYSTEM_POLICY, "ConsentPromptBehaviorAdmin"),
        secure_boot: dword(r"SYSTEM\CurrentControlSet\Control\SecureBoot\State", "UEFISecureBootEnabled")
            .map(|v| v != 0),
        tpm: tpm(),
    }
}

// ---- Диски ----

fn disks(session: &Session) -> Option<Vec<Disk>> {
    let fields = ["DeviceId", "UniqueId", "FriendlyName", "MediaType", "BusType", "Size", "HealthStatus"];
    let wql = format!("SELECT {} FROM MSFT_PhysicalDisk", fields.join(", "));
    let rows = session.query(r"root\Microsoft\Windows\Storage", &wql, &fields).ok()?;
    let mut disks: Vec<Disk> = rows
        .iter()
        .filter_map(|row| {
            Some(Disk {
                device_id: row.text("DeviceId")?.to_string(),
                unique_id: row.text("UniqueId").unwrap_or_default().trim().to_string(),
                name: row.text("FriendlyName").unwrap_or_default().trim().to_string(),
                media: model::media_of(row.int("MediaType").unwrap_or(-1)),
                bus: row.int("BusType").map_or(Bus::Other, model::bus_of),
                size: row.int("Size").and_then(|n| u64::try_from(n).ok()).unwrap_or(0),
                health: model::health_of(row.int("HealthStatus").unwrap_or(-1)),
            })
        })
        .collect();
    disks.sort_by_key(|d| d.device_id.parse::<u32>().unwrap_or(u32::MAX));
    Some(disks)
}

fn counter(row: &Row, field: &str) -> Option<u64> {
    u64::try_from(row.int(field)?).ok()
}

/// Запит лічильників диска за його шляхом WMI (`__RELPATH` уже екранований).
fn reliability_query(relpath: &str) -> String {
    format!("ASSOCIATORS OF {{{relpath}}} WHERE ResultClass = MSFT_StorageReliabilityCounter")
}

/// Прямий запит лічильників нічого не віддає, тож беремо їх через зв'язок кожного диска.
/// Збій для одного диска пропускає лише його.
fn reliability(session: &Session) -> Vec<Reliability> {
    const NAMESPACE: &str = r"root\Microsoft\Windows\Storage";
    let fields = ["Wear", "Temperature", "PowerOnHours", "ReadErrorsTotal", "WriteErrorsTotal"];
    let wql = "SELECT DeviceId, UniqueId, __RELPATH FROM MSFT_PhysicalDisk";
    let Ok(disks) = session.query(NAMESPACE, wql, &["DeviceId", "UniqueId", "__RELPATH"]) else { return Vec::new() };
    disks
        .iter()
        .filter_map(|disk| {
            let (device_id, path) = (disk.text("DeviceId")?, disk.text("__RELPATH")?);
            let rows = session.query(NAMESPACE, &reliability_query(path), &fields).ok()?;
            let row = rows.first()?;
            Some(Reliability {
                device_id: device_id.to_string(),
                unique_id: disk.text("UniqueId").unwrap_or_default().trim().to_string(),
                wear: counter(row, "Wear").and_then(|n| u8::try_from(n).ok()),
                temperature: counter(row, "Temperature").and_then(|n| u16::try_from(n).ok()),
                hours: counter(row, "PowerOnHours").and_then(|n| u32::try_from(n).ok()),
                read_errors: counter(row, "ReadErrorsTotal"),
                write_errors: counter(row, "WriteErrorsTotal"),
            })
        })
        .collect()
}

// ---- Точки відновлення ----

/// Новіші першими. `None` — запит не вдався (зокрема без прав адміністратора).
fn points(session: &Session) -> Option<Vec<Point>> {
    let fields = ["SequenceNumber", "Description", "CreationTime"];
    let wql = "SELECT SequenceNumber, Description, CreationTime FROM SystemRestore";
    let rows = session.query(r"root\default", wql, &fields).ok()?;
    let mut points: Vec<Point> = rows
        .iter()
        .filter_map(|row| {
            Some(Point {
                sequence: u32::try_from(row.int("SequenceNumber")?).ok()?,
                description: row.text("Description").unwrap_or_default().to_string(),
                created: row.text("CreationTime").and_then(wmi_date).unwrap_or_default(),
            })
        })
        .collect();
    points.sort_by_key(|p| std::cmp::Reverse(p.sequence));
    Some(points)
}

/// «20261117133005.000000-000» → «17.11.2026 15:30» (місцевий час). Останнє в тексті — зсув від UTC
/// у хвилинах; точки відновлення Windows записує в UTC.
fn wmi_date(text: &str) -> Option<String> {
    const MINUTE: i64 = 60 * 10_000_000; // у тактах FILETIME
    let number = |range: std::ops::Range<usize>| text.get(range)?.parse::<u16>().ok();
    let written = SYSTEMTIME {
        wYear: number(0..4)?,
        wMonth: number(4..6)?,
        wDayOfWeek: 0,
        wDay: number(6..8)?,
        wHour: number(8..10)?,
        wMinute: number(10..12)?,
        wSecond: number(12..14)?,
        wMilliseconds: 0,
    };
    let offset = text.get(21..).and_then(|offset| offset.parse::<i64>().ok()).unwrap_or(0);
    // SAFETY: усі структури — локальні.
    let (ok, universal) = unsafe {
        let (mut file, mut universal): (FILETIME, SYSTEMTIME) = (zeroed(), zeroed());
        let read = windows_sys::Win32::System::Time::SystemTimeToFileTime(&written, &mut file) != 0;
        let ticks = (i64::from(file.dwHighDateTime) << 32 | i64::from(file.dwLowDateTime)) - offset * MINUTE;
        file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
        (read && windows_sys::Win32::System::Time::FileTimeToSystemTime(&file, &mut universal) != 0, universal)
    };
    if ok {
        local_text(&universal)
    } else {
        None
    }
}

// ---- SetupAPI ----

/// Набір пристроїв SetupAPI; закривається сам.
struct DeviceSet(HDEVINFO);

impl DeviceSet {
    fn open(class: Option<&GUID>, flags: u32) -> Option<DeviceSet> {
        // SAFETY: клас — або null, або живе посилання; результат перевіряється.
        let set = unsafe { SetupDiGetClassDevsW(class.map_or(null(), |c| c), null(), null_mut(), flags) };
        (set != INVALID_HANDLE_VALUE as HDEVINFO).then(|| DeviceSet(set))
    }

    fn devices(&self) -> impl Iterator<Item = SP_DEVINFO_DATA> + '_ {
        (0u32..).map_while(move |index| {
            // SAFETY: структура ініціалізована з розміром; набір живий.
            unsafe {
                let mut info: SP_DEVINFO_DATA = zeroed();
                info.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
                (SetupDiEnumDeviceInfo(self.0, index, &mut info) != 0).then_some(info)
            }
        })
    }

    fn registry_text(&self, info: &SP_DEVINFO_DATA, property: u32) -> Option<String> {
        let mut needed = 0u32;
        // SAFETY: порожній буфер із нульовим розміром — це запит розміру; повертає потрібне в `needed`.
        unsafe { SetupDiGetDeviceRegistryPropertyW(self.0, info, property, null_mut(), null_mut(), 0, &mut needed) };
        if needed == 0 {
            return None;
        }
        let mut buffer = vec![0u8; needed as usize];
        // SAFETY: буфер і його розмір збігаються.
        let ok = unsafe {
            SetupDiGetDeviceRegistryPropertyW(
                self.0,
                info,
                property,
                null_mut(),
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                null_mut(),
            )
        };
        let text = if ok != 0 { reg::utf16_string(&buffer) } else { String::new() };
        (!text.trim().is_empty()).then(|| text.trim().to_string())
    }

    /// Назва: дружня, інакше опис.
    fn name(&self, info: &SP_DEVINFO_DATA) -> String {
        self.registry_text(info, SPDRP_FRIENDLYNAME)
            .or_else(|| self.registry_text(info, SPDRP_DEVICEDESC))
            .unwrap_or_default()
    }

    fn property(&self, info: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<Vec<u8>> {
        let (mut kind, mut needed) = (0u32, 0u32);
        // SAFETY: порожній буфер із нульовим розміром — це запит розміру.
        unsafe { SetupDiGetDevicePropertyW(self.0, info, key, &mut kind, null_mut(), 0, &mut needed, 0) };
        if needed == 0 {
            return None;
        }
        let mut buffer = vec![0u8; needed as usize];
        // SAFETY: буфер і його розмір збігаються.
        let ok = unsafe {
            SetupDiGetDevicePropertyW(
                self.0,
                info,
                key,
                &mut kind,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                &mut needed,
                0,
            )
        };
        (ok != 0).then(|| {
            buffer.truncate((needed as usize).min(buffer.len()));
            buffer
        })
    }
}

impl Drop for DeviceSet {
    fn drop(&mut self) {
        // SAFETY: набір відкрито в `open` і закривається один раз.
        unsafe { SetupDiDestroyDeviceInfoList(self.0) };
    }
}

/// Чи код проблеми пристрою — справжня помилка: 0 — немає, 22 — вимкнено користувачем,
/// 24 і 45 — пристрою немає або він не підключений, 29 — вимкнено в BIOS, 47 — безпечно вилучено,
/// але ще в порту; усе це не помилки.
fn is_problem(code: u32) -> bool {
    !matches!(code, 0 | 22 | 24 | 29 | 45 | 47)
}

/// Пристрої з помилкою.
fn problems() -> Option<Vec<Problem>> {
    let set = DeviceSet::open(None, DIGCF_ALLCLASSES | DIGCF_PRESENT)?;
    Some(
        set.devices()
            .filter_map(|info| {
                let (mut status, mut problem) = (0u32, 0u32);
                // SAFETY: вказівники на локальні змінні.
                let result = unsafe { CM_Get_DevNode_Status(&mut status, &mut problem, info.DevInst, 0) };
                (result == CR_SUCCESS && is_problem(problem)).then(|| Problem { name: set.name(&info), code: problem })
            })
            .collect(),
    )
}

fn gpus() -> Vec<Gpu> {
    let Some(set) = DeviceSet::open(Some(&GUID_DEVCLASS_DISPLAY), DIGCF_PRESENT) else { return Vec::new() };
    set.devices()
        .map(|info| Gpu {
            name: set.name(&info),
            version: set
                .property(&info, &DEVPKEY_Device_DriverVersion)
                .map(|b| reg::utf16_string(&b))
                .unwrap_or_default(),
            date: set.property(&info, &DEVPKEY_Device_DriverDate).and_then(|b| filetime_date(&b)),
        })
        .collect()
}

/// `FILETIME` (8 байтів) → (рік, місяць, день).
fn filetime_date(bytes: &[u8]) -> Option<(u16, u8, u8)> {
    let raw: [u8; 8] = bytes.get(..8)?.try_into().ok()?;
    let time = u64::from_le_bytes(raw);
    let file = FILETIME { dwLowDateTime: time as u32, dwHighDateTime: (time >> 32) as u32 };
    // SAFETY: обидві структури — локальні.
    let (ok, date) = unsafe {
        let mut date: SYSTEMTIME = zeroed();
        (windows_sys::Win32::System::Time::FileTimeToSystemTime(&file, &mut date), date)
    };
    (ok != 0 && date.wYear != 0).then_some((date.wYear, date.wMonth as u8, date.wDay as u8))
}

// ---- Активація ----

fn activated() -> Option<bool> {
    use windows_sys::Win32::Security::Authentication::Identity::SLIsGenuineLocal;
    let mut state = 0;
    // SAFETY: ідентифікатор і вихідна змінна — локальні; параметр інтерфейсу не потрібен.
    let result = unsafe { SLIsGenuineLocal(&WINDOWS_APP_ID, &mut state, null_mut()) };
    activation_of(result, state)
}

/// Результат `SLIsGenuineLocal` і стан → активовано чи ні. `SL_GEN_STATE_OFFLINE` (3) і невідомі
/// стани — `None`: Windows не змогла перевірити, а це не «не активовано».
fn activation_of(result: i32, state: i32) -> Option<bool> {
    use windows_sys::Win32::Security::Authentication::Identity::{
        SL_GEN_STATE_INVALID_LICENSE, SL_GEN_STATE_IS_GENUINE, SL_GEN_STATE_TAMPERED,
    };
    match state {
        _ if result < 0 => None,
        SL_GEN_STATE_IS_GENUINE => Some(true),
        SL_GEN_STATE_INVALID_LICENSE | SL_GEN_STATE_TAMPERED => Some(false),
        _ => None,
    }
}

// ---- Батарея ----

/// Перша батарея; без батареї, а також з `DesignedCapacity == 0` (фальшива батарея ДБЖ) — `None`.
fn battery() -> Option<Battery> {
    let set = DeviceSet::open(Some(&BATTERY_INTERFACE), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE)?;
    let path = interface_path(&set)?;
    let info = battery_information(&path)?;
    battery_of(info.Capabilities, info.DesignedCapacity, info.FullChargedCapacity)
}

/// Батарея з відомою місткістю. `None` — немає справжньої батареї (нуль, або відносні одиниці, як у ДБЖ);
/// невідома місткість (`0xFFFFFFFF`) — `designed: 0`, тобто «невідомо», а не «гаразд».
fn battery_of(capabilities: u32, designed: u32, full: u32) -> Option<Battery> {
    const RELATIVE: u32 = 0x4000_0000; // BATTERY_CAPACITY_RELATIVE
    const UNKNOWN: u32 = u32::MAX; // BATTERY_UNKNOWN_CAPACITY
    if capabilities & RELATIVE != 0 || designed == 0 {
        None
    } else if designed == UNKNOWN || full == UNKNOWN {
        Some(Battery { designed: 0, full: 0 })
    } else {
        Some(Battery { designed, full })
    }
}

fn interface_path(set: &DeviceSet) -> Option<Vec<u16>> {
    // SAFETY: усі структури ініціалізовані з розміром; буфер — `u32`, тож вирівняний для структури.
    unsafe {
        let mut interface: SP_DEVICE_INTERFACE_DATA = zeroed();
        interface.cbSize = size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
        if SetupDiEnumDeviceInterfaces(set.0, null(), &BATTERY_INTERFACE, 0, &mut interface) == 0 {
            return None;
        }
        let mut needed = 0u32;
        SetupDiGetDeviceInterfaceDetailW(set.0, &interface, null_mut(), 0, &mut needed, null_mut());
        let header = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
        if (needed as usize) < header {
            return None;
        }
        let mut buffer = vec![0u32; (needed as usize).div_ceil(4)];
        let detail = buffer.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
        (*detail).cbSize = header as u32;
        if SetupDiGetDeviceInterfaceDetailW(set.0, &interface, detail, needed, null_mut(), null_mut()) == 0 {
            return None;
        }
        let path = std::ptr::addr_of!((*detail).DevicePath).cast::<u16>();
        let len = (0..).take_while(|&i| *path.add(i) != 0).count();
        let mut text = std::slice::from_raw_parts(path, len).to_vec();
        text.push(0);
        Some(text)
    }
}

fn battery_information(path: &[u16]) -> Option<windows_sys::Win32::System::Power::BATTERY_INFORMATION> {
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Power::{
        BATTERY_INFORMATION, BATTERY_QUERY_INFORMATION, IOCTL_BATTERY_QUERY_INFORMATION, IOCTL_BATTERY_QUERY_TAG,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;
    const GENERIC_READ_WRITE: u32 = 0xC000_0000;
    // SAFETY: шлях закінчується нулем; дескриптор закривається нижче; буфери збігаються з розмірами в викликах.
    unsafe {
        let handle = CreateFileW(
            path.as_ptr(),
            GENERIC_READ_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        );
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }
        let (wait, mut tag, mut returned) = (0u32, 0u32, 0u32);
        let got_tag = DeviceIoControl(
            handle,
            IOCTL_BATTERY_QUERY_TAG,
            (&raw const wait).cast(),
            size_of::<u32>() as u32,
            (&raw mut tag).cast(),
            size_of::<u32>() as u32,
            &mut returned,
            null_mut(),
        ) != 0
            && tag != 0;
        let mut info: BATTERY_INFORMATION = zeroed();
        let got_info = got_tag && {
            let query = BATTERY_QUERY_INFORMATION { BatteryTag: tag, InformationLevel: 0, AtRate: 0 }; // 0 — BatteryInformation
            DeviceIoControl(
                handle,
                IOCTL_BATTERY_QUERY_INFORMATION,
                (&raw const query).cast(),
                size_of::<BATTERY_QUERY_INFORMATION>() as u32,
                (&raw mut info).cast(),
                size_of::<BATTERY_INFORMATION>() as u32,
                &mut returned,
                null_mut(),
            ) != 0
        };
        CloseHandle(handle);
        got_info.then_some(info)
    }
}

// ---- Журнал подій: час завантаження ----

/// Події 100 «Diagnostics-Performance»: до 5 останніх. Без прав канал не відкривається — `None`.
fn boots() -> Option<Vec<Boot>> {
    use windows_sys::Win32::System::EventLog::{
        EvtClose, EvtNext, EvtQuery, EvtQueryChannelPath, EvtQueryReverseDirection, EvtRender, EvtRenderEventXml,
    };
    let (channel, query) = (crate::wide(BOOT_CHANNEL), crate::wide("*[System[EventID=100]]"));
    // SAFETY: рядки закінчуються нулем; кожен дескриптор закривається; буфер XML — стільки байтів, скільки просить система.
    unsafe {
        let results = EvtQuery(0, channel.as_ptr(), query.as_ptr(), EvtQueryChannelPath | EvtQueryReverseDirection);
        if results == 0 {
            return None;
        }
        let mut handles = [0isize; 5];
        let mut returned = 0u32;
        let found = EvtNext(results, handles.len() as u32, handles.as_mut_ptr(), 2000, 0, &mut returned) != 0;
        // ERROR_NO_MORE_ITEMS (259) — подій немає; інша помилка — не вдалося прочитати.
        if !found && std::io::Error::last_os_error().raw_os_error() != Some(259) {
            EvtClose(results);
            return None;
        }
        let mut boots = Vec::new();
        for &event in handles.iter().take(if found { returned as usize } else { 0 }) {
            let (mut used, mut count) = (0u32, 0u32);
            EvtRender(0, event, EvtRenderEventXml, 0, null_mut(), &mut used, &mut count);
            let mut buffer = vec![0u16; (used as usize).div_ceil(2).max(1)];
            let ok = EvtRender(0, event, EvtRenderEventXml, used, buffer.as_mut_ptr().cast(), &mut used, &mut count);
            if ok != 0 {
                let xml = String::from_utf16_lossy(&buffer);
                if let Some((time, ms)) = boot_of(xml.trim_end_matches('\0')) {
                    if let Some(when) = local_time(&time) {
                        boots.push(Boot { when, ms });
                    }
                }
            }
            EvtClose(event);
        }
        EvtClose(results);
        Some(boots)
    }
}

/// Значення атрибута `name='…'` (або `name="…"`).
fn attribute<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let rest = &xml[xml.find(&format!("{name}="))? + name.len() + 1..];
    let quote = rest.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
    let rest = &rest[1..];
    Some(&rest[..rest.find(quote)?])
}

/// З XML події 100: (`SystemTime` у UTC, `BootTime` у мс).
fn boot_of(xml: &str) -> Option<(String, u32)> {
    let time = attribute(xml.get(xml.find("<TimeCreated")?..)?, "SystemTime")?.to_string();
    let data = xml.get(xml.find("<Data Name='BootTime'>").or_else(|| xml.find("<Data Name=\"BootTime\">"))?..)?;
    let value = data.get(data.find('>')? + 1..)?;
    let ms = value.get(..value.find('<')?)?.trim().parse().ok()?;
    Some((time, ms))
}

/// «2026-11-17T13:30:05.123Z» (UTC) → «17.11.2026 15:30» (місцевий час).
fn local_time(utc: &str) -> Option<String> {
    let number = |range: std::ops::Range<usize>| utc.get(range)?.parse::<u16>().ok();
    let universal = SYSTEMTIME {
        wYear: number(0..4)?,
        wMonth: number(5..7)?,
        wDayOfWeek: 0,
        wDay: number(8..10)?,
        wHour: number(11..13)?,
        wMinute: number(14..16)?,
        wSecond: number(17..19)?,
        wMilliseconds: 0,
    };
    local_text(&universal)
}

/// Час у UTC → «17.11.2026 15:30» (місцевий час).
fn local_text(universal: &SYSTEMTIME) -> Option<String> {
    // SAFETY: часовий пояс null — поточний; обидві структури локальні.
    let (ok, local) = unsafe {
        let mut local: SYSTEMTIME = zeroed();
        (windows_sys::Win32::System::Time::SystemTimeToTzSpecificLocalTime(null(), universal, &mut local), local)
    };
    (ok != 0).then(|| {
        format!("{:02}.{:02}.{} {:02}:{:02}", local.wDay, local.wMonth, local.wYear, local.wHour, local.wMinute)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOOT_EVENT: &str = "<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System>\
<Provider Name='Microsoft-Windows-Diagnostics-Performance'/><EventID>100</EventID>\
<TimeCreated SystemTime='2026-11-17T13:30:05.1234567Z'/></System><EventData>\
<Data Name='BootStartTime'>2026-11-17T13:29:00.000000000Z</Data>\
<Data Name='BootTime'>14523</Data><Data Name='MainPathBootTime'>9000</Data></EventData></Event>";

    #[test]
    fn a_new_or_recent_point_confirms_protected_changes() {
        assert_eq!(confirmed_point(Ok(Some(7)), Err(Unread), Ok(8)), Err(Created::Unconfirmed));
        assert_eq!(confirmed_point(Ok(Some(7)), Ok(Some(8)), Ok(7)), Err(Created::Unconfirmed));
        assert_eq!(confirmed_point(Ok(Some(7)), Ok(Some(7)), Ok(7)), Ok(7));
        assert_eq!(confirmed_point(Ok(Some(7)), Ok(Some(8)), Ok(8)), Ok(8));
        assert_eq!(confirmed_point(Err(Unread), Ok(Some(8)), Ok(8)), Err(Created::Unconfirmed));
        assert_eq!(confirmed_point(Ok(Some(7)), Ok(Some(7)), Err(5)), Err(Created::Failed(5)));
    }

    #[test]
    fn absent_and_disabled_devices_are_not_problems() {
        for code in [0, 22, 24, 29, 45, 47] {
            assert!(!is_problem(code), "{code}");
        }
        for code in [28, 43] {
            assert!(is_problem(code), "{code}");
        }
    }

    #[test]
    fn the_firewall_needs_its_service_and_obeys_the_policy() {
        assert_eq!(firewall_on(true, Some(1), Some(1)), Some(false));
        assert_eq!(firewall_on(false, Some(0), Some(1)), Some(false));
        assert_eq!(firewall_on(false, Some(1), Some(0)), Some(true));
        assert_eq!(firewall_on(false, None, Some(1)), Some(true));
        assert_eq!(firewall_on(false, None, None), None);
    }

    #[test]
    fn wmi_date_becomes_local_time() {
        let local = local_time("2026-11-17T23:30:05Z");
        assert!(local.is_some());
        assert_eq!(wmi_date("20261117233005.000000-000"), local);
        // Той самий момент, записаний зі зсувом: дата теж переходить.
        assert_eq!(wmi_date("20261118013005.000000+120"), local);
        assert_eq!(wmi_date("20261117183005.000000-300"), local);
        for bad in ["", "сміття", "20261399000000.000000-000"] {
            assert_eq!(wmi_date(bad), None, "{bad}");
        }
    }

    #[test]
    fn tpm_version_zero_or_unexpected_is_unknown() {
        let not_found = windows_sys::Win32::Foundation::TBS_E_TPM_NOT_FOUND as u32;
        assert_eq!(tpm_of(not_found, 0), Tpm::Missing);
        assert_eq!(tpm_of(0x8028_0001, 2), Tpm::Unknown);
        assert_eq!([tpm_of(0, 1), tpm_of(0, 2)], [Tpm::Found(1), Tpm::Found(2)]);
        assert_eq!([tpm_of(0, 0), tpm_of(0, 3)], [Tpm::Unknown, Tpm::Unknown]);
    }

    #[test]
    fn unknown_or_relative_battery_capacity_is_not_reported_as_ok() {
        const RELATIVE: u32 = 0x4000_0000;
        assert_eq!(battery_of(RELATIVE, 100, 90), None);
        assert_eq!(battery_of(0, 0, 0), None);
        assert_eq!(battery_of(0, 100, u32::MAX), Some(Battery { designed: 0, full: 0 }));
        assert_eq!(battery_of(0, u32::MAX, 90), Some(Battery { designed: 0, full: 0 }));
        assert_eq!(battery_of(0, 100, 90), Some(Battery { designed: 100, full: 90 }));
    }

    #[test]
    fn reliability_query_uses_the_disk_path() {
        let path = r#"MSFT_PhysicalDisk.ObjectId="{1}\\PC\root/Microsoft/Windows/Storage/Providers_v2\WSMP_PhysicalDisk\{abc}""#;
        let wql = reliability_query(path);
        assert!(wql.starts_with("ASSOCIATORS OF {MSFT_PhysicalDisk.ObjectId="), "{wql}");
        assert!(wql.ends_with("} WHERE ResultClass = MSFT_StorageReliabilityCounter"), "{wql}");
        assert!(wql.contains(path));
    }

    #[test]
    fn boot_of_reads_boot_time() {
        assert_eq!(boot_of(BOOT_EVENT), Some(("2026-11-17T13:30:05.1234567Z".to_string(), 14523)));
    }

    #[test]
    fn boot_of_ignores_other_xml() {
        assert_eq!(boot_of("<Event><System><EventID>7</EventID></System></Event>"), None);
        assert_eq!(boot_of(""), None);
    }

    #[test]
    fn within_gives_up_on_slow_work() {
        use std::time::{Duration, Instant};
        let started = Instant::now();
        let slow = within(Duration::from_millis(50), || {
            std::thread::sleep(Duration::from_secs(3));
            1
        });
        assert_eq!(slow, None);
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
        assert_eq!(within(Duration::from_secs(5), || 7), Some(7));
    }

    #[test]
    fn offline_activation_state_is_unknown() {
        assert_eq!(activation_of(0, 0), Some(true)); // SL_GEN_STATE_IS_GENUINE
        assert_eq!(activation_of(0, 1), Some(false)); // INVALID_LICENSE
        assert_eq!(activation_of(0, 2), Some(false)); // TAMPERED
        assert_eq!(activation_of(0, 3), None); // OFFLINE — не перевірено, а не «не активовано»
        assert_eq!(activation_of(-1, 0), None);
    }

    #[test]
    fn collect_reads_security_registry() {
        assert!(collect().security.lua.is_some());
    }

    #[test]
    fn collect_lists_disks() {
        let disks = collect().disks;
        assert!(disks.is_some_and(|d| !d.is_empty()));
    }

    #[test]
    fn collect_finishes_quickly() {
        let started = std::time::Instant::now();
        collect();
        assert!(started.elapsed() < std::time::Duration::from_secs(15));
    }

    #[test]
    fn details_without_admin_has_no_points() {
        if crate::system::is_admin() {
            return;
        }
        let details = details();
        assert!(details.points.is_none() && details.boots.is_none());
    }
}
