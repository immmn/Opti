//! Шумоприглушення мікрофона: рівень, що вибирає користувач.

use super::apo::number;
use serde::{Deserialize, Serialize};

/// Наскільки сильно глушити все, що не схоже на голос.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    #[default]
    Off,
    Light,
    Medium,
    Strong,
}

/// Тека плагінів у теці встановлення Equalizer APO: відносний шлях `Library` у рядку
/// `VSTPlugin:` рахується від неї.
pub const VST_DIR: &str = "VSTPlugins";
/// Підтека [`VST_DIR`], куди Opti кладе плагін шумоприглушення.
pub const PLUGIN_DIR: &str = "Opti";
/// Файл плагіна (RNNoise) усередині `PLUGIN_DIR` — так стерео-VST2-DLL зветься й в архіві v1.10
/// (перевірено 16.11.2026, див. `denoiseplugin::DLL_IN_ZIP`).
pub const PLUGIN_FILE: &str = "rnnoise_stereo.dll";

impl Level {
    /// Поріг голосової активності для плагіна; `None` — шумоприглушення вимкнене.
    pub fn threshold(self) -> Option<f32> {
        match self {
            Level::Off => None,
            Level::Light => Some(0.50),
            Level::Medium => Some(0.80),
            Level::Strong => Some(0.92),
        }
    }
}

/// Стан плагіна у форматі JUCE `copyXmlToBinary`.
pub fn chunk(threshold: f32) -> Vec<u8> {
    let xml = format!(
        concat!(
            r#"<?xml version="1.0" encoding="UTF-8"?> <RNNoise>"#,
            r#"<PARAM id="vad_threshold" value="{}"/>"#,
            r#"<PARAM id="vad_grace_period" value="20"/>"#,
            r#"<PARAM id="vad_retroactive_grace_period" value="0"/></RNNoise>"#
        ),
        number(f64::from(threshold))
    );
    let mut bytes = Vec::with_capacity(xml.len() + 9);
    bytes.extend_from_slice(&0x2132_4356u32.to_le_bytes());
    bytes.extend_from_slice(&(xml.len() as u32).to_le_bytes());
    bytes.extend_from_slice(xml.as_bytes());
    bytes.push(0);
    bytes
}

/// Рядок `VSTPlugin:` для config.txt Equalizer APO; `None` для `Off`.
pub fn config_line(level: Level) -> Option<String> {
    let threshold = level.threshold()?;
    Some(format!(r#"VSTPlugin: Library "{PLUGIN_DIR}\{PLUGIN_FILE}" ChunkData "{}""#, base64(&chunk(threshold))))
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        let n = group.iter().enumerate().fold(0u32, |acc, (i, &b)| acc | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= group.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(text: &str) -> Vec<u8> {
        const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = Vec::new();
        let (mut acc, mut bits) = (0u32, 0);
        for c in text.bytes().filter(|&c| c != b'=') {
            let v = ALPHABET.iter().position(|&a| a == c).expect("символ base64") as u32;
            acc = (acc << 6) | v;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((acc >> bits) as u8);
                acc &= (1 << bits) - 1;
            }
        }
        out
    }

    #[test]
    fn chunk_has_juce_header() {
        let bytes = chunk(0.8);
        assert_eq!(bytes[..4], [0x56, 0x43, 0x32, 0x21]);
        let len = u32::from_le_bytes(bytes[4..8].try_into().expect("4 байти")) as usize;
        assert_eq!(bytes.len(), 8 + len + 1);
        assert_eq!(*bytes.last().expect("не порожній"), 0);
        let xml = std::str::from_utf8(&bytes[8..8 + len]).expect("UTF-8");
        assert!(xml.contains(r#"vad_threshold" value="0.8""#), "{xml}");
    }

    #[test]
    fn off_writes_no_plugin() {
        assert_eq!(config_line(Level::Off), None);
    }

    #[test]
    fn config_line_is_one_safe_line() {
        let line = config_line(Level::Strong).expect("є рядок");
        assert!(!line.contains('\n') && !line.contains('\r'));
        let prefix = r#"VSTPlugin: Library "Opti\rnnoise_stereo.dll" ChunkData ""#;
        let data = line.strip_prefix(prefix).expect("префікс");
        let data = data.strip_suffix('"').expect("закриваюча лапка");
        assert!(!data.contains('"'));
        assert_eq!(decode(data), chunk(0.92));
    }

    #[test]
    fn base64_matches_known_vectors() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
    }
}
