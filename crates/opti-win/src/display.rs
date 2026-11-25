//! Monitors: the current mode and the modes they can do, for the Home page's low refresh rate
//! advice. Opti only reads them; nothing here needs administrator rights.

use crate::wide;
use opti_core::display::{self as logic, Mode};
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use windows_sys::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME,
    QDC_ONLY_ACTIVE_PATHS,
};
use windows_sys::Win32::Graphics::Gdi::{EnumDisplaySettingsW, DEVMODEW, ENUM_CURRENT_SETTINGS};

/// An active monitor.
#[derive(Debug, Clone, PartialEq)]
pub struct Monitor {
    /// GDI name (`\\.\DISPLAY1`): modes are read by it.
    pub device: String,
    pub primary: bool,
    pub current: Mode,
    pub modes: Vec<Mode>,
}

/// Active monitors, the primary one first.
pub fn monitors() -> Vec<Monitor> {
    let mut out: Vec<Monitor> = active_paths().iter().filter_map(monitor_of).collect();
    // Two paths can show one source (a clone): one is enough.
    let mut seen: Vec<String> = Vec::new();
    out.retain(|m| {
        let fresh = !seen.contains(&m.device);
        seen.push(m.device.clone());
        fresh
    });
    out.sort_by_key(|m| !m.primary);
    out
}

fn active_paths() -> Vec<DISPLAYCONFIG_PATH_INFO> {
    // SAFETY: the buffers are as large as Windows asks; a changed layout between the two calls
    // makes the second one fail (ERROR_INSUFFICIENT_BUFFER), and then we try again.
    unsafe {
        for _ in 0..3 {
            let (mut n_paths, mut n_modes) = (0u32, 0u32);
            if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n_paths, &mut n_modes) != 0 {
                return Vec::new();
            }
            let mut paths: Vec<DISPLAYCONFIG_PATH_INFO> = vec![zeroed(); n_paths as usize];
            let mut modes: Vec<DISPLAYCONFIG_MODE_INFO> = vec![zeroed(); n_modes as usize];
            let code = QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut n_paths,
                paths.as_mut_ptr(),
                &mut n_modes,
                modes.as_mut_ptr(),
                null_mut(),
            );
            if code == 0 {
                paths.truncate(n_paths as usize);
                return paths;
            }
        }
        Vec::new()
    }
}

fn text(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn monitor_of(path: &DISPLAYCONFIG_PATH_INFO) -> Option<Monitor> {
    // SAFETY: the packet starts with a header whose type and size match the structure.
    let device = unsafe {
        let mut src: DISPLAYCONFIG_SOURCE_DEVICE_NAME = zeroed();
        src.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
            size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
            adapterId: path.sourceInfo.adapterId,
            id: path.sourceInfo.id,
        };
        if DisplayConfigGetDeviceInfo(&mut src.header) != 0 {
            return None;
        }
        text(&src.viewGdiDeviceName)
    };
    let (current, primary) = current_mode(&device)?;
    Some(Monitor { modes: modes_of(&device), device, primary, current })
}

fn devmode() -> DEVMODEW {
    // SAFETY: DEVMODEW is plain data; zero is a valid start, the size field says which version.
    let mut m: DEVMODEW = unsafe { zeroed() };
    m.dmSize = size_of::<DEVMODEW>() as u16;
    m
}

/// The current mode and whether the monitor is the primary one (its desktop starts at 0, 0).
fn current_mode(device: &str) -> Option<(Mode, bool)> {
    let name = wide(device);
    let mut m = devmode();
    // SAFETY: `name` is NUL-terminated, `m` is a DEVMODEW with its size set.
    if unsafe { EnumDisplaySettingsW(name.as_ptr(), ENUM_CURRENT_SETTINGS, &mut m) } == 0 {
        return None;
    }
    // SAFETY: for displays the union holds the position.
    let pos = unsafe { m.Anonymous1.Anonymous2.dmPosition };
    Some((Mode { width: m.dmPelsWidth, height: m.dmPelsHeight, hz: m.dmDisplayFrequency }, pos.x == 0 && pos.y == 0))
}

fn modes_of(device: &str) -> Vec<Mode> {
    let name = wide(device);
    let mut out = Vec::new();
    for i in 0.. {
        let mut m = devmode();
        // SAFETY: as above; the list ends when the call fails.
        if unsafe { EnumDisplaySettingsW(name.as_ptr(), i, &mut m) } == 0 {
            break;
        }
        if m.dmBitsPerPel >= 24 {
            out.push(Mode { width: m.dmPelsWidth, height: m.dmPelsHeight, hz: m.dmDisplayFrequency });
        }
    }
    logic::tidy(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_pc_has_a_monitor_with_its_current_mode_listed() {
        let all = monitors();
        assert!(!all.is_empty(), "no active monitor");
        assert!(all.iter().filter(|m| m.primary).count() <= 1);
        for m in &all {
            assert!(m.device.starts_with(r"\\.\DISPLAY"), "{}", m.device);
            assert!(
                m.modes.iter().any(|x| (x.width, x.height) == (m.current.width, m.current.height)),
                "{m:?}"
            );
        }
    }
}
