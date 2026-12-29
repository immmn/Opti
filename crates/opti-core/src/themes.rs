//! Colour palettes of the window (`data/themes.json`): one for each eye, in a light and a dark mode. Made by
//! `docs/design/eye-variants/eyethemes.py`.
//!
//! Every token has the name of the matching token in `ui/theme.slint`. Colours are `#rrggbb` or
//! `#rrggbbaa`. `radius` is the corner radius of cards; controls are pills.

use crate::settings::EYES;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

const THEMES_JSON: &str = include_str!("../../../data/themes.json");

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Palette {
    /// The ends of the backdrop gradient and of its two waves (`backdrop.rs`), where text can lie on them.
    pub bg: String,
    pub bg_2: String,
    pub wave_1: String,
    pub wave_2: String,
    pub card: String,
    pub raised: String,
    pub hover: String,
    pub track: String,
    pub knob: String,
    pub border: String,
    pub outline: String,
    pub text: String,
    pub text_2: String,
    pub text_3: String,
    /// Text drawn straight on the window backdrop (page headers, the splash), not on a card;
    /// `bg-text-2` is the dim line (it takes the place of `text-3` there).
    pub bg_text: String,
    pub bg_text_2: String,
    /// Scroll bars drawn on the backdrop beside the cards ("Стан ПК", "Мережа").
    pub bg_text_3: String,
    pub invert: String,
    pub invert_text: String,
    pub disabled_fill: String,
    pub disabled_knob: String,
    pub ring_1: String,
    pub ring_2: String,
    pub ring_3: String,
    pub ring_lit: String,
    pub ok: String,
    pub bad: String,
    pub warn: String,
    pub rail: String,
    pub rail_text: String,
    pub rail_text_2: String,
    pub rail_active: String,
    /// Inactive rail icons.
    pub rail_text_3: String,
    /// Background of the eye tile at the top of the rail.
    pub rail_tile: String,
    pub radius: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Modes {
    light: Palette,
    dark: Palette,
}

fn all() -> &'static BTreeMap<String, Modes> {
    static ALL: OnceLock<BTreeMap<String, Modes>> = OnceLock::new();
    ALL.get_or_init(|| serde_json::from_str(THEMES_JSON).expect("data/themes.json is valid"))
}

/// Palette of an eye in the given mode; an unknown id gives that of the first one.
pub fn palette(eye: &str, dark: bool) -> Palette {
    let all = all();
    let modes = all.get(eye).or_else(|| all.get(EYES[0])).expect("the first eye has a palette");
    if dark {
        modes.dark.clone()
    } else {
        modes.light.clone()
    }
}

/// Colour with channels and alpha in `0.0..=1.0`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    /// Parses `#rrggbb` or `#rrggbbaa`.
    pub fn parse(hex: &str) -> Option<Rgba> {
        let digits = hex.strip_prefix('#')?;
        if !(digits.len() == 6 || digits.len() == 8) || !digits.is_ascii() {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).ok().map(|v| f32::from(v) / 255.0);
        let a = if digits.len() == 8 { byte(6)? } else { 1.0 };
        Some(Rgba { r: byte(0)?, g: byte(2)?, b: byte(4)?, a })
    }
}

/// `top` composited over `under` (straight alpha).
pub fn over(top: Rgba, under: Rgba) -> Rgba {
    let a = top.a + under.a * (1.0 - top.a);
    if a <= 0.0 {
        return Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };
    }
    let mix = |t: f32, u: f32| (t * top.a + u * under.a * (1.0 - top.a)) / a;
    Rgba { r: mix(top.r, under.r), g: mix(top.g, under.g), b: mix(top.b, under.b), a }
}

fn luminance(c: Rgba) -> f32 {
    let lin = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
}

