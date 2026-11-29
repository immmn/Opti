//! "Hotkeys" on the Appearance page: every global combination of Opti in one window — the sound
//! actions, the scenes, "always on top" (the user's decision of 29.11.2026; before, each was set on
//! its own page). A click on a row waits for a new combination (`keycapture`); × leaves the action
//! without one (the user's wish of 29.11.2026).

use crate::keycapture::{self, Captured};
use crate::state::{self, HOTKEYS, HOTKEY_PIN, HOTKEY_SCENE_BASE, MAX_SCENE_HOTKEYS};
use crate::{KeyRow, Keys, MainWindow};
use opti_core::{hotkey, i18n, settings::Settings};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;

#[derive(Default)]
struct Page {
    open: bool,
    /// Row id waiting for a new combination.
    capturing: Option<i32>,
    /// Why the last combination was refused (translated); empty — it was not.
    status: String,
}

thread_local! {
    static PAGE: RefCell<Page> = RefCell::default();
}

/// What a row id stands for: the ids the combinations are registered under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    /// 0 next, 1 previous, 2 bypass, 3 compare.
    Sound(usize),
    /// The scene's place in the settings.
    Scene(usize),
    Pin,
}

fn slot(id: i32) -> Option<Slot> {
    if (0..HOTKEYS as i32).contains(&id) {
        Some(Slot::Sound(id as usize))
    } else if id == HOTKEY_PIN {
        Some(Slot::Pin)
    } else {
        state::scene_of_hotkey(id).map(Slot::Scene)
    }
}

pub fn connect(ui: &MainWindow) {
    let keys = ui.global::<Keys>();
    keys.on_show(|| {
        PAGE.with_borrow_mut(|p| {
            p.open = true;
            p.status.clear();
        });
        crate::ui::open_page("appearance");
    });
    keys.on_close(|| {
        leave();
        crate::ui::refresh();
    });
    keys.on_capture(capture);
    keys.on_clear(|id| {
        let app = state::app();
        // An empty combination is never refused.
        let _ = match slot(id) {
            Some(Slot::Sound(action)) => app.set_hotkey(action, ""),
            Some(Slot::Pin) => app.set_pin_hotkey(""),
            Some(Slot::Scene(index)) => {
                let scene = app.settings().scenes.get(index).map(|s| s.id.clone());
                scene.map_or(Ok(()), |scene| app.set_scene_hotkey(&scene, None))
            }
            None => Ok(()),
        };
        app.register_hotkeys();
        PAGE.with_borrow_mut(|p| p.status.clear());
        crate::ui::refresh();
    });
    keys.on_set_sound_enabled(|on| {
        state::app().update_settings(|s| s.sound.hotkeys_enabled = on);
        state::app().register_hotkeys();
        crate::ui::refresh();
    });
}

/// Closes the window and drops a combination being entered: the page was left, the window was
/// minimized or closed — a key pressed in another program is not saved.
pub fn leave() {
    let capturing = PAGE.with_borrow_mut(|p| {
        p.open = false;
        p.status.clear();
        p.capturing.is_some()
    });
    if capturing {
        opti_win::keys::cancel_capture();
    }
}

fn capture(id: i32) {
    if keycapture::active() || slot(id).is_none() {
        return;
    }
    state::log(&format!("hotkey capture: {id}"));
    PAGE.with_borrow_mut(|p| {
        p.capturing = Some(id);
        p.status.clear();
    });
    keycapture::start(move |captured| finish(id, captured));
    crate::ui::refresh();
}

fn finish(id: i32, captured: Captured) {
    let error = match captured {
        Captured::Cancelled => None,
        Captured::Invalid(key) => Some(key),
        Captured::Combo(combo) => save(id, &combo).err(),
    };
    PAGE.with_borrow_mut(|p| {
        p.capturing = None;
        p.status = error.map(i18n::t).unwrap_or_default();
    });
}

/// Saves the combination at once (there is no separate Save). The reason's translation key when refused.
fn save(id: i32, combo: &str) -> Result<(), &'static str> {
    let app = state::app();
    match slot(id) {
        Some(Slot::Sound(action)) => app.set_hotkey(action, combo),
        Some(Slot::Pin) => app.set_pin_hotkey(combo),
        Some(Slot::Scene(index)) => {
            let scene = app.settings().scenes.get(index).map(|s| s.id.clone());
            scene.map_or(Ok(()), |scene| app.set_scene_hotkey(&scene, Some(combo)))
        }
        None => Ok(()),
    }
}

