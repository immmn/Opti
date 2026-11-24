//! Monitors: modes (resolution and refresh rate), HDR and scale. Nothing here needs
//! administrator rights.

use crate::wide;
use opti_core::display::{self as logic, Mode, Scale};
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, DisplayConfigSetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig,
    DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
    DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER,
    DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE, DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO,
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, QDC_ONLY_ACTIVE_PATHS,
};
use windows_sys::Win32::Foundation::LUID;
use windows_sys::Win32::Graphics::Gdi::{
    ChangeDisplaySettingsExW, EnumDisplaySettingsW, CDS_NORESET, CDS_UPDATEREGISTRY, DEVMODEW, DISP_CHANGE_SUCCESSFUL,
    DM_DISPLAYFREQUENCY, DM_PELSHEIGHT, DM_PELSWIDTH, ENUM_CURRENT_SETTINGS,
};

/// An active monitor.
#[derive(Debug, Clone, PartialEq)]
pub struct Monitor {
    /// GDI name (`\\.\DISPLAY1`): modes are read and set by it.
    pub device: String,
    /// Device path: stays the same across restarts, so scenes remember monitors by it.
    pub path: String,
    /// Name from the monitor itself; empty when it gives none.
    pub name: String,
    /// Connection type (`DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY`).
    pub tech: u32,
    pub primary: bool,
    pub current: Mode,
    pub modes: Vec<Mode>,
    /// HDR: `None` — the monitor cannot do it, `Some(on)` — it can.
    pub hdr: Option<bool>,
    /// `None` — Windows did not tell the scale.
    pub scale: Option<Scale>,
    /// Adapter LUID (low, high) of the path.
    adapter: (u32, i32),
    source: u32,
    target: u32,
}

/// Active monitors, the primary one first.
pub fn monitors() -> Vec<Monitor> {
    let mut out: Vec<Monitor> = active_paths().iter().filter_map(monitor_of).collect();
    // Two paths can show one source (a clone): one card is enough.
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

fn header(kind: i32, size: usize, adapter: LUID, id: u32) -> DISPLAYCONFIG_DEVICE_INFO_HEADER {
    DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: kind, size: size as u32, adapterId: adapter, id }
}

fn luid((low, high): (u32, i32)) -> LUID {
    LUID { LowPart: low, HighPart: high }
}

