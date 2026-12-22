//! Переклад інтерфейсу: плоскі словники `data/locales/<мова>.json`, вшиті в програму.
//!
//! Брак ключа не зупиняє програму: `t()` повертає сам ключ — такий «сирий» рядок
//! одразу видно на екрані, а тест нижче не дає словникам розійтися.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

pub const DEFAULT_LANG: &str = "uk";
pub const LANGUAGES: &[&str] = &["uk", "en"];

const UK: &str = include_str!("../../../data/locales/uk.json");
const EN: &str = include_str!("../../../data/locales/en.json");

type Dict = HashMap<String, String>;

fn dict(lang: &str) -> &'static Dict {
    static DICTS: OnceLock<HashMap<&'static str, Dict>> = OnceLock::new();
    let dicts = DICTS.get_or_init(|| {
        let load = |text: &str| -> Dict {
            serde_json::from_str(text).expect("словники вшито в програму й перевірено тестом")
        };
        HashMap::from([("uk", load(UK)), ("en", load(EN))])
    });
    dicts.get(normalize(lang)).expect("normalize повертає лише відомі мови")
}

fn current() -> &'static RwLock<&'static str> {
    static CURRENT: RwLock<&'static str> = RwLock::new(DEFAULT_LANG);
    &CURRENT
}

/// Зводить довільний рядок до відомої мови (`UK`, `uk-UA` → `uk`); невідоме → українська.
pub fn normalize(lang: &str) -> &'static str {
    let lang = lang.trim().to_lowercase();
    LANGUAGES
        .iter()
        .copied()
        .find(|known| {
            lang == *known || lang.starts_with(&format!("{known}-")) || lang.starts_with(&format!("{known}_"))
        })
        .unwrap_or(DEFAULT_LANG)
}

/// The language for the first start, by the display language of Windows (its LANGID): Ukrainian on a
/// Ukrainian Windows, English on any other.
pub fn for_windows(langid: u16) -> &'static str {
    const LANG_UKRAINIAN: u16 = 0x22;
    // The low ten bits are the language, the rest is the country.
    if langid & 0x3ff == LANG_UKRAINIAN {
        "uk"
    } else {
        "en"
    }
}

pub fn set_language(lang: &str) {
    *current().write().unwrap_or_else(|e| e.into_inner()) = normalize(lang);
}

pub fn language() -> &'static str {
    *current().read().unwrap_or_else(|e| e.into_inner())
}

/// Переклад ключа вказаною мовою; якщо його немає — українською; якщо й там немає — сам ключ.
pub fn tl(lang: &str, key: &str) -> String {
    dict(lang).get(key).or_else(|| dict(DEFAULT_LANG).get(key)).cloned().unwrap_or_else(|| key.to_string())
}

/// Переклад ключа поточною мовою.
pub fn t(key: &str) -> String {
    tl(language(), key)
}

/// Переклад із підстановками: `{name}` у тексті замінюється значенням.
pub fn tv(key: &str, vars: &[(&str, &str)]) -> String {
    vars.iter().fold(t(key), |text, (name, value)| text.replace(&format!("{{{name}}}"), value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::Library;
    use std::collections::BTreeSet;

    #[test]
    fn both_dictionaries_have_the_same_keys() {
        let keys = |lang| dict(lang).keys().cloned().collect::<BTreeSet<_>>();
        let (uk, en) = (keys("uk"), keys("en"));
        let only_uk: Vec<_> = uk.difference(&en).collect();
        let only_en: Vec<_> = en.difference(&uk).collect();
        assert!(only_uk.is_empty() && only_en.is_empty(), "лише в uk: {only_uk:?}; лише в en: {only_en:?}");
    }

    #[test]
    fn the_first_language_follows_windows() {
        assert_eq!(for_windows(0x0422), "uk");
        assert_eq!(for_windows(0x0409), "en");
        assert_eq!(for_windows(0x0407), "en", "German Windows: a language Opti does not have");
    }

    #[test]
    fn no_translation_is_empty() {
        for lang in LANGUAGES {
            for (key, value) in dict(lang) {
                assert!(!value.trim().is_empty(), "{lang}: {key}");
            }
        }
    }

    #[test]
    fn every_builtin_preset_has_name_and_description() {
        for lang in LANGUAGES {
            for preset in Library::builtin().all() {
                for key in [preset.name_key(), preset.desc_key()] {
                    assert!(dict(lang).contains_key(&key), "{lang}: немає {key}");
                }
            }
        }
    }

    #[test]
    fn placeholders_are_filled_in() {
        set_language("en");
        assert_eq!(tv("advice.startup", &[("count", "12")]), tl("en", "advice.startup").replace("{count}", "12"));
        assert!(!tv("advice.startup", &[("count", "12")]).contains("{count}"));
    }

    #[test]
    fn every_placeholder_exists_in_both_languages() {
        // Ключ, у якому одна мова має {x}, а інша — ні, загубив би значення.
        let names = |text: &str| {
            let mut found: Vec<String> =
                text.split('{').skip(1).filter_map(|p| p.split_once('}').map(|(n, _)| n.to_string())).collect();
            found.sort();
            found
        };
        for (key, uk) in dict("uk") {
            assert_eq!(names(uk), names(&tl("en", key)), "{key}");
        }
    }

    #[test]
    fn missing_key_comes_back_as_is() {
        assert_eq!(tl("en", "no.such.key"), "no.such.key");
    }

    #[test]
    fn language_codes_are_normalised() {
        assert_eq!(normalize("EN"), "en");
        assert_eq!(normalize("uk-UA"), "uk");
        assert_eq!(normalize("de"), "uk");
    }

    #[test]
    fn translation_follows_the_requested_language() {
        assert_eq!(tl("uk", "preset.bass.name"), "Бас");
        assert_eq!(tl("en", "preset.bass.name"), "Bass");
    }
}