/// WCAG 2.x contrast ratio of two opaque colours (alpha is ignored).
pub fn contrast(fg: Rgba, bg: Rgba) -> f32 {
    let (a, b) = (luminance(fg), luminance(bg));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(hex: &str) -> Rgba {
        Rgba::parse(hex).unwrap_or_else(|| panic!("bad colour {hex}"))
    }

    fn all_palettes() -> Vec<(String, bool, Palette)> {
        EYES.iter().flat_map(|id| [false, true].map(|dark| (id.to_string(), dark, palette(id, dark)))).collect()
    }

    #[test]
    fn every_eye_has_light_and_dark() {
        // `all()` panics on a missing token or an unknown key (deny_unknown_fields, no defaults).
        assert_eq!(all().len(), EYES.len());
        for id in EYES {
            assert!(all().contains_key(id), "{id}");
        }
        for (id, dark, p) in all_palettes() {
            let colours = [
                &p.bg,
                &p.bg_2,
                &p.wave_1,
                &p.wave_2,
                &p.card,
                &p.raised,
                &p.hover,
                &p.track,
                &p.knob,
                &p.border,
                &p.outline,
                &p.text,
                &p.text_2,
                &p.text_3,
                &p.bg_text,
                &p.bg_text_2,
                &p.bg_text_3,
                &p.invert,
                &p.invert_text,
                &p.disabled_fill,
                &p.disabled_knob,
                &p.ring_1,
                &p.ring_2,
                &p.ring_3,
                &p.ring_lit,
                &p.ok,
                &p.bad,
                &p.warn,
                &p.rail,
                &p.rail_text,
                &p.rail_text_2,
                &p.rail_active,
                &p.rail_text_3,
                &p.rail_tile,
            ];
            for hex in colours {
                assert!(Rgba::parse(hex).is_some(), "{id} dark={dark}: {hex}");
            }
            // Backdrop and text colours are opaque.
            for hex in [
                &p.bg,
                &p.bg_2,
                &p.wave_1,
                &p.wave_2,
                &p.text,
                &p.text_2,
                &p.text_3,
                &p.bg_text,
                &p.bg_text_2,
                &p.bg_text_3,
                &p.invert,
                &p.invert_text,
                &p.rail_text,
                &p.rail_text_2,
                &p.rail_text_3,
                &p.rail_tile,
            ] {
                assert!((c(hex).a - 1.0).abs() < f32::EPSILON, "{id} dark={dark}: {hex}");
            }
        }
    }

    /// The bare backdrop: both ends of the gradient and of the waves.
    fn backdrop(p: &Palette) -> [(&'static str, Rgba); 4] {
        [("bg", c(&p.bg)), ("bg-2", c(&p.bg_2)), ("wave-1", c(&p.wave_1)), ("wave-2", c(&p.wave_2))]
    }

    /// Lowest contrast of any readable pair in the palette (the dim line on the backdrop aside,
    /// see `background_text_is_readable`).
    fn min_contrast(p: &Palette) -> (f32, String) {
        let bg = c(&p.bg);
        let layers = backdrop(p);
        let mut worst = (f32::MAX, String::new());
        let mut check = |what: String, fg: &str, under: Rgba| {
            let ratio = contrast(c(fg), under);
            if ratio < worst.0 {
                worst = (ratio, what);
            }
        };
        for (name, layer) in &layers {
            // Headers and the splash sit on the bare backdrop.
            check(format!("bg-text on {name}"), &p.bg_text, *layer);
            let card = over(c(&p.card), *layer);
            for (tok, fg) in [("text", &p.text), ("text-2", &p.text_2), ("text-3", &p.text_3)] {
                check(format!("{tok} on card over {name}"), fg, card);
            }
            check(format!("invert-text on invert over {name}"), &p.invert_text, over(c(&p.invert), *layer));
            let rail = over(c(&p.rail), *layer);
            check(format!("rail-text on rail over {name}"), &p.rail_text, rail);
            check(format!("rail-text-2 on rail over {name}"), &p.rail_text_2, rail);
            // Inactive rail icons are held to the body-text bar as well, though they are icons.
            check(format!("rail-text-3 on rail over {name}"), &p.rail_text_3, rail);
            check(format!("rail-text on rail-tile over {name}"), &p.rail_text, over(c(&p.rail_tile), rail));
            check(format!("rail-text on rail-active over {name}"), &p.rail_text, over(c(&p.rail_active), rail));
        }
        // Text on the raised and hover fills sits on top of the card.
        let card = over(c(&p.card), bg);
        for (tok, fill) in [("raised", &p.raised), ("hover", &p.hover)] {
            let surface = over(c(fill), card);
            check(format!("text on {tok}"), &p.text, surface);
            check(format!("text-2 on {tok}"), &p.text_2, surface);
        }
        worst
    }

    #[test]
    fn text_is_readable() {
        for (id, dark, p) in all_palettes() {
            let (ratio, what) = min_contrast(&p);
            eprintln!("{id} dark={dark}: min {ratio:.2} ({what})");
            assert!(ratio >= 4.5, "{id} dark={dark}: {what} = {ratio:.2}");
            // The description of the preset that plays: 80 % `invert-text`, the rest `invert`.
            let invert = over(c(&p.invert), c(&p.bg));
            let ratio = contrast(over(Rgba { a: 0.8, ..c(&p.invert_text) }, invert), invert);
            assert!(ratio >= 4.5, "{id} dark={dark}: description on invert = {ratio:.2}");
        }
    }

    /// The dim line on the backdrop (the Windows version under the Home greeting).
    #[test]
    fn background_text_is_readable() {
        for (id, dark, p) in all_palettes() {
            for (name, layer) in backdrop(&p) {
                let ratio = contrast(c(&p.bg_text_2), layer);
                assert!(ratio >= 4.5, "{id} dark={dark}: bg-text-2 on {name} = {ratio:.2}");
            }
        }
    }

    /// Scroll bars on the backdrop are UI parts, not text: 3:1 (WCAG 1.4.11) on every backdrop layer.
    #[test]
    fn scrollbars_on_backdrop_are_visible() {
        for (id, dark, p) in all_palettes() {
            for (name, layer) in backdrop(&p) {
                let ratio = contrast(c(&p.bg_text_3), layer);
                assert!(ratio >= 3.0, "{id} dark={dark}: bg-text-3 on {name} = {ratio:.2}");
            }
        }
    }

    #[test]
    fn unknown_eye_is_the_first_one() {
        assert_eq!(palette("nope", true), palette(EYES[0], true));
        assert_ne!(palette("wings", true), palette(EYES[0], true));
    }

    #[test]
    fn colour_helpers() {
        assert_eq!(Rgba::parse("#ff000080").map(|c| (c.r, c.a > 0.49 && c.a < 0.51)), Some((1.0, true)));
        assert!(Rgba::parse("ff0000").is_none() && Rgba::parse("#ff00").is_none() && Rgba::parse("#gg0000").is_none());
        let (white, black) = (c("#ffffff"), c("#000000"));
        assert!((contrast(white, black) - 21.0).abs() < 0.01);
        assert_eq!(over(c("#ff0000"), white), c("#ff0000"));
        let half = over(c("#00000080"), white);
        assert!((half.r - 0.498).abs() < 0.01 && (half.a - 1.0).abs() < 1e-6);
    }
}
