//! What the PC is made of, for the live Home: physical disks with their activity, memory modules, the
//! battery. No administrator rights needed; graphics cards are in `gputemp`.

use crate::wide;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::time::Instant;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    BusTypeNvme, BusTypeUsb, CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Ioctl::{
    PropertyStandardQuery, StorageDeviceProperty, StorageDeviceSeekPenaltyProperty, DEVICE_SEEK_PENALTY_DESCRIPTOR,
    DISK_PERFORMANCE, IOCTL_DISK_PERFORMANCE, IOCTL_STORAGE_GET_DEVICE_NUMBER, IOCTL_STORAGE_QUERY_PROPERTY,
    STORAGE_DEVICE_DESCRIPTOR, STORAGE_DEVICE_NUMBER, STORAGE_PROPERTY_QUERY,
};
use windows_sys::Win32::System::Power::{
    GetPwrCapabilities, GetSystemPowerStatus, SYSTEM_POWER_CAPABILITIES, SYSTEM_POWER_STATUS,
};
use windows_sys::Win32::System::SystemInformation::GetSystemFirmwareTable;
use windows_sys::Win32::System::IO::DeviceIoControl;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bus {
    Nvme,
    /// A solid-state drive, not NVMe.
    Ssd,
    Hdd,
    /// The driver does not say: a RAID array, a virtual disk.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhysicalDisk {
    /// `N` of `\\.\PhysicalDriveN`.
    pub number: u32,
    pub model: String,
    pub bus: Bus,
    pub letters: Vec<char>,
}

/// A device opened only to be asked: with no access rights requested, no administrator is needed.
struct Device(HANDLE);

impl Device {
    fn open(path: &str) -> Option<Device> {
        let path = wide(path);
        // SAFETY: the path outlives the call; the other pointers may be null.
        let handle = unsafe {
            CreateFileW(path.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, 0, null_mut())
        };
        (handle != INVALID_HANDLE_VALUE).then(|| Device(handle))
    }

    /// Bytes the driver put into `out`; `None` — it does not answer this question.
    fn ask<I, O: ?Sized>(&self, code: u32, input: Option<&I>, out: &mut O) -> Option<usize> {
        let mut read = 0u32;
        let (from, size) = input.map_or((null(), 0), |i| (std::ptr::from_ref(i).cast(), size_of::<I>() as u32));
        let room = size_of_val(out) as u32;
        // SAFETY: both buffers outlive the call and their sizes are passed.
        let ok =
            unsafe { DeviceIoControl(self.0, code, from, size, (&raw mut *out).cast(), room, &mut read, null_mut()) };
        (ok != 0).then_some(read as usize)
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: the handle is closed once.
        unsafe { CloseHandle(self.0) };
    }
}

/// The physical disks behind these drive letters, in the order of the letters. Partitions of one
/// disk are one entry; USB disks are left out.
pub fn disks(letters: &[char]) -> Vec<PhysicalDisk> {
    let mut disks: Vec<PhysicalDisk> = Vec::new();
    for &letter in letters {
        let Some(number) = Device::open(&format!(r"\\.\{letter}:")).and_then(|d| {
            let mut n = STORAGE_DEVICE_NUMBER::default();
            d.ask(IOCTL_STORAGE_GET_DEVICE_NUMBER, None::<&()>, &mut n).map(|_| n.DeviceNumber)
        }) else {
            continue; // a spanned volume: no single disk to show
        };
        if let Some(known) = disks.iter_mut().find(|d| d.number == number) {
            known.letters.push(letter);
        } else if let Some((model, bus)) = describe(number) {
            disks.push(PhysicalDisk { number, model, bus, letters: vec![letter] });
        }
    }
    disks
}

