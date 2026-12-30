//! The colours of the PC on the live Home: the light and the body of its four parts.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Ids in `settings.json`, in the order of `PcLook`.
pub const PARTS: [&str; 4] = ["cooler", "gpu", "ram", "board"];
pub const COOLER: usize = 0;
pub const GPU: usize = 1;
pub const RAM: usize = 2;
pub const BOARD: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Rgb(pub [u8; 3]);

impl Rgb {
    /// `#rrggbb`, with the `#` or without it.
    pub fn parse(text: &str) -> Option<Rgb> {
        let hex = text.trim().trim_start_matches('#');
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let n = u32::from_str_radix(hex, 16).ok()?;
        Some(Rgb([(n >> 16) as u8, (n >> 8) as u8, n as u8]))
    }
}

impl std::fmt::Display for Rgb {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let [r, g, b] = self.0;
        write!(f, "#{r:02x}{g:02x}{b:02x}")
    }
}

impl From<Rgb> for String {
    fn from(c: Rgb) -> String {
        c.to_string()
    }
}

impl TryFrom<String> for Rgb {
    type Error = String;
    fn try_from(text: String) -> Result<Rgb, String> {
        Rgb::parse(&text).ok_or(text)
    }
}

const fn rgb(hex: u32) -> Rgb {
    Rgb([(hex >> 16) as u8, (hex >> 8) as u8, hex as u8])
}

/// The two ends of the light the model was rendered with.
pub const AURORA: [Rgb; 2] = [rgb(0x38e6ff), rgb(0xff3cc0)];
pub const BLACK: Rgb = rgb(0x1b1f26);
pub const GRAPHITE: Rgb = rgb(0x4a505a);
pub const SILVER: Rgb = rgb(0xb9c0c9);
pub const WHITE: Rgb = rgb(0xf1f3f6);

/// The colours of one part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Paint {
    pub on: bool,
    /// The light runs from the first colour to the second; the same twice is one colour.
    pub light: [Rgb; 2],
    /// `None` — as rendered: black, and the memory black and white.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Rgb>,
}

impl Default for Paint {
    fn default() -> Self {
        Paint { on: true, light: AURORA, body: None }
    }
}

/// How the parts look, in the order of `PARTS`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PcLook(pub [Paint; 4]);

impl PcLook {
    pub fn is_default(&self) -> bool {
        *self == PcLook::default()
    }
}

impl Serialize for PcLook {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_map(PARTS.iter().zip(&self.0).filter(|(_, p)| **p != Paint::default()))
    }
}

/// A broken part looks as rendered; the rest of the settings file survives.
impl<'de> Deserialize<'de> for PcLook {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> Result<PcLook, D::Error> {
        let value = Value::deserialize(de)?;
        let parts = value.as_object().cloned().unwrap_or_else(Map::new);
        let paint = |id: &str| serde_json::from_value(parts.get(id)?.clone()).ok();
        Ok(PcLook(PARTS.map(|id| paint(id).unwrap_or_default())))
    }
}

/// The colours of the PC with this eye on its pump, until the user picks other ones: every part has the light of
/// the eye and a body that goes with it.
pub fn of_eye(id: &str) -> PcLook {
    // The bodies are in the order of `PARTS`.
    let dressed = |a: u32, b: u32, bodies: [u32; 4]| {
        PcLook(bodies.map(|body| Paint { on: true, light: [rgb(a), rgb(b)], body: Some(rgb(body)) }))
    };
    match id {
        "tide" => dressed(0x6fe3ff, 0x1f7dff, [0xeef2f7, 0xf1f3f6, 0xf1f3f6, 0xc9d3de]),
        "flower" => dressed(0xff8f80, 0xff1f3d, [0x5c1826, 0x86202f, 0xd9c3c4, 0x2a161b]),
        "dawn" => dressed(0xffc15e, 0xff4a2a, [0xe8d5bb, 0xefe0c9, 0xe8d5bb, 0x4b3a30]),
        "eclipse" => dressed(0xc79bff, 0x6a2cff, [0x43327c, 0x5f47a8, 0xcfc8ea, 0x251c40]),
        "wings" => dressed(0xb6ff9e, 0x0fc98f, [0x1a5544, 0x237a5e, 0xcfe3d6, 0x15291f]),
        "shutter" => dressed(0xffffff, 0xffffff, [0x8d939b, 0xc3c8ce, 0x1b1f26, 0x2a2e34]),
        _ => PcLook::default(),
    }
}

/// Colours to pick for the light: the text key's end and the colour.
pub const LIGHTS: [(&str, Rgb); 11] = [
    ("cyan", rgb(0x38e6ff)),
    ("blue", rgb(0x3f8bff)),
    ("violet", rgb(0x8a45ff)),
    ("pink", rgb(0xff3cc0)),
    ("red", rgb(0xff4b3a)),
    ("orange", rgb(0xff9a2e)),
    ("yellow", rgb(0xffd83a)),
    ("green", rgb(0x4df08a)),
    ("cold", rgb(0xc9f1ff)),
    ("warm", rgb(0xffe9cf)),
    ("white", rgb(0xffffff)),
];

/// The same for the body.
pub const BODIES: [(&str, Rgb); 4] = [("black", BLACK), ("graphite", GRAPHITE), ("silver", SILVER), ("white", WHITE)];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_reads_back_as_written() {
        assert_eq!(Rgb::parse("#38E6ff"), Some(AURORA[0]));
        assert_eq!(Rgb::parse(" ff3cc0 "), Some(AURORA[1]));
        assert_eq!(AURORA[0].to_string(), "#38e6ff");
        for bad in ["", "#fff", "#38e6fg", "#38e6ff0", "привіт", "+8e6ff"] {
            assert_eq!(Rgb::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn every_look_survives_saving() {
        let mut own = of_eye("wings");
        own.0[GPU] = Paint { on: false, body: Some(WHITE), ..own.0[GPU] };
        for look in crate::settings::EYES.map(of_eye).into_iter().chain([own]) {
            let text = serde_json::to_string(&look).expect("json");
            assert_eq!(serde_json::from_str::<PcLook>(&text).expect(&text), look, "{text}");
        }
        assert_eq!(serde_json::to_string(&PcLook::default()).expect("json"), "{}");
    }

    #[test]
    fn every_eye_has_colours_of_its_own() {
        let looks = crate::settings::EYES.map(of_eye);
        assert!(looks[0].is_default());
        for (i, look) in looks.iter().enumerate() {
            assert!(looks[..i].iter().all(|other| other != look), "{}", crate::settings::EYES[i]);
        }
    }

    #[test]
    fn a_broken_part_does_not_break_the_others() {
        let text = r##"{"gpu":{"on":true,"light":["#ff0000","#00ff00"],"body":"#ffffff"},"ram":{"on":1},"board":7}"##;
        let look: PcLook = serde_json::from_str(text).expect("lenient");
        assert_eq!(look.0[GPU].body, Some(Rgb([255; 3])));
        for part in [COOLER, RAM, BOARD] {
            assert_eq!(look.0[part], Paint::default());
        }
        assert!(serde_json::from_str::<PcLook>("[1]").expect("lenient").is_default());
    }
}