fn text(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn monitor_of(path: &DISPLAYCONFIG_PATH_INFO) -> Option<Monitor> {
    let (adapter, source, target) = (path.sourceInfo.adapterId, path.sourceInfo.id, path.targetInfo.id);
    // SAFETY: every packet starts with a header whose type and size match the structure.
    unsafe {
        let mut src: DISPLAYCONFIG_SOURCE_DEVICE_NAME = zeroed();
        src.header = header(DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>(), adapter, source);
        if DisplayConfigGetDeviceInfo(&mut src.header) != 0 {
            return None;
        }
        let device = text(&src.viewGdiDeviceName);
        let mut tgt: DISPLAYCONFIG_TARGET_DEVICE_NAME = zeroed();
        tgt.header = header(DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>(), adapter, target);
        let named = DisplayConfigGetDeviceInfo(&mut tgt.header) == 0;
        let mut color: DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO = zeroed();
        color.header =
            header(DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO, size_of::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>(), adapter, target);
        let hdr = (DisplayConfigGetDeviceInfo(&mut color.header) == 0)
            .then_some(color.Anonymous.value)
            // Bit 0 — supported, bit 1 — on, bit 3 — forced off (by policy or the driver).
            .filter(|v| v & 1 != 0 && v & 8 == 0)
            .map(|v| v & 2 != 0);
        let (current, primary) = current_mode(&device)?;
        Some(Monitor {
            path: stable_key(named.then_some(&tgt), &device),
            name: if named { text(&tgt.monitorFriendlyDeviceName) } else { String::new() },
            tech: path.targetInfo.outputTechnology as u32,
            primary,
            current,
            modes: modes_of(&device),
            hdr,
            scale: scale_of(adapter, source),
            device,
            adapter: (adapter.LowPart, adapter.HighPart),
            source,
            target,
        })
    }
}

/// The device path; some drivers leave it empty, then the EDID maker and model with the
/// connector number, and as a last resort the GDI name.
fn stable_key(tgt: Option<&DISPLAYCONFIG_TARGET_DEVICE_NAME>, device: &str) -> String {
    let Some(t) = tgt else { return device.to_string() };
    let path = text(&t.monitorDevicePath);
    if !path.is_empty() {
        path
    } else if t.edidManufactureId != 0 || t.edidProductCodeId != 0 {
        format!("edid:{:04x}:{:04x}:{}", t.edidManufactureId, t.edidProductCodeId, t.connectorInstance)
    } else {
        device.to_string()
    }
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

/// Switches a monitor to `mode`. `persist` — also write it to the registry; without it the mode
/// lasts until the next restart (or until it is set again).
pub fn set_mode(device: &str, mode: Mode, persist: bool) -> bool {
    let name = wide(device);
    let mut m = devmode();
    // SAFETY: as in `current_mode`.
    if unsafe { EnumDisplaySettingsW(name.as_ptr(), ENUM_CURRENT_SETTINGS, &mut m) } == 0 {
        return false;
    }
    m.dmPelsWidth = mode.width;
    m.dmPelsHeight = mode.height;
    m.dmDisplayFrequency = mode.hz;
    m.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY;
    let flags = if persist { CDS_UPDATEREGISTRY } else { 0 };
    // SAFETY: `name` and `m` are valid for the call; no window, no extra parameter.
    unsafe { ChangeDisplaySettingsExW(name.as_ptr(), &m, null_mut(), flags, null()) == DISP_CHANGE_SUCCESSFUL }
}

/// Writes `mode` (already set without the registry) to the registry, so it lasts; the screen is
/// not switched again.
pub fn save_mode(device: &str, mode: Mode) -> bool {
    let name = wide(device);
    let mut m = devmode();
    m.dmPelsWidth = mode.width;
    m.dmPelsHeight = mode.height;
    m.dmDisplayFrequency = mode.hz;
    m.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY;
    // SAFETY: as in `set_mode`.
    unsafe {
        ChangeDisplaySettingsExW(name.as_ptr(), &m, null_mut(), CDS_UPDATEREGISTRY | CDS_NORESET, null())
            == DISP_CHANGE_SUCCESSFUL
    }
}

/// Turns HDR on or off.
pub fn set_hdr(m: &Monitor, on: bool) -> bool {
    // SAFETY: a set packet with a matching header.
    unsafe {
        let mut state: DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE = zeroed();
        state.header = header(
            DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE,
            size_of::<DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE>(),
            luid(m.adapter),
            m.target,
        );
        state.Anonymous.value = u32::from(on);
        DisplayConfigSetDeviceInfo(&state.header) == 0
    }
}

// Scale: packet types that "Settings" use and Windows does not document. Steps are relative to
// the recommended scale.
const GET_DPI_SCALE: i32 = -3;
const SET_DPI_SCALE: i32 = -4;

#[repr(C)]
struct GetScale {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    min_rel: i32,
    cur_rel: i32,
    max_rel: i32,
}

#[repr(C)]
struct SetScale {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    rel: i32,
}

fn scale_of(adapter: LUID, source: u32) -> Option<Scale> {
    let mut packet =
        GetScale { header: header(GET_DPI_SCALE, size_of::<GetScale>(), adapter, source), min_rel: 0, cur_rel: 0, max_rel: 0 };
    // SAFETY: the packet starts with a header of its own type and size.
    let ok = unsafe { DisplayConfigGetDeviceInfo(&mut packet.header) } == 0;
    let scale = Scale { min_rel: packet.min_rel, cur_rel: packet.cur_rel, max_rel: packet.max_rel };
    (ok && scale.min_rel <= 0 && scale.max_rel >= 0 && scale.current().is_some()).then_some(scale)
}

/// Sets the scale `rel` steps from the recommended one.
pub fn set_scale(m: &Monitor, rel: i32) -> bool {
    let packet = SetScale { header: header(SET_DPI_SCALE, size_of::<SetScale>(), luid(m.adapter), m.source), rel };
    // SAFETY: as above.
    unsafe { DisplayConfigSetDeviceInfo(&packet.header) == 0 }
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
            assert!(!m.path.is_empty(), "{m:?}");
            assert!(
                m.modes.iter().any(|x| (x.width, x.height) == (m.current.width, m.current.height)),
                "{m:?}"
            );
        }
    }
}