fn describe(number: u32) -> Option<(String, Bus)> {
    let device = Device::open(&format!(r"\\.\PhysicalDrive{number}"))?;
    let query = |id| STORAGE_PROPERTY_QUERY { PropertyId: id, QueryType: PropertyStandardQuery, ..Default::default() };
    // The descriptor and the texts it points to, aligned for the descriptor.
    let mut raw = [0u64; 128];
    let read = device.ask(IOCTL_STORAGE_QUERY_PROPERTY, Some(&query(StorageDeviceProperty)), &mut raw)?;
    if read < size_of::<STORAGE_DEVICE_DESCRIPTOR>() {
        return None;
    }
    // SAFETY: the driver filled at least the whole descriptor; `u64` is aligned enough for it.
    let d = unsafe { &*raw.as_ptr().cast::<STORAGE_DEVICE_DESCRIPTOR>() };
    if d.BusType == BusTypeUsb {
        return None;
    }
    let bytes: Vec<u8> = raw.iter().flat_map(|w| w.to_ne_bytes()).take(read).collect();
    let text = |offset: u32| {
        let tail = bytes.get(offset as usize..).filter(|_| offset > 0).unwrap_or_default();
        String::from_utf8_lossy(tail.split(|b| *b == 0).next().unwrap_or_default()).trim().to_string()
    };
    let mut seek = DEVICE_SEEK_PENALTY_DESCRIPTOR::default();
    let penalty = device
        .ask(IOCTL_STORAGE_QUERY_PROPERTY, Some(&query(StorageDeviceSeekPenaltyProperty)), &mut seek)
        .map(|_| seek.IncursSeekPenalty);
    let bus = match penalty {
        _ if d.BusType == BusTypeNvme => Bus::Nvme,
        Some(true) => Bus::Hdd,
        Some(false) => Bus::Ssd,
        None => Bus::Unknown,
    };
    Some((text(d.ProductIdOffset), bus))
}

/// Read and written bytes of one disk between two calls. The counters are never turned off after it:
/// one `IOCTL_DISK_PERFORMANCE_OFF` stops them for every program, whatever the documentation says.
pub struct DiskMeter {
    device: Device,
    last: Option<(Instant, i64)>,
    /// It has answered and does not any more: the disk is gone.
    lost: bool,
}

impl DiskMeter {
    pub fn open(number: u32) -> Option<DiskMeter> {
        Some(DiskMeter { device: Device::open(&format!(r"\\.\PhysicalDrive{number}"))?, last: None, lost: false })
    }

    /// Bytes per second since the last call.
    pub fn sample(&mut self) -> Option<f64> {
        let mut p = DISK_PERFORMANCE::default();
        if self.device.ask(IOCTL_DISK_PERFORMANCE, None::<&()>, &mut p).is_none() {
            self.lost = self.last.is_some();
            return None;
        }
        let now = (Instant::now(), p.BytesRead.wrapping_add(p.BytesWritten));
        let last = self.last.replace(now)?;
        let secs = now.0.duration_since(last.0).as_secs_f64();
        (secs > 0.0).then(|| now.1.wrapping_sub(last.1).max(0) as f64 / secs)
    }

    pub fn lost(&self) -> bool {
        self.lost
    }
}

/// Memory modules from the firmware's tables.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Modules {
    pub count: usize,
    /// "DDR4"; empty when the firmware does not say.
    pub kind: String,
    /// Transfers per second, millions; 0 — unknown.
    pub speed: u32,
}

pub fn memory_modules() -> Modules {
    const RSMB: u32 = u32::from_be_bytes(*b"RSMB");
    // SAFETY: with no buffer the call returns the size.
    let size = unsafe { GetSystemFirmwareTable(RSMB, 0, null_mut(), 0) };
    let mut data = vec![0u8; size as usize];
    // SAFETY: the buffer is as big as passed.
    let read = unsafe { GetSystemFirmwareTable(RSMB, 0, data.as_mut_ptr(), size) };
    data.truncate(read.min(size) as usize);
    // Eight bytes of Windows' own header come before the tables.
    modules_of(data.get(8..).unwrap_or_default())
}

/// SMBIOS "Memory Device" structures (type 17).
fn modules_of(mut tables: &[u8]) -> Modules {
    let mut found = Modules::default();
    while tables.len() >= 4 {
        let (kind, len) = (tables[0], usize::from(tables[1]));
        let Some(body) = tables.get(..len).filter(|_| len >= 4) else { break };
        let word = |at: usize| body.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
        // Size 0 — an empty slot.
        if kind == 17 && !matches!(word(0x0C), 0 | 0xFFFF) {
            found.count += 1;
            let name = match body.get(0x12) {
                Some(0x18) => "DDR3",
                Some(0x1A) => "DDR4",
                Some(0x22) => "DDR5",
                Some(0x1E) => "LPDDR4",
                Some(0x23) => "LPDDR5",
                _ => "",
            };
            found.kind = name.into();
            // The speed set now, else the best the module can.
            let speed = [word(0x20), word(0x15)].into_iter().find(|v| !matches!(v, 0 | 0xFFFF)).unwrap_or(0);
            found.speed = u32::from(speed);
        }
        // Texts follow the body up to two zero bytes.
        let Some(end) = tables[len..].windows(2).position(|w| w == [0, 0]) else { break };
        tables = &tables[len + end + 2..];
    }
    found
}

