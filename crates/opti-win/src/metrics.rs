//! Живі показники для Головної. Кожен вимір — мікросекунди, крім лічильників PDH
//! (відеокарта, диск) — кілька мілісекунд; тому все це викликається з фонового потоку
//! і лише поки вікно відкрите.

use crate::wide;
use opti_core::system::Drive;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{LocalFree, FILETIME};
use windows_sys::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};
use windows_sys::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhGetFormattedCounterValue, PdhOpenQueryW, PdhRemoveCounter, PDH_FMT_COUNTERVALUE, PDH_FMT_COUNTERVALUE_ITEM_W,
    PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
};
use windows_sys::Win32::System::Power::PowerGetActiveScheme;
use windows_sys::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::GetSystemTimes;

const DRIVE_FIXED: u32 = 3;

fn filetime(ft: FILETIME) -> u64 {
    (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
}

/// Завантаження процесора між двома викликами, у відсотках.
#[derive(Default)]
pub struct CpuMeter {
    last: Option<(u64, u64)>, // (простій, усього)
}

impl CpuMeter {
    pub fn sample(&mut self) -> Option<f64> {
        let (mut idle, mut kernel, mut user): (FILETIME, FILETIME, FILETIME) =
            // SAFETY: прості структури, заповнюються функцією.
            unsafe { (zeroed(), zeroed(), zeroed()) };
        // SAFETY: усі три вказівники — на локальні змінні.
        if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 {
            return None;
        }
        // Час ядра вже містить простій.
        let now = (filetime(idle), filetime(kernel) + filetime(user));
        let result = self.last.and_then(|(idle0, total0)| {
            let total = now.1.saturating_sub(total0);
            (total > 0).then(|| 100.0 * (1.0 - now.0.saturating_sub(idle0) as f64 / total as f64))
        });
        self.last = Some(now);
        result.map(|v| v.clamp(0.0, 100.0))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Memory {
    pub total: u64,
    pub available: u64,
    pub used_pct: f64,
}

pub fn memory() -> Option<Memory> {
    // SAFETY: структура ініціалізована, розмір вказано.
    unsafe {
        let mut m: MEMORYSTATUSEX = zeroed();
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut m) == 0 || m.ullTotalPhys == 0 {
            return None;
        }
        let used = m.ullTotalPhys.saturating_sub(m.ullAvailPhys);
        Some(Memory {
            total: m.ullTotalPhys,
            available: m.ullAvailPhys,
            used_pct: 100.0 * used as f64 / m.ullTotalPhys as f64,
        })
    }
}

pub fn uptime_secs() -> u64 {
    // SAFETY: функція без вказівників.
    unsafe { GetTickCount64() / 1000 }
}

/// Літера диска, на якому стоїть Windows.
pub fn system_letter() -> char {
    std::env::var("SystemDrive").ok().and_then(|d| d.chars().next()).map(|c| c.to_ascii_uppercase()).unwrap_or('C')
}

/// Локальні жорсткі диски й SSD (без флешок, мережевих і оптичних).
pub fn fixed_drives() -> Vec<Drive> {
    let system = system_letter();
    // SAFETY: функція без вказівників.
    let mask = unsafe { GetLogicalDrives() };
    let mut drives = Vec::new();
    for i in 0..26u8 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = char::from(b'A' + i);
        let root = wide(&format!("{letter}:\\"));
        // SAFETY: рядок кореня живий до кінця блоку; решта вказівників — на локальні змінні.
        unsafe {
            if GetDriveTypeW(root.as_ptr()) != DRIVE_FIXED {
                continue;
            }
            let (mut free, mut total) = (0u64, 0u64);
            if GetDiskFreeSpaceExW(root.as_ptr(), &mut free, &mut total, null_mut()) == 0 || total == 0 {
                continue;
            }
            let mut label = [0u16; 261];
            let ok = GetVolumeInformationW(
                root.as_ptr(),
                label.as_mut_ptr(),
                label.len() as u32,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
                0,
            );
            let len = label.iter().position(|&c| c == 0).unwrap_or(0);
            let label = if ok != 0 { String::from_utf16_lossy(&label[..len]) } else { String::new() };
            drives.push(Drive { letter, label, total, free, system: letter == system });
        }
    }
    drives
}

/// Лічильники Windows (PDH): завантаження відеокарти й активність дисків.
///
/// Імена — англійські (`PdhAddEnglishCounterW`): локалізовані назви лічильників на
/// українській Windows інші. Екземпляри «GPU Engine» з'являються й зникають разом із
/// процесами, а шаблон `*` розкривається лише під час додавання — тому лічильник
/// відеокарти періодично перестворюється.
pub struct Pdh {
    query: PDH_HQUERY,
    gpu: PDH_HCOUNTER,
    disk: PDH_HCOUNTER,
    /// Activity of each lettered volume.
    volumes: PDH_HCOUNTER,
    gpu_added: Instant,
}

/// One sample of the helper's counters.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sample {
    /// Graphics card load, %.
    pub gpu: Option<f64>,
    /// Activity of all physical disks, %.
    pub disk: Option<f64>,
    /// Activity of each lettered volume (letter, %), in letter order.
    pub volumes: Vec<(char, f64)>,
}

