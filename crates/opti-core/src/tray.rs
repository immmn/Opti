//! Меню значка в треї: які пункти, у якому порядку і з якими номерами.
//!
//! Тут немає ні назв, ні викликів Windows: програма сама підписує пункти й показує
//! меню, а назад отримує лише номер обраного пункту.

use crate::audio::FLAT;

/// Номери пунктів сцен і обраних пресетів починаються звідси. Сцен небагато, тому
/// вони йдуть першими, а обраним лишається необмежений хвіст.
const SCENE_BASE: u32 = 100;
const FAVORITE_BASE: u32 = 1000;
/// "Always on top" windows: up to [`MAX_PINNED`] items, ids below scenes.
const PIN_BASE: u32 = 50;
/// How many pinned windows the menu shows.
pub const MAX_PINNED: usize = 10;

/// Дія, яку запускає пункт меню.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Open,
    Quit,
    Next,
    Prev,
    Bypass,
    /// A/B: повернутися до пресета, що грав перед поточним.
    Compare,
    /// Обраний пресет за номером у списку обраних.
    Favorite(usize),
    /// Сцена за номером у налаштуваннях.
    Scene(usize),
    /// Заставка при запуску: вмикає й вимикає.
    Splash,
    /// Title of the "Always on top" section: greyed out, runs nothing.
    PinnedTitle,
    /// Release "always on top" from the window at this place in the pinned list.
    Unpin(usize),
}

impl Command {
    /// Номер пункту для Windows. Нуль не використовується: це «нічого не обрано».
    pub fn id(self) -> u32 {
        match self {
            Command::Open => 1,
            Command::Bypass => 2,
            Command::Quit => 3,
            Command::Next => 4,
            Command::Prev => 5,
            Command::Compare => 6,
            Command::Splash => 7,
            Command::PinnedTitle => 8,
            Command::Unpin(index) => PIN_BASE + index as u32,
            Command::Scene(index) => SCENE_BASE + index as u32,
            Command::Favorite(index) => FAVORITE_BASE + index as u32,
        }
    }

    /// Дія за номером пункту; `None` — такого пункту немає.
    pub fn from_id(id: u32) -> Option<Command> {
        Some(match id {
            1 => Command::Open,
            2 => Command::Bypass,
            3 => Command::Quit,
            4 => Command::Next,
            5 => Command::Prev,
            6 => Command::Compare,
            7 => Command::Splash,
            8 => Command::PinnedTitle,
            id if (PIN_BASE..PIN_BASE + MAX_PINNED as u32).contains(&id) => Command::Unpin((id - PIN_BASE) as usize),
            SCENE_BASE..FAVORITE_BASE => Command::Scene((id - SCENE_BASE) as usize),
            FAVORITE_BASE.. => Command::Favorite((id - FAVORITE_BASE) as usize),
            _ => return None,
        })
    }
}

/// Рядок меню. `command == None` — роздільник.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub command: Option<Command>,
    pub checked: bool,
}

/// Складає меню: обрані пресети, гортання, обхід, сцени, «Заставка», «Відкрити» й «Вийти».
/// Без звукового рушія (`sound == false`) лишаються лише сцени, «Відкрити» й «Вийти».
///
/// `current` — пресет, що грає; `scenes` — ідентифікатори сцен у порядку налаштувань.
/// `can_compare` — чи є з чим порівнювати (два різні пресети вже грали).
pub fn menu(
    favorites: &[String],
    current: Option<&str>,
    scenes: &[String],
    active_scene: Option<&str>,
    can_compare: bool,
    sound: bool,
    splash: bool,
) -> Vec<Entry> {
    let item = |command, checked| Entry { command: Some(command), checked };
    const SEPARATOR: Entry = Entry { command: None, checked: false };

    let mut entries: Vec<Entry> = Vec::new();
    if sound {
        entries.extend(
            favorites
                .iter()
                .enumerate()
                .map(|(index, id)| item(Command::Favorite(index), current == Some(id.as_str()))),
        );
        if !entries.is_empty() {
            entries.extend([SEPARATOR, item(Command::Next, false), item(Command::Prev, false)]);
        }
        entries.push(item(Command::Bypass, current == Some(FLAT)));
        if can_compare {
            entries.push(item(Command::Compare, false));
        }
        entries.push(SEPARATOR);
    }
    if !scenes.is_empty() {
        entries.extend(
            scenes.iter().enumerate().map(|(index, id)| item(Command::Scene(index), active_scene == Some(id.as_str()))),
        );
        entries.push(SEPARATOR);
    }
    entries.extend([item(Command::Splash, splash), item(Command::Open, false), item(Command::Quit, false)]);
    entries
}

