//! Введення нової комбінації клавіш — спільне для сторінки «Звук» і редактора сцени.
//!
//! Поки чекаємо, усі наявні комбінації зняті — інакше натискання поточної спрацювало б
//! (перемкнуло пресет чи сцену) замість того, щоб записатися.

use crate::state;
use opti_core::hotkey;
use opti_win::keys;
use std::cell::Cell;

/// Що ввели.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Captured {
    /// Esc або вичерпано час.
    Cancelled,
    /// Комбінація як текст для `hotkey::parse`, наприклад `ctrl+alt+g`.
    Combo(String),
    /// Таку комбінацію не можна взяти; ключ перекладу причини.
    Invalid(&'static str),
}

thread_local! {
    /// Комбінацію вже вводять (у потоці інтерфейсу): друге введення паралельно не починаємо.
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
}

/// Чи триває введення комбінації.
pub fn active() -> bool {
    ACTIVE.with(Cell::get)
}

/// Перетворює натиснуте на текст комбінації або причину відмови.
fn convert(captured: keys::Captured) -> Captured {
    match captured {
        keys::Captured::Cancelled => Captured::Cancelled,
        keys::Captured::Combo { modifiers, vk } => match hotkey::from_vk(modifiers, vk) {
            Ok(combo) => Captured::Combo(combo),
            Err(hotkey::ComboError::NoModifier) => Captured::Invalid("keys.err.invalid"),
            Err(_) => Captured::Invalid("keys.err.unknown"),
        },
    }
}

/// Знімає всі комбінації й чекає нову (до 10 с) в окремому потоці. `on_done` викликається
/// в потоці інтерфейсу; після нього комбінації реєструються знову, а вікно оновлюється.
/// Викликати з потоку інтерфейсу, коли [`active`] — `false`.
pub fn start(on_done: impl FnOnce(Captured) + Send + 'static) {
    ACTIVE.with(|a| a.set(true));
    state::app().unregister_hotkeys();
    std::thread::spawn(move || {
        let captured = keys::capture(10_000);
        let _ = slint::invoke_from_event_loop(move || {
            let result = convert(captured);
            state::log(&format!("hotkey capture: {captured:?} -> {result:?}"));
            ACTIVE.with(|a| a.set(false));
            on_done(result);
            state::app().register_hotkeys();
            crate::ui::refresh();
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use opti_core::hotkey::{MOD_ALT, MOD_CONTROL};

    #[test]
    fn captured_keys_become_a_combo_or_a_reason() {
        assert_eq!(convert(keys::Captured::Cancelled), Captured::Cancelled);
        let g = keys::Captured::Combo { modifiers: MOD_CONTROL | MOD_ALT, vk: 0x47 };
        assert_eq!(convert(g), Captured::Combo("ctrl+alt+g".into()));
        let bare = keys::Captured::Combo { modifiers: 0, vk: 0x47 };
        assert_eq!(convert(bare), Captured::Invalid("keys.err.invalid"));
        let unknown = keys::Captured::Combo { modifiers: MOD_CONTROL, vk: 0xFF };
        assert_eq!(convert(unknown), Captured::Invalid("keys.err.unknown"));
    }
}
