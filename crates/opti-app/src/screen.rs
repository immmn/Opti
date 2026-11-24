//! Monitors outside the "Display" page: what scenes change and return, and the trial mode that
//! must not outlive Opti. Calls may take a second while the screen switches: not on the window
//! thread.

use opti_core::display::{self as logic, Mode, Screen};
use opti_core::play::{Hdr, Refresh, ScreenChange};
use std::sync::Mutex;

#[cfg(not(test))]
use opti_win::display;
#[cfg(test)]
use tests::display;

fn screens(monitors: &[display::Monitor]) -> Vec<Screen> {
    monitors
        .iter()
        .map(|m| Screen { key: m.path.clone(), current: m.current, modes: m.modes.clone(), hdr: m.hdr })
        .collect()
}

/// Applies a scene's rate and HDR; returns what really changed.
pub fn apply(refresh: Refresh, hdr: Hdr) -> Vec<ScreenChange> {
    if refresh == Refresh::Keep && hdr == Hdr::Keep {
        return Vec::new();
    }
    let monitors = display::monitors();
    let mut done = Vec::new();
    for mut change in logic::scene_changes(&screens(&monitors), refresh, hdr) {
        let Some(m) = monitors.iter().find(|m| m.path == change.monitor) else { continue };
        if let Some(hz) = &change.hz {
            if !display::set_mode(&m.device, Mode { hz: hz.after, ..m.current }, true) {
                change.hz = None;
            }
        }
        if let Some(h) = &change.hdr {
            if !display::set_hdr(m, h.after) {
                change.hdr = None;
            }
        }
        if change.hz.is_some() || change.hdr.is_some() {
            done.push(change);
        }
    }
    done
}

/// Returns what a scene changed, where it is still as the scene left it.
pub fn undo(changes: &[ScreenChange]) {
    if changes.is_empty() {
        return;
    }
    let monitors = display::monitors();
    for (key, hz, hdr) in logic::undo_targets(changes, &screens(&monitors)) {
        let Some(m) = monitors.iter().find(|m| m.path == key) else { continue };
        if let Some(hz) = hz {
            display::set_mode(&m.device, Mode { hz, ..m.current }, true);
        }
        if let Some(on) = hdr {
            display::set_hdr(m, on);
        }
    }
}

/// A mode tried on the "Display" page and not yet kept: (GDI name, mode before).
static TRIAL: Mutex<Option<(String, Mode)>> = Mutex::new(None);

pub fn set_trial(trial: Option<(String, Mode)>) {
    *TRIAL.lock().unwrap_or_else(|e| e.into_inner()) = trial;
}

/// Opti is closing: a mode still on trial goes back right away.
pub fn shutdown() {
    if let Some((device, before)) = TRIAL.lock().unwrap_or_else(|e| e.into_inner()).take() {
        display::set_mode(&device, before, false);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    /// Tests never touch the real monitors.
    pub mod display {
        pub use opti_win::display::Monitor;
        use opti_core::display::Mode;

        pub fn monitors() -> Vec<Monitor> {
            Vec::new()
        }

        pub fn set_mode(_device: &str, _mode: Mode, _persist: bool) -> bool {
            false
        }

        pub fn set_hdr(_m: &Monitor, _on: bool) -> bool {
            false
        }
    }
}
