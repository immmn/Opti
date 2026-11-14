//! Розбір комбінацій клавіш на кшталт `ctrl+alt+.`.
//!
//! Коди клавіш — віртуальні коди Windows (це просто числа, тож модуль лишається
//! незалежним від системи й тестується будь-де).

/// Прапорці модифікаторів у тому вигляді, в якому їх чекає `RegisterHotKey`.
pub const MOD_ALT: u32 = 0x1;
pub const MOD_CONTROL: u32 = 0x2;
pub const MOD_SHIFT: u32 = 0x4;
pub const MOD_WIN: u32 = 0x8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Combo {
    pub modifiers: u32,
    /// Віртуальний код основної клавіші.
    pub vk: u32,
    /// Як показати основну клавішу користувачу: `.`, `F9`, `PgDn`.
    pub key_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComboError {
    Empty,
    /// Без Ctrl/Alt/Shift/Win комбінація перехоплювала б звичайний набір тексту.
    NoModifier,
    NoKey,
    UnknownKey(String),
    TwoKeys,
}

const NAMED: &[(&str, u32, &str)] = &[
    ("left", 0x25, "←"),
    ("up", 0x26, "↑"),
    ("right", 0x27, "→"),
    ("down", 0x28, "↓"),
    ("pageup", 0x21, "PgUp"),
    ("pgup", 0x21, "PgUp"),
    ("pagedown", 0x22, "PgDn"),
    ("pgdn", 0x22, "PgDn"),
    ("end", 0x23, "End"),
    ("home", 0x24, "Home"),
    ("insert", 0x2D, "Ins"),
    ("delete", 0x2E, "Del"),
    ("space", 0x20, "Space"),
    ("tab", 0x09, "Tab"),
    ("enter", 0x0D, "Enter"),
    ("esc", 0x1B, "Esc"),
    ("plus", 0xBB, "="),
    ("=", 0xBB, "="),
    ("-", 0xBD, "-"),
    (",", 0xBC, ","),
    (".", 0xBE, "."),
    ("/", 0xBF, "/"),
    (";", 0xBA, ";"),
    ("'", 0xDE, "'"),
    ("[", 0xDB, "["),
    ("]", 0xDD, "]"),
    ("\\", 0xDC, "\\"),
    ("`", 0xC0, "`"),
];

fn key(name: &str) -> Option<(u32, String)> {
    if let Some(&(_, vk, label)) = NAMED.iter().find(|(n, _, _)| *n == name) {
        return Some((vk, label.to_string()));
    }
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.clone().next()) {
        if c.is_ascii_alphanumeric() {
            let upper = c.to_ascii_uppercase();
            return Some((upper as u32, upper.to_string()));
        }
    }
    if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
        if (1..=24).contains(&n) {
            return Some((0x70 + n - 1, format!("F{n}")));
        }
    }
    None
}

/// Розбирає текст комбінації. Регістр і пробіли неважливі.
pub fn parse(text: &str) -> Result<Combo, ComboError> {
    let text = text.trim().to_lowercase();
    if text.is_empty() {
        return Err(ComboError::Empty);
    }
    let mut modifiers = 0;
    let mut main: Option<(u32, String)> = None;
    for part in text.split('+').map(str::trim) {
        match part {
            "ctrl" | "control" => modifiers |= MOD_CONTROL,
            "alt" => modifiers |= MOD_ALT,
            "shift" => modifiers |= MOD_SHIFT,
            "win" | "super" => modifiers |= MOD_WIN,
            "" => return Err(ComboError::NoKey),
            other => {
                if main.is_some() {
                    return Err(ComboError::TwoKeys);
                }
                main = Some(key(other).ok_or_else(|| ComboError::UnknownKey(other.to_string()))?);
            }
        }
    }
    let (vk, key_label) = main.ok_or(ComboError::NoKey)?;
    if modifiers == 0 {
        return Err(ComboError::NoModifier);
    }
    Ok(Combo { modifiers, vk, key_label })
}

/// Чи обидві комбінації однакові (регістр і пробіли не враховуються).
/// Якщо хоч одна не розбирається, вони не можуть збігтися.
pub fn same(a: &str, b: &str) -> bool {
    match (parse(a), parse(b)) {
        (Ok(a), Ok(b)) => (a.modifiers, a.vk) == (b.modifiers, b.vk),
        _ => false,
    }
}

/// Ім'я клавіші за її віртуальним кодом — те, що розуміє [`parse`].
fn key_name(vk: u32) -> Option<String> {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(vk).map(|c| c.to_ascii_lowercase().to_string()),
        0x70..=0x87 => Some(format!("f{}", vk - 0x70 + 1)),
        _ => {
            // Для однієї клавіші може бути кілька імен («plus» і «=»): беремо те, що збігається з підписом.
            let named: Vec<_> = NAMED.iter().filter(|(_, code, _)| *code == vk).collect();
            named.iter().find(|(name, _, label)| name == label).or(named.first()).map(|(name, _, _)| name.to_string())
        }
    }
}

