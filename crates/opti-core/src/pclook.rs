//! The colours of the PC on the live Home: the light and the body of its four parts, and the ready sets.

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

/// The colours of the PC with this eye on its pump, until the user picks other ones: the light of the eye, and
/// its second colour on the memory.
pub fn of_eye(id: &str) -> PcLook {
    let lit = |a: u32, b: u32, ram: u32| {
        let mut look = PcLook([Paint { light: [rgb(a), rgb(b)], ..Paint::default() }; 4]);
        look.0[RAM].light = [rgb(ram); 2];
        look
    };
    match id {
        "tide" => lit(0x6fe3ff, 0x1f7dff, 0xff8a5c),
        "flower" => lit(0xff8f80, 0xff1f3d, 0xff5a50),
        "dawn" => lit(0xffc15e, 0xff4a2a, 0xffa94d),
        "eclipse" => lit(0xc79bff, 0x6a2cff, 0xffcf7a),
        "wings" => lit(0xb6ff9e, 0x0fc98f, 0xffd66b),
        "shutter" => {
            let mut look = lit(0xffffff, 0xffffff, 0xffffff);
            look.0[RAM].body = Some(BLACK);
            look
        }
        _ => PcLook::default(),
    }
}

/// The ready sets: id (its name is the text `colors.set.<id>`) and the look.
pub fn sets() -> [(&'static str, PcLook); 6] {
    let all = |on, a: u32, b: u32, bodies: [Option<Rgb>; 4]| {
        PcLook(bodies.map(|body| Paint { on, light: [rgb(a), rgb(b)], body }))
    };
    let dark = [None, None, Some(BLACK), None];
    [
        ("aurora", PcLook::default()),
        ("snow", all(true, 0xc9f1ff, 0x3f8bff, [Some(WHITE); 4])),
        ("heat", all(true, 0xff4b3a, 0xff9a2e, dark)),
        ("mint", all(true, 0x4df08a, 0x38e6ff, [Some(WHITE), Some(WHITE), Some(WHITE), Some(GRAPHITE)])),
        ("steel", all(true, 0xffe9cf, 0xffe9cf, [Some(GRAPHITE), Some(SILVER), Some(SILVER), Some(GRAPHITE)])),
        ("quiet", all(false, 0x38e6ff, 0xff3cc0, dark)),
    ]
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
    fn every_set_survives_saving() {
        for (id, look) in sets() {
            let text = serde_json::to_string(&look).expect("json");
            assert_eq!(serde_json::from_str::<PcLook>(&text).expect(&text), look, "{id}");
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
