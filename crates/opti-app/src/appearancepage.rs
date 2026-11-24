//! "Appearance" page: theme, light/dark mode, shape, menu, motion, language and the launch splash.
//!
//! Every choice is saved and applied at once (`ui::refresh`): the whole window is the preview.
//! Pages that read the motion level (Disk, the network graph) take the new one on their next fill.

use crate::{state, ui, Appearance, MainWindow, ThemeTile};
use opti_core::settings::{Motion, Shape};
use opti_core::{i18n, themes};
use slint::{ComponentHandle, ModelRc, VecModel};

/// Motion choices in the order of the page's pills; "auto" leaves the level to the PC tier.
const MOTIONS: [(&str, Option<Motion>); 4] = [
    ("auto", None),
    ("off", Some(Motion::Off)),
    ("transitions", Some(Motion::Transitions)),
    ("live", Some(Motion::Live)),
];

fn motion_id(motion: Option<Motion>) -> &'static str {
    MOTIONS.iter().find(|(_, m)| *m == motion).map_or("auto", |(id, _)| id)
}

/// The setting for a pill; an unknown id is "auto".
fn motion_of(id: &str) -> Option<Motion> {
    MOTIONS.iter().find(|(m, _)| *m == id).and_then(|(_, m)| *m)
}

fn shape_id(shape: Shape) -> &'static str {
    match shape {
        Shape::Standard => "standard",
        Shape::Sample => "sample",
    }
}

fn shape_of(id: &str) -> Shape {
    if id == "sample" {
        Shape::Sample
    } else {
        Shape::Standard
    }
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
    page.on_set_dark(ui::set_dark);
    // Standard theme, shape and rail; the mode and the language stay.
    page.on_reset(|| {
        change(|s| {
            s.palette = themes::THEMES[0].into();
            s.shape = Shape::Standard;
            s.nav_expanded = false;
        })
    });
    page.on_set_shape(|id| change(|s| s.shape = shape_of(&id)));
    page.on_set_expanded(|on| change(|s| s.nav_expanded = on));
    page.on_set_motion(|id| change(|s| s.motion = motion_of(&id)));
    page.on_set_lang(|lang| ui::set_language(&lang));
    page.on_set_splash(|on| change(|s| s.splash = on));
}

pub fn fill(ui: &MainWindow) {
    let settings = state::app().settings().clone();
    let dark = settings.theme != "light";
    let tiles: Vec<ThemeTile> = themes::THEMES
        .iter()
        .map(|id| {
            let p = themes::palette(id, dark);
            ThemeTile {
                id: (*id).into(),
                name: i18n::t(&format!("appearance.theme.{id}")).into(),
                bg: ui::slint_color(&p.bg),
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
    page.set_dark(dark);
    page.set_shape(shape_id(settings.shape).into());
    page.set_expanded(settings.nav_expanded);
    let motion = motion_id(settings.motion);
    page.set_motion(motion.into());
    page.set_motion_note(i18n::t(&format!("appearance.motion.{motion}.note")).into());
    page.set_lang(i18n::language().into());
    page.set_splash(settings.splash);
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

    #[test]
    fn shape_ids_round_trip() {
        for shape in [Shape::Standard, Shape::Sample] {
            assert_eq!(shape_of(shape_id(shape)), shape);
        }
        assert_eq!(shape_of("round"), Shape::Standard);
    }
}
