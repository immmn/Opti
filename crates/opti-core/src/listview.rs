//! Search and sort of the long lists (Processes, Startup, Programs, "All connections").
//!
//! A query is matched as a substring of any of the row's fields, ignoring case (Cyrillic too)
//! and the kind of apostrophe; names sort in Ukrainian alphabet order. Sorting itself is the
//! standard library's stable `sort_by` / `sort_by_cached_key` with these keys.

use std::cmp::Ordering;

/// Lowercase with every apostrophe as `'`: «Пам'ять», «Пам’ять» and «ПамʼЯТЬ» read the same.
fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| if matches!(c, '\u{2019}' | '\u{02BC}' | '`' | '\u{2018}') { '\'' } else { c })
        .collect()
}

/// A search query folded once, for checking many rows.
pub struct Query(String);

impl Query {
    pub fn new(query: &str) -> Self {
        Self(fold(query.trim()))
    }

    /// Whether a row with these fields passes the search: the query is a substring of at least
    /// one field. An empty query lets every row through.
    pub fn matches(&self, fields: &[&str]) -> bool {
        self.0.is_empty() || fields.iter().any(|field| fold(field).contains(&self.0))
    }
}

/// Whether a row with these fields passes the search `query`: the trimmed query, ignoring case,
/// is a substring of at least one field. An empty query lets every row through.
pub fn matches(query: &str, fields: &[&str]) -> bool {
    Query::new(query).matches(fields)
}

/// Cyrillic letters in alphabet order: Ukrainian, with the Russian-only letters at their places.
const CYRILLIC: &str = "абвгґдеєёжзиіїйклмнопрстуфхцчшщъыьэюя";

/// Sort key of a shown name: ignoring case, Ukrainian letters in alphabet order (`ґ` after `г`,
/// `є` after `е`, `і`/`ї` after `и`), Latin and digits before Cyrillic, everything else after it.
pub fn name_key(name: &str) -> Vec<u32> {
    fold(name)
        .chars()
        .map(|c| match CYRILLIC.chars().position(|l| l == c) {
            Some(i) => 0x400 + i as u32,
            None if (c as u32) >= 0x400 => c as u32 + 0x100,
            None => c as u32,
        })
        .collect()
}

/// Compares two shown names by `name_key`.
pub fn cmp_names(a: &str, b: &str) -> Ordering {
    name_key(a).cmp(&name_key(b))
}

/// The stored sort of a page if the page offers it, else the page's default (the first of `offered`).
/// An unknown value in `settings.json` (an old or mistyped id) is the default, not an error.
pub fn sort_or_default<'a>(stored: Option<&str>, offered: &[&'a str]) -> &'a str {
    stored.and_then(|s| offered.iter().find(|o| **o == s)).or(offered.first()).copied().unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_or_blank_query_matches_everything() {
        assert!(matches("", &["Chrome"]));
        assert!(matches("   ", &["Chrome"]));
        assert!(matches("", &[]));
    }

    #[test]
    fn query_is_a_trimmed_case_insensitive_substring_of_any_field() {
        let fields = ["Google Chrome", r"C:\Program Files\Google\Chrome\Application\chrome.exe"];
        assert!(matches("chrome", &fields));
        assert!(matches("  GOOGLE ", &fields));
        assert!(matches(r"application\chrome", &fields));
        assert!(!matches("firefox", &fields));
        assert!(!matches("x", &[]));
    }

    #[test]
    fn cyrillic_matches_without_case_including_ukrainian_letters() {
        assert!(matches("провідник", &["Провідник Windows"]));
        assert!(matches("ЇЖАК", &["їжак"]));
        assert!(matches("ї", &["ЇЖАК"]));
        assert!(matches("є", &["ЄВРОПА"]));
        assert!(matches("ҐАНОК", &["ґанок"]));
        assert!(matches("і", &["ІНДІЯ"]));
        assert!(!matches("и", &["ІНДІЯ"]));
    }

    #[test]
    fn every_apostrophe_matches_every_other() {
        assert!(matches("пам'ять", &["Пам’ять"]));
        assert!(matches("ПАМ’ЯТЬ", &["памʼять"]));
        assert!(matches("зв`язок", &["Зв'язок з телефоном"]));
    }

    #[test]
    fn names_sort_in_ukrainian_alphabet_order() {
        let mut names = ["я", "ї", "ґанок", "і", "Є", "гора", "дім", "и", "е", "жук", "й"];
        names.sort_by(|a, b| cmp_names(a, b));
        assert_eq!(names, ["гора", "ґанок", "дім", "е", "Є", "жук", "и", "і", "ї", "й", "я"]);
    }

    #[test]
    fn names_ignore_case_and_put_latin_before_cyrillic() {
        assert_eq!(cmp_names("chrome", "Chrome"), Ordering::Equal);
        assert_eq!(cmp_names("Zoom", "Аудіо"), Ordering::Less);
        assert_eq!(cmp_names("7-Zip", "Audacity"), Ordering::Less);
        assert_eq!(cmp_names("Ab", "abc"), Ordering::Less);
    }

    #[test]
    fn sorting_by_name_is_stable_for_equal_names() {
        let mut rows = [("Chrome", 1), ("chrome", 2), ("Брандмауер", 3), ("CHROME", 4)];
        rows.sort_by(|a, b| cmp_names(a.0, b.0));
        assert_eq!(rows.iter().map(|r| r.1).collect::<Vec<_>>(), [1, 2, 4, 3]);
    }

    #[test]
    fn cached_key_sort_gives_the_same_order_as_comparing_names() {
        let names = ["Zoom", "їжак", "chrome", "Chrome", "Аудіо", "7-Zip", "ґанок", "гора", "CHROME", "и", "і"];
        let mut compared: Vec<_> = names.iter().enumerate().collect();
        let mut cached = compared.clone();
        compared.sort_by(|a, b| cmp_names(a.1, b.1));
        cached.sort_by_cached_key(|r| name_key(r.1));
        assert_eq!(compared, cached);
    }

    #[test]
    fn a_folded_query_matches_like_the_plain_function() {
        let query = Query::new("  ПАМ’ЯТЬ ");
        assert!(query.matches(&["Пам'ять", "x"]));
        assert!(!query.matches(&["Диск"]));
        assert!(Query::new(" ").matches(&[]));
    }

    #[test]
    fn stored_sort_is_kept_only_when_the_page_offers_it() {
        let offered = ["cpu", "memory", "name"];
        assert_eq!(sort_or_default(Some("memory"), &offered), "memory");
        assert_eq!(sort_or_default(Some("disk"), &offered), "cpu");
        assert_eq!(sort_or_default(Some(""), &offered), "cpu");
        assert_eq!(sort_or_default(None, &offered), "cpu");
        assert_eq!(sort_or_default(Some("name"), &[]), "");
    }
}
