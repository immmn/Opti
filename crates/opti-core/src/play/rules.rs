//! Звук за програмами: «перейшли на вікно — увімкнувся його пресет».
//!
//! Правило діє або поки вікно програми на екрані (типово), або поки програма
//! працює (музика у фоні). Вікно без правила повертає звичайний пресет.

use super::games::normalize;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    /// Поки вікно програми активне.
    #[default]
    Front,
    /// Поки програма працює, навіть згорнута.
    Running,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppRule {
    /// Повний шлях до exe.
    pub path: String,
    pub preset: String,
    #[serde(default)]
    pub when: When,
}

/// Правило для програми за шляхом.
pub fn find<'a>(rules: &'a [AppRule], path: &str) -> Option<&'a AppRule> {
    rules.iter().find(|r| same_app(&r.path, path))
}

/// The same program, also after an update that moved it to a new version folder: Discord and other
/// self-updating apps run from `…\Discord\app-1.0.9270\Discord.exe` after `app-1.0.9268`.
pub fn same_app(a: &str, b: &str) -> bool {
    app_key(a) == app_key(b)
}

/// The normalized path with every version folder replaced by `*`.
fn app_key(path: &str) -> String {
    let low = normalize(path);
    let mut parts: Vec<&str> = low.split('\\').collect();
    let folders = parts.len().saturating_sub(1);
    for part in &mut parts[..folders] {
        if is_version(part) {
            *part = "*";
        }
    }
    parts.join("\\")
}

/// `1.0.9270`, `app-1.0.9270`, `v2.3`: digits with at least one dot, after an optional word.
fn is_version(folder: &str) -> bool {
    let number = folder.trim_start_matches(|c: char| c.is_ascii_alphabetic()).trim_start_matches(['-', '_']);
    number.contains('.') && number.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

/// PID і час створення процесу, за завершенням якого треба стежити.
pub type Process = (u32, u64);

/// Яке правило зараз діє: спершу правило активного вікна, потім перше в списку
/// «поки працює», чия програма запущена. `None` — звичайний пресет.
pub fn choose<'a>(
    rules: &'a [AppRule],
    front: Option<(&str, Process)>,
    running: impl Fn(&str) -> Option<Process>,
) -> Option<(&'a AppRule, Process)> {
    front
        .and_then(|(path, process)| find(rules, path).map(|r| (r, process)))
        .or_else(|| rules.iter().filter(|r| r.when == When::Running).find_map(|r| Some((r, running(&r.path)?))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(path: &str, preset: &str, when: When) -> AppRule {
        AppRule { path: path.into(), preset: preset.into(), when }
    }

    const VALORANT: &str = r"C:\Riot Games\VALORANT\live\VALORANT-Win64-Shipping.exe";
    const DISCORD: &str = r"C:\Users\u\AppData\Local\Discord\app-1.0\Discord.exe";
    const SPOTIFY: &str = r"C:\Users\u\AppData\Roaming\Spotify\Spotify.exe";
    const CHROME: &str = r"C:\Program Files\Google\Chrome\Application\chrome.exe";

    #[test]
    fn preset_follows_the_window_in_front() {
        let rules = vec![rule(VALORANT, "steps", When::Front), rule(DISCORD, "calls", When::Front)];
        let none = |_: &str| None;
        assert_eq!(choose(&rules, Some((VALORANT, (1, 10))), none), Some((&rules[0], (1, 10))));
        assert_eq!(choose(&rules, Some((&DISCORD.to_uppercase(), (2, 20))), none), Some((&rules[1], (2, 20))));
        // вікно без правила — звичайний пресет
        assert!(choose(&rules, Some((CHROME, (3, 30))), none).is_none());
        assert!(choose(&rules, None, none).is_none());
    }

    #[test]
    fn running_rule_holds_while_the_app_works_in_background() {
        let rules = vec![rule(VALORANT, "steps", When::Front), rule(SPOTIFY, "bass", When::Running)];
        let spotify_on = |p: &str| (p == SPOTIFY).then_some((2, 20));
        // Spotify згорнутий, на екрані Chrome — грає «Бас»
        assert_eq!(choose(&rules, Some((CHROME, (3, 30))), spotify_on), Some((&rules[1], (2, 20))));
        // гра на екрані важливіша за фонову музику
        assert_eq!(choose(&rules, Some((VALORANT, (1, 10))), spotify_on), Some((&rules[0], (1, 10))));
        // Spotify закрили — звичайний пресет
        assert!(choose(&rules, Some((CHROME, (3, 30))), |_| None).is_none());
    }

    #[test]
    fn a_rule_survives_an_update_into_a_new_version_folder() {
        let old = r"C:\Users\u\AppData\Local\Discord\app-1.0.9268\Discord.exe";
        let new = r"C:\Users\u\AppData\Local\Discord\app-1.0.9270\Discord.exe";
        let rules = vec![rule(old, "voice", When::Front)];
        assert_eq!(choose(&rules, Some((new, (4, 40))), |_| None), Some((&rules[0], (4, 40))));
        assert!(same_app(r"C:\Apps\Tool\2.3.1\tool.exe", r"c:/apps/tool/v2.4/TOOL.EXE"));
        // Another program in the same version folder, or the same name elsewhere, is not the same app.
        assert!(!same_app(old, r"C:\Users\u\AppData\Local\Discord\app-1.0.9270\Update.exe"));
        assert!(!same_app(old, r"C:\Users\u\AppData\Local\Other\app-1.0.9270\Discord.exe"));
        // Folders that only look like numbers are kept: `win64`, `Office16`, `2024`.
        assert!(!same_app(r"C:\Games\win64\a.exe", r"C:\Games\win32\a.exe"));
        assert!(!same_app(r"C:\Office16\a.exe", r"C:\Office15\a.exe"));
        assert!(!same_app(r"C:\2024\a.exe", r"C:\2025\a.exe"));
        // The file name itself is never a version.
        assert!(!same_app(r"C:\Tool\1.2.exe", r"C:\Tool\1.3.exe"));
    }

    #[test]
    fn first_running_rule_in_the_list_wins() {
        let rules = vec![rule(SPOTIFY, "bass", When::Running), rule(DISCORD, "calls", When::Running)];
        let both = |_: &str| Some((1, 10));
        assert_eq!(choose(&rules, Some((CHROME, (3, 30))), both), Some((&rules[0], (1, 10))));
    }

    #[test]
    fn running_is_asked_only_when_needed() {
        use std::cell::Cell;
        let calls = Cell::new(0);
        let counted = |_: &str| {
            calls.set(calls.get() + 1);
            None
        };
        // Правила «на екрані» процеси не перевіряють.
        let front_only = vec![rule(VALORANT, "steps", When::Front)];
        assert!(choose(&front_only, Some((CHROME, (3, 30))), counted).is_none());
        assert_eq!(calls.get(), 0);
        // Активне вікно з правилом виграє, не питаючи про фонові.
        let rules = vec![rule(VALORANT, "steps", When::Front), rule(SPOTIFY, "bass", When::Running)];
        assert!(choose(&rules, Some((VALORANT, (1, 10))), counted).is_some());
        assert_eq!(calls.get(), 0);
        // Інакше кожне правило «поки працює» питає по одному разу.
        assert!(choose(&rules, Some((CHROME, (3, 30))), counted).is_none());
        assert_eq!(calls.get(), 1);
    }
}