/// Текст комбінації з модифікаторів і коду клавіші, наприклад `ctrl+alt+.`.
/// Для перехоплення комбінації з клавіатури: код не залежить від розкладки.
pub fn from_vk(modifiers: u32, vk: u32) -> Result<String, ComboError> {
    let key = key_name(vk).ok_or_else(|| ComboError::UnknownKey(format!("0x{vk:02X}")))?;
    let mut parts = Vec::new();
    for (flag, name) in [(MOD_CONTROL, "ctrl"), (MOD_ALT, "alt"), (MOD_SHIFT, "shift"), (MOD_WIN, "win")] {
        if modifiers & flag != 0 {
            parts.push(name.to_string());
        }
    }
    if parts.is_empty() {
        return Err(ComboError::NoModifier);
    }
    parts.push(key);
    Ok(parts.join("+"))
}

impl Combo {
    /// Клавіші комбінації по одній — для малювання «клавіш» в інтерфейсі.
    pub fn parts(&self) -> Vec<String> {
        let mut parts = Vec::new();
        for (flag, name) in [(MOD_CONTROL, "Ctrl"), (MOD_ALT, "Alt"), (MOD_SHIFT, "Shift"), (MOD_WIN, "Win")] {
            if self.modifiers & flag != 0 {
                parts.push(name.to_string());
            }
        }
        parts.push(self.key_label.clone());
        parts
    }

    pub fn display(&self) -> String {
        self.parts().join(" + ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_modifiers_and_punctuation_key() {
        let combo = parse("ctrl+alt+.").expect("коректна комбінація");
        assert_eq!(combo.modifiers, MOD_CONTROL | MOD_ALT);
        assert_eq!(combo.vk, 0xBE);
        assert_eq!(combo.display(), "Ctrl + Alt + .");
    }

    #[test]
    fn case_and_spaces_do_not_matter() {
        assert_eq!(parse(" Ctrl + Shift + F9 "), parse("ctrl+shift+f9"));
        assert_eq!(parse("ctrl+shift+f9").expect("ок").vk, 0x78);
    }

    #[test]
    fn letters_and_digits_map_to_their_codes() {
        assert_eq!(parse("win+ctrl+t").expect("ок").vk, 'T' as u32);
        assert_eq!(parse("alt+1").expect("ок").vk, '1' as u32);
    }

    #[test]
    fn named_keys_are_supported() {
        assert_eq!(parse("ctrl+alt+pagedown").expect("ок").key_label, "PgDn");
        assert_eq!(parse("ctrl+alt+right").expect("ок").vk, 0x27);
    }

    #[test]
    fn combination_without_modifier_is_rejected() {
        assert_eq!(parse("f9"), Err(ComboError::NoModifier));
    }

    #[test]
    fn broken_combinations_are_rejected() {
        assert_eq!(parse(""), Err(ComboError::Empty));
        assert_eq!(parse("ctrl+alt"), Err(ComboError::NoKey));
        assert_eq!(parse("ctrl+a+b"), Err(ComboError::TwoKeys));
        assert_eq!(parse("ctrl+banana"), Err(ComboError::UnknownKey("banana".into())));
    }

    #[test]
    fn from_vk_builds_text_that_parses_back() {
        for (mods, vk) in
            [(MOD_CONTROL | MOD_ALT, 0xBE), (MOD_SHIFT | MOD_WIN, 'K' as u32), (MOD_ALT, 0x78), (MOD_CONTROL, 0x22)]
        {
            let text = from_vk(mods, vk).expect("відома клавіша");
            let combo = parse(&text).expect("розбирається");
            assert_eq!((combo.modifiers, combo.vk), (mods, vk), "{text}");
        }
    }

    #[test]
    fn from_vk_prefers_the_symbol_name() {
        assert_eq!(from_vk(MOD_CONTROL, 0xBB).as_deref(), Ok("ctrl+="));
        assert_eq!(from_vk(MOD_CONTROL | MOD_ALT, 0xBE).as_deref(), Ok("ctrl+alt+."));
    }

    #[test]
    fn from_vk_rejects_bare_keys_and_unknown_codes() {
        assert_eq!(from_vk(0, 'A' as u32), Err(ComboError::NoModifier));
        assert!(matches!(from_vk(MOD_CONTROL, 0xFF), Err(ComboError::UnknownKey(_))));
    }

    #[test]
    fn same_ignores_case_and_spelling() {
        assert!(same("ctrl+alt+1", "Ctrl+Alt+1"));
        assert!(!same("ctrl+alt+1", "ctrl+alt+2"));
        assert!(!same("bad", "bad"));
    }
}