// SAFETY: дескриптори PDH не прив'язані до потоку; Pdh використовується з одного потоку за раз.
unsafe impl Send for Pdh {}

const GPU_PATH: &str = r"\GPU Engine(*engtype_3D)\Utilization Percentage";
const DISK_PATH: &str = r"\PhysicalDisk(_Total)\% Idle Time";
const VOLUMES_PATH: &str = r"\LogicalDisk(*)\% Idle Time";
const GPU_REFRESH: Duration = Duration::from_secs(15);

impl Pdh {
    pub fn open() -> Option<Pdh> {
        let mut query: PDH_HQUERY = null_mut();
        // SAFETY: запит пишеться в локальну змінну.
        if unsafe { PdhOpenQueryW(null(), 0, &mut query) } != 0 {
            return None;
        }
        let mut pdh =
            Pdh { query, gpu: null_mut(), disk: null_mut(), volumes: null_mut(), gpu_added: Instant::now() };
        pdh.disk = pdh.add(DISK_PATH).unwrap_or(null_mut());
        pdh.volumes = pdh.add(VOLUMES_PATH).unwrap_or(null_mut());
        pdh.gpu = pdh.add(GPU_PATH).unwrap_or(null_mut());
        // Відносні лічильники дають значення лише з другого збору.
        // SAFETY: запит чинний.
        unsafe { PdhCollectQueryData(pdh.query) };
        Some(pdh)
    }

    fn add(&self, path: &str) -> Option<PDH_HCOUNTER> {
        let path = wide(path);
        let mut counter: PDH_HCOUNTER = null_mut();
        // SAFETY: рядок живий; лічильник пишеться в локальну змінну.
        (unsafe { PdhAddEnglishCounterW(self.query, path.as_ptr(), 0, &mut counter) } == 0).then_some(counter)
    }

    /// Graphics card load, disk activity in all and per volume. `None` — no such counter (old
    /// Windows, a virtual machine).
    pub fn sample(&mut self) -> Sample {
        if !self.gpu.is_null() && self.gpu_added.elapsed() >= GPU_REFRESH {
            // SAFETY: лічильник належить цьому запиту.
            unsafe { PdhRemoveCounter(self.gpu) };
            self.gpu = self.add(GPU_PATH).unwrap_or(null_mut());
            self.gpu_added = Instant::now();
        }
        // SAFETY: запит чинний.
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return Sample::default();
        }
        let disk = self.single(self.disk).map(|idle| (100.0 - idle).clamp(0.0, 100.0));
        let gpu = self.items(self.gpu).map(|items| items.iter().map(|(_, v)| v).sum::<f64>().clamp(0.0, 100.0));
        let mut volumes: Vec<(char, f64)> = self
            .items(self.volumes)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(name, idle)| Some((volume_letter(&name)?, (100.0 - idle).clamp(0.0, 100.0))))
            .collect();
        volumes.sort_by_key(|(letter, _)| *letter);
        Sample { gpu, disk, volumes }
    }

    fn single(&self, counter: PDH_HCOUNTER) -> Option<f64> {
        if counter.is_null() {
            return None;
        }
        // SAFETY: значення пишеться в локальну структуру.
        unsafe {
            let mut value: PDH_FMT_COUNTERVALUE = zeroed();
            let status = PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, null_mut(), &mut value);
            (status == 0 && value.CStatus == 0).then_some(value.Anonymous.doubleValue)
        }
    }

    /// Values of all instances (instance name, value): 3D engines of all processes, volumes.
    fn items(&self, counter: PDH_HCOUNTER) -> Option<Vec<(String, f64)>> {
        if counter.is_null() {
            return None;
        }
        // SAFETY: спершу дізнаємось розмір, потім читаємо в буфер саме такого розміру (вирівняний під елементи).
        unsafe {
            let (mut size, mut count) = (0u32, 0u32);
            let status = PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, null_mut());
            if status != PDH_MORE_DATA || size == 0 {
                return if status == 0 { Some(Vec::new()) } else { None };
            }
            let item = size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            let mut buffer: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> = Vec::with_capacity((size as usize).div_ceil(item));
            let status =
                PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, buffer.as_mut_ptr());
            if status != 0 {
                return None;
            }
            buffer.set_len(count as usize);
            let name = |i: &PDH_FMT_COUNTERVALUE_ITEM_W| {
                if i.szName.is_null() {
                    String::new()
                } else {
                    let len = (0..).take_while(|&k| *i.szName.add(k) != 0).count();
                    String::from_utf16_lossy(std::slice::from_raw_parts(i.szName, len))
                }
            };
            Some(
                buffer
                    .iter()
                    .filter(|i| i.FmtValue.CStatus == 0)
                    .map(|i| (name(i), i.FmtValue.Anonymous.doubleValue))
                    .collect(),
            )
        }
    }
}

