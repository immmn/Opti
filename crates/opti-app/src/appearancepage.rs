//! "Appearance" page: theme, light/dark mode, menu, language, motion, and how Opti starts (with
//! Windows, the splash).
//!
//! Every choice is saved and applied at once (`ui::refresh`): the whole window is the preview.

use crate::{state, ui, Appearance, MainWindow, ThemeTile};
use opti_core::settings::{Motion, NavMode};
use opti_core::{i18n, themes};
use slint::{ComponentHandle, ModelRc, VecModel};

/// Motion choices in the order of the page's pills; "auto" leaves the level to the PC tier.
const MOTIONS: [(&str, Option<Motion>); 3] =
    [("auto", None), ("off", Some(Motion::Off)), ("transitions", Some(Motion::Transitions))];

fn motion_id(motion: Option<Motion>) -> &'static str {
    MOTIONS.iter().find(|(_, m)| *m == motion).map_or("auto", |(id, _)| id)
}

/// The setting for a pill; an unknown id is "auto".
fn motion_of(id: &str) -> Option<Motion> {
    MOTIONS.iter().find(|(m, _)| *m == id).and_then(|(_, m)| *m)
}

/// This exe, as Windows should start it.
fn this_exe() -> String {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Saves a change and shows it.
fn change(apply: impl FnOnce(&mut opti_core::settings::Settings)) {
    state::app().update_settings(apply);
    ui::refresh();
}

pub fn connect(ui: &MainWindow) {
    let page = ui.global::<Appearance>();
    page.on_pick_theme(|id| {
        if themes::THEMES.contains(&id.as_str()) {
            change(|s| s.palette = id.to_string());
        }
    });
    page.on_set_theme(|theme| ui::set_theme(&theme));
    // Standard theme and menu; the light or dark mode and the language stay.
    page.on_reset(|| {
        change(|s| {
            s.palette = themes::THEMES[0].into();
            s.nav_expanded = false;
            s.nav_mode = None;
        })
    });
    page.on_set_nav_mode(|id| {
        if let Some(mode) = NavMode::from_id(&id) {
            change(|s| s.nav_mode = Some(mode));
        }
    });
    page.on_set_motion(|id| change(|s| s.motion = motion_of(&id)));
    page.on_set_lang(|lang| ui::set_language(&lang));
    page.on_set_splash(|on| change(|s| s.splash = on));
    // The registry is the setting: the switch shows what Windows will do, also after a change
    // made in Task Manager or on the "Startup" page.
    page.on_set_autostart(|on| {
        if let Err(code) = opti_win::startup::set_self(&this_exe(), on) {
            state::log(&format!("autostart: set {on} failed, error {code}"));
        }
        ui::refresh();
    });
    page.set_version(concat!("Opti ", env!("CARGO_PKG_VERSION")).into());
    page.on_open_folder(|| {
        opti_win::system::open(&state::data_dir().to_string_lossy());
    });
}

pub fn fill(ui: &MainWindow) {
    let settings = state::app().settings().clone();
    let dark = !ui::light_theme();
    let tiles: Vec<ThemeTile> = themes::THEMES
        .iter()
        .map(|id| {
            let p = themes::palette(id, dark);
            ThemeTile {
                id: (*id).into(),
                name: i18n::t(&format!("appearance.theme.{id}")).into(),
                bg: ui::slint_color(&p.bg),
                bg_2: ui::slint_color(&p.bg_2),
                rail: ui::slint_color(&p.rail),
                card: ui::slint_color(&p.card),
                card_2: ui::slint_color(&p.raised),
                accent: ui::slint_color(&p.invert),
            }
        })
        .collect();
    let page = ui.global::<Appearance>();
    page.set_tiles(ModelRc::new(VecModel::from(tiles)));
    // An unknown palette id is shown as the standard theme, so the standard tile is selected.
    let palette =
        if themes::THEMES.contains(&settings.palette.as_str()) { settings.palette.as_str() } else { "standard" };
    page.set_palette(palette.into());
    let mode = match settings.theme.as_str() {
        "light" | "auto" => settings.theme.as_str(),
        _ => "dark",
    };
    page.set_mode(mode.into());
    let nav = settings.nav().id();
    page.set_nav_mode(nav.into());
    page.set_nav_note(i18n::t(&format!("appearance.menu.{nav}.note")).into());
    let motion = motion_id(settings.motion);
    page.set_motion(motion.into());
    page.set_motion_note(i18n::t(&format!("appearance.motion.{motion}.note")).into());
    page.set_lang(i18n::language().into());
    page.set_splash(settings.splash);
    page.set_autostart(opti_win::startup::self_enabled(&this_exe()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_motion_is_no_setting() {
        assert_eq!(motion_of("auto"), None);
        assert_eq!(motion_id(None), "auto");
        assert_eq!(motion_of("fast"), None);
        for (id, motion) in MOTIONS {
            assert_eq!(motion_of(id), motion);
            assert_eq!(motion_id(motion), id);
        }
    }
}