/// The battery of a laptop; what Windows does not know is `None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    /// %.
    pub charge: Option<u8>,
    /// Runs from the mains.
    pub plugged: Option<bool>,
}

/// `None` — no battery, or only that of an uninterruptible power supply.
pub fn battery() -> Option<Battery> {
    const NO_BATTERY: u8 = 128;
    const UNKNOWN: u8 = 255;
    let mut s = SYSTEM_POWER_STATUS::default();
    // SAFETY: the pointer is to a local variable.
    let ok = unsafe { GetSystemPowerStatus(&mut s) } != 0;
    if !ok || s.BatteryFlag & NO_BATTERY != 0 && s.BatteryFlag != UNKNOWN {
        return None;
    }
    let mut can = SYSTEM_POWER_CAPABILITIES::default();
    // SAFETY: the pointer is to a local variable.
    let known = unsafe { GetPwrCapabilities(&mut can) };
    (known && can.SystemBatteriesPresent && !can.BatteriesAreShortTerm).then(|| Battery {
        charge: (s.BatteryLifePercent <= 100).then_some(s.BatteryLifePercent),
        plugged: (s.ACLineStatus != UNKNOWN).then_some(s.ACLineStatus == 1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_disk_is_known_and_measured() {
        let letter = crate::metrics::system_letter();
        let disks = disks(&[letter]);
        assert_eq!(disks.len(), 1, "{disks:?}");
        assert_eq!(disks[0].letters, [letter]);
        let mut meter = DiskMeter::open(disks[0].number).expect("opens without rights");
        assert_eq!(meter.sample(), None);
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert!(meter.sample().is_some_and(|v| v >= 0.0));
    }

    #[test]
    fn a_closed_meter_does_not_stop_the_others() {
        let number = disks(&[crate::metrics::system_letter()])[0].number;
        let mut meter = DiskMeter::open(number).expect("opens without rights");
        meter.sample();
        let mut other = DiskMeter::open(number).expect("opens without rights");
        other.sample();
        drop(other);
        let path = std::env::temp_dir().join(format!("opti-meter-{}", std::process::id()));
        let mut file = std::fs::File::create(&path).expect("a temporary file");
        std::io::Write::write_all(&mut file, &vec![7; 4 << 20]).expect("written");
        file.sync_all().expect("on the disk");
        drop(file);
        let _ = std::fs::remove_file(&path);
        assert!(meter.sample().is_some_and(|v| v > 0.0), "still counts");
        assert!(!meter.lost());
    }

    fn device(size: u16, kind: u8, speed: u16) -> Vec<u8> {
        let mut t = vec![0u8; 0x22];
        (t[0], t[1], t[0x12]) = (17, 0x22, kind);
        t[0x0C..0x0E].copy_from_slice(&size.to_le_bytes());
        t[0x20..0x22].copy_from_slice(&speed.to_le_bytes());
        t.extend(b"DIMM A\0Kingston\0\0");
        t
    }

    #[test]
    fn empty_slots_are_not_modules() {
        let other = vec![1, 4, 0, 0, 0, 0];
        let tables = [other, device(16384, 0x1A, 3600), device(0, 2, 0), device(16384, 0x1A, 3600)].concat();
        assert_eq!(modules_of(&tables), Modules { count: 2, kind: "DDR4".into(), speed: 3600 });
    }

    #[test]
    fn broken_tables_end_quietly() {
        assert_eq!(modules_of(&[17, 200, 0, 0, 1]), Modules::default());
        assert_eq!(modules_of(&[17, 0, 0, 0, 0, 0]), Modules::default());
        assert_eq!(modules_of(&[]), Modules::default());
    }
}