/// A combination key by key ("Ctrl", "Alt", "T"); none — no keys; a broken one — "?".
pub fn parts(combo: &str) -> Vec<SharedString> {
    if combo.is_empty() {
        return Vec::new();
    }
    match hotkey::parse(combo) {
        Ok(combo) => combo.parts().into_iter().map(SharedString::from).collect(),
        Err(_) => vec!["?".into()],
    }
}

/// Whether each combination got registered (`false` — another program has it).
struct Registered {
    sound: [bool; HOTKEYS],
    scenes: Vec<bool>,
    pin: bool,
}

/// The rows of the three groups: sound, scenes, windows.
fn rows(settings: &Settings, ok: &Registered) -> (Vec<KeyRow>, Vec<KeyRow>, Vec<KeyRow>) {
    // A combination that is not there is never taken.
    let row = |id: i32, label: String, keys: Vec<SharedString>, registered: bool, dimmed: bool| KeyRow {
        id,
        label: label.into(),
        taken: !keys.is_empty() && !dimmed && !registered,
        keys: ModelRc::new(VecModel::from(keys)),
        dimmed,
    };
    let sound_settings = &settings.sound;
    let enabled = sound_settings.hotkeys_enabled;
    let sound = [
        ("keys.next", &sound_settings.hotkey_next),
        ("keys.prev", &sound_settings.hotkey_prev),
        ("keys.bypass", &sound_settings.hotkey_bypass),
        ("keys.compare", &sound_settings.hotkey_compare),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (label, combo))| row(i as i32, i18n::t(label), parts(combo), ok.sound[i], !enabled))
    .collect();
    let scenes = settings
        .scenes
        .iter()
        .take(MAX_SCENE_HOTKEYS)
        .enumerate()
        .map(|(i, scene)| {
            let keys = scene.hotkey.as_deref().map(parts).unwrap_or_default();
            let registered = ok.scenes.get(i).copied().unwrap_or(true);
            row(HOTKEY_SCENE_BASE + i as i32, crate::play::scene_name(scene), keys, registered, false)
        })
        .collect();
    let pin = &settings.pin;
    let windows = vec![row(HOTKEY_PIN, i18n::t("pin.title"), parts(&pin.hotkey), ok.pin, !pin.enabled)];
    (sound, scenes, windows)
}

/// The card's line: how many combinations there are, or how many another program took.
fn summary(groups: &[&[KeyRow]]) -> (String, bool) {
    let rows = groups.iter().flat_map(|g| g.iter());
    let (set, taken) =
        rows.fold((0, 0), |(set, taken), r| (set + usize::from(r.keys.row_count() > 0), taken + usize::from(r.taken)));
    if taken > 0 {
        (i18n::tv("keys.summary.taken", &[("count", &taken.to_string())]), true)
    } else {
        (i18n::tv("keys.summary", &[("count", &set.to_string())]), false)
    }
}