/// The "Always on top" section at the top of the menu: title, `count` pinned windows (at most
/// [`MAX_PINNED`]) and a separator. No pinned windows, no section.
pub fn pinned(count: usize) -> Vec<Entry> {
    if count == 0 {
        return Vec::new();
    }
    let item = |command| Entry { command: Some(command), checked: false };
    let mut entries = vec![item(Command::PinnedTitle)];
    entries
        .extend((0..count.min(MAX_PINNED)).map(|index| Entry { command: Some(Command::Unpin(index)), checked: true }));
    entries.push(Entry { command: None, checked: false });
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn commands(entries: &[Entry]) -> Vec<Option<Command>> {
        entries.iter().map(|e| e.command).collect()
    }

    fn checked(entries: &[Entry]) -> Vec<Command> {
        entries.iter().filter(|e| e.checked).filter_map(|e| e.command).collect()
    }

    #[test]
    fn full_menu_goes_favorites_switching_scenes_then_app_items() {
        let entries = menu(&ids(&["a", "b"]), None, &ids(&["work"]), None, false, true, false);
        assert_eq!(
            commands(&entries),
            vec![
                Some(Command::Favorite(0)),
                Some(Command::Favorite(1)),
                None,
                Some(Command::Next),
                Some(Command::Prev),
                Some(Command::Bypass),
                None,
                Some(Command::Scene(0)),
                None,
                Some(Command::Splash),
                Some(Command::Open),
                Some(Command::Quit),
            ]
        );
    }

    #[test]
    fn compare_sits_next_to_bypass_when_there_is_a_pair() {
        let entries = menu(&ids(&["a"]), Some("a"), &[], None, true, true, false);
        let bypass = entries.iter().position(|e| e.command == Some(Command::Bypass)).expect("обхід є завжди");
        assert_eq!(entries[bypass + 1].command, Some(Command::Compare));
    }

    #[test]
    fn compare_is_hidden_without_a_pair() {
        let entries = menu(&ids(&["a"]), Some("a"), &[], None, false, true, false);
        assert!(!commands(&entries).contains(&Some(Command::Compare)));
    }

    #[test]
    fn playing_favorite_is_the_only_checked_item() {
        let entries = menu(&ids(&["a", "b"]), Some("b"), &[], None, false, true, false);
        assert_eq!(checked(&entries), vec![Command::Favorite(1)]);
    }

    #[test]
    fn bypass_is_checked_while_processing_is_off() {
        let entries = menu(&ids(&["a", "b"]), Some(FLAT), &[], None, false, true, false);
        assert_eq!(checked(&entries), vec![Command::Bypass]);
    }

    #[test]
    fn active_scene_is_checked() {
        let entries = menu(&ids(&["a"]), None, &ids(&["work", "night"]), Some("night"), false, true, false);
        assert_eq!(checked(&entries), vec![Command::Scene(1)]);
    }

    #[test]
    fn without_favorites_there_is_nothing_to_step_through() {
        let entries = menu(&[], None, &[], None, false, true, false);
        assert_eq!(
            commands(&entries),
            vec![Some(Command::Bypass), None, Some(Command::Splash), Some(Command::Open), Some(Command::Quit)]
        );
    }

    #[test]
    fn without_sound_engine_only_scenes_open_and_quit_remain() {
        let e = menu(&ids(&["a", "b"]), Some("a"), &ids(&["game"]), None, true, false, false);
        assert_eq!(
            commands(&e),
            vec![Some(Command::Scene(0)), None, Some(Command::Splash), Some(Command::Open), Some(Command::Quit)]
        );
    }

    #[test]
    fn without_sound_engine_and_scenes_only_open_and_quit_remain() {
        let e = menu(&ids(&["a"]), None, &[], None, false, false, false);
        assert_eq!(commands(&e), vec![Some(Command::Splash), Some(Command::Open), Some(Command::Quit)]);
    }

    #[test]
    fn menu_never_has_two_separators_in_a_row() {
        let entries = menu(&ids(&["a"]), None, &[], None, false, true, false);
        let doubled = entries.windows(2).any(|pair| pair[0].command.is_none() && pair[1].command.is_none());
        assert!(!doubled, "{:?}", commands(&entries));
    }

    #[test]
    fn splash_item_sits_before_open() {
        let entries = menu(&ids(&["a"]), None, &ids(&["work"]), None, false, true, true);
        let tail: Vec<_> = commands(&entries).into_iter().rev().take(4).rev().collect();
        assert_eq!(tail, vec![None, Some(Command::Splash), Some(Command::Open), Some(Command::Quit)]);
        assert!(entries.iter().any(|e| e.command == Some(Command::Splash) && e.checked));
        assert_eq!(Command::from_id(7), Some(Command::Splash));
        let off = menu(&[], None, &[], None, false, false, false);
        let splash = off.iter().find(|e| e.command == Some(Command::Splash)).expect("пункт заставки є завжди");
        assert!(!splash.checked, "заставку вимкнено — пункт не позначений");
        assert!(off.iter().all(|e| !e.checked));
    }

    #[test]
    fn every_command_survives_the_trip_through_its_id() {
        let all = [
            Command::Open,
            Command::Quit,
            Command::Next,
            Command::Prev,
            Command::Bypass,
            Command::Compare,
            Command::Favorite(0),
            Command::Favorite(250),
            Command::Scene(0),
            Command::Scene(40),
            Command::Splash,
            Command::PinnedTitle,
            Command::Unpin(0),
            Command::Unpin(MAX_PINNED - 1),
        ];
        for command in all {
            assert_eq!(Command::from_id(command.id()), Some(command));
        }
    }

    #[test]
    fn many_favorites_do_not_turn_into_scenes() {
        assert_eq!(Command::from_id(Command::Favorite(150).id()), Some(Command::Favorite(150)));
    }

    #[test]
    fn no_command_uses_the_zero_id() {
        assert_ne!(Command::Open.id(), 0);
        assert_eq!(Command::from_id(0), None);
    }

    #[test]
    fn unknown_id_is_not_a_command() {
        assert_eq!(Command::from_id(77), None);
    }

    #[test]
    fn pinned_windows_never_take_scene_or_favorite_ids() {
        let last = Command::Unpin(MAX_PINNED - 1).id();
        assert!(last < Command::Scene(0).id());
        assert_eq!(Command::from_id(last + 1), None);
        let ids: Vec<u32> = [
            Command::Open,
            Command::Quit,
            Command::Next,
            Command::Prev,
            Command::Bypass,
            Command::Compare,
            Command::Splash,
            Command::PinnedTitle,
        ]
        .iter()
        .map(|c| c.id())
        .collect();
        assert!(ids.iter().all(|id| *id < Command::Unpin(0).id()));
    }

    #[test]
    fn pinned_section_is_title_windows_and_separator() {
        assert!(pinned(0).is_empty());
        let section = pinned(2);
        assert_eq!(
            commands(&section),
            vec![Some(Command::PinnedTitle), Some(Command::Unpin(0)), Some(Command::Unpin(1)), None]
        );
        assert_eq!(checked(&section), vec![Command::Unpin(0), Command::Unpin(1)]);
        assert_eq!(pinned(MAX_PINNED + 5).len(), MAX_PINNED + 2, "the menu shows no more than its limit");
    }
}
