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
    let low = normalize(path);
    rules.iter().find(|r| normalize(&r.path) == low)
}

/// Яке правило зараз діє: спершу правило активного вікна, потім перше в списку
/// «поки працює», чия програма запущена. `None` — звичайний пресет.
pub fn choose<'a>(rules: &'a [AppRule], front: Option<&str>, running: &dyn Fn(&str) -> bool) -> Option<&'a AppRule> {
    front
        .and_then(|path| find(rules, path))
        .or_else(|| rules.iter().find(|r| r.when == When::Running && running(&r.path)))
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
        let none = |_: &str| false;
        assert_eq!(choose(&rules, Some(VALORANT), &none).map(|r| r.preset.as_str()), Some("steps"));
        assert_eq!(choose(&rules, Some(&DISCORD.to_uppercase()), &none).map(|r| r.preset.as_str()), Some("calls"));
        // вікно без правила — звичайний пресет
        assert!(choose(&rules, Some(CHROME), &none).is_none());
        assert!(choose(&rules, None, &none).is_none());
    }

    #[test]
    fn running_rule_holds_while_the_app_works_in_background() {
        let rules = vec![rule(VALORANT, "steps", When::Front), rule(SPOTIFY, "bass", When::Running)];
        let spotify_on = |p: &str| p == SPOTIFY;
        // Spotify згорнутий, на екрані Chrome — грає «Бас»
        assert_eq!(choose(&rules, Some(CHROME), &spotify_on).map(|r| r.preset.as_str()), Some("bass"));
        // гра на екрані важливіша за фонову музику
        assert_eq!(choose(&rules, Some(VALORANT), &spotify_on).map(|r| r.preset.as_str()), Some("steps"));
        // Spotify закрили — звичайний пресет
        assert!(choose(&rules, Some(CHROME), &|_: &str| false).is_none());
    }

    #[test]
    fn first_running_rule_in_the_list_wins() {
        let rules = vec![rule(SPOTIFY, "bass", When::Running), rule(DISCORD, "calls", When::Running)];
        let both = |_: &str| true;
        assert_eq!(choose(&rules, Some(CHROME), &both).map(|r| r.preset.as_str()), Some("bass"));
    }
}