pub fn fill(ui: &MainWindow) {
    let app = state::app();
    // The engine check may register the combinations again: before the results are read.
    let sound_available = app.sound_available();
    let settings = app.settings().clone();
    let ok = Registered {
        sound: app.hotkeys_ok(),
        scenes: settings.scenes.iter().map(|s| app.scene_hotkey_ok(&s.id)).collect(),
        pin: app.pin_hotkey_ok(),
    };
    let (sound, scenes, windows) = rows(&settings, &ok);
    let shown_sound: &[KeyRow] = if sound_available { &sound } else { &[] };
    let (line, bad) = summary(&[shown_sound, &scenes, &windows]);
    let keys = ui.global::<Keys>();
    PAGE.with_borrow(|p| {
        keys.set_open(p.open);
        keys.set_capturing(p.capturing.unwrap_or(-1));
        keys.set_status(p.status.as_str().into());
    });
    keys.set_sound_available(sound_available);
    keys.set_sound_enabled(settings.sound.hotkeys_enabled);
    keys.set_sound(ModelRc::new(VecModel::from(sound)));
    keys.set_scenes(ModelRc::new(VecModel::from(scenes)));
    keys.set_windows(ModelRc::new(VecModel::from(windows)));
    keys.set_summary(line.into());
    keys.set_summary_bad(bad);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_registered(settings: &Settings) -> Registered {
        Registered { sound: [true; HOTKEYS], scenes: vec![true; settings.scenes.len()], pin: true }
    }

    #[test]
    fn row_ids_are_the_registered_ones() {
        assert_eq!(slot(0), Some(Slot::Sound(0)));
        assert_eq!(slot(3), Some(Slot::Sound(3)));
        assert_eq!(slot(4), None);
        assert_eq!(slot(HOTKEY_PIN), Some(Slot::Pin));
        assert_eq!(slot(HOTKEY_SCENE_BASE + 2), Some(Slot::Scene(2)));
        assert_eq!(slot(HOTKEY_SCENE_BASE + MAX_SCENE_HOTKEYS as i32), None);
        assert_eq!(slot(-1), None);
    }

    #[test]
    fn rows_cover_sound_scenes_and_windows() {
        let mut settings = Settings::default();
        settings.scenes[0].hotkey = Some("ctrl+alt+g".into());
        let (sound, scenes, windows) = rows(&settings, &all_registered(&settings));
        assert_eq!(sound.len(), HOTKEYS);
        assert_eq!(sound.iter().map(|r| r.id).collect::<Vec<_>>(), [0, 1, 2, 3]);
        assert!(sound.iter().all(|r| !r.dimmed && !r.taken));
        assert_eq!(scenes.len(), settings.scenes.len());
        assert_eq!(scenes[0].id, HOTKEY_SCENE_BASE);
        assert_eq!(scenes[0].keys.row_count(), 3);
        // A scene without a combination: no keys (and so no clear button).
        assert_eq!(scenes[1].keys.row_count(), 0);
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].id, HOTKEY_PIN);
    }

    #[test]
    fn turned_off_combinations_are_greyed_and_never_taken() {
        let mut settings = Settings::default();
        settings.sound.hotkeys_enabled = false;
        settings.pin.enabled = false;
        let none = Registered { sound: [false; HOTKEYS], scenes: Vec::new(), pin: false };
        let (sound, _, windows) = rows(&settings, &none);
        assert!(sound.iter().chain(&windows).all(|r| r.dimmed && !r.taken));
    }

    #[test]
    fn a_removed_combination_has_no_keys_and_is_never_taken() {
        let mut settings = Settings::default();
        settings.sound.hotkey_bypass = String::new();
        settings.pin.hotkey = String::new();
        // Registration skips an empty combination, so it is "not registered".
        let none = Registered { sound: [false; HOTKEYS], scenes: vec![false; settings.scenes.len()], pin: false };
        let (sound, scenes, windows) = rows(&settings, &none);
        assert_eq!(sound[2].keys.row_count(), 0);
        assert!(!sound[2].taken);
        assert_eq!(windows[0].keys.row_count(), 0);
        assert!(!windows[0].taken);
        assert!(scenes.iter().all(|r| !r.taken));
        // The ones that are set and did not register are taken.
        assert!(sound[0].taken);
        assert_eq!(parts(""), Vec::<SharedString>::new());
    }

    #[test]
    fn the_summary_counts_combinations_or_taken_ones() {
        let mut settings = Settings::default();
        settings.scenes[0].hotkey = Some("ctrl+alt+g".into());
        let (sound, scenes, windows) = rows(&settings, &all_registered(&settings));
        let (line, bad) = summary(&[&sound, &scenes, &windows]);
        assert!(!bad);
        assert!(line.contains('6'), "{line}");
        // Without the engine the sound group is not shown and not counted.
        let (line, _) = summary(&[&[], &scenes, &windows]);
        assert!(line.contains('2'), "{line}");

        let mut taken = all_registered(&settings);
        taken.pin = false;
        let (sound, scenes, windows) = rows(&settings, &taken);
        let (line, bad) = summary(&[&sound, &scenes, &windows]);
        assert!(bad);
        assert!(line.contains('1'), "{line}");
    }
}