impl Drop for Pdh {
    fn drop(&mut self) {
        // SAFETY: запит закривається один раз; лічильники закриваються разом із ним.
        unsafe { PdhCloseQuery(self.query) };
    }
}

/// The drive letter of a `LogicalDisk` instance ("C:"); `None` for "_Total" and volumes
/// without a letter ("HarddiskVolume3").
fn volume_letter(name: &str) -> Option<char> {
    let mut chars = name.chars();
    let letter = chars.next()?.to_ascii_uppercase();
    (letter.is_ascii_uppercase() && chars.next() == Some(':') && chars.next().is_none()).then_some(letter)
}

/// Чи увімкнено схему живлення «Економія енергії».
pub fn power_saver() -> bool {
    const POWER_SAVER: u128 = 0xa1841308_3541_4fab_bc81_f71556f20b4a;
    let mut guid = null_mut();
    // SAFETY: GUID виділяє система; звільняємо через LocalFree.
    unsafe {
        if PowerGetActiveScheme(null_mut(), &mut guid) != 0 || guid.is_null() {
            return false;
        }
        let g = *guid;
        LocalFree(guid.cast());
        let value = (u128::from(g.data1) << 96)
            | (u128::from(g.data2) << 80)
            | (u128::from(g.data3) << 64)
            | u128::from(u64::from_be_bytes(g.data4));
        value == POWER_SAVER
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_needs_two_samples_and_stays_in_range() {
        let mut cpu = CpuMeter::default();
        assert_eq!(cpu.sample(), None);
        std::thread::sleep(Duration::from_millis(50));
        let value = cpu.sample().expect("друге вимірювання");
        assert!((0.0..=100.0).contains(&value));
    }

    #[test]
    fn memory_is_reported() {
        let m = memory().expect("пам'ять є завжди");
        assert!(m.total > 0 && m.available <= m.total);
        assert!((0.0..=100.0).contains(&m.used_pct));
    }

    #[test]
    fn system_drive_is_among_fixed_drives() {
        let drives = fixed_drives();
        assert!(drives.iter().any(|d| d.system), "{drives:?}");
        assert!(drives.iter().all(|d| d.free <= d.total));
    }

    #[test]
    fn pdh_values_stay_in_range() {
        let Some(mut pdh) = Pdh::open() else { return };
        std::thread::sleep(Duration::from_millis(200));
        let s = pdh.sample();
        for v in [s.gpu, s.disk].into_iter().flatten().chain(s.volumes.iter().map(|(_, v)| *v)) {
            assert!((0.0..=100.0).contains(&v), "{v}");
        }
        assert!(s.volumes.windows(2).all(|w| w[0].0 < w[1].0), "{:?}", s.volumes);
    }

    #[test]
    fn only_lettered_volumes_count() {
        assert_eq!(volume_letter("C:"), Some('C'));
        assert_eq!(volume_letter("d:"), Some('D'));
        assert_eq!(volume_letter("_Total"), None);
        assert_eq!(volume_letter("HarddiskVolume3"), None);
        assert_eq!(volume_letter(r"C:\mnt"), None);
    }
}
