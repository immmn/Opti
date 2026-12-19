//! Введення нової комбінації клавіш — спільне для сторінки «Звук» і редактора сцени.
//!
//! Поки чекаємо, усі наявні комбінації зняті — інакше натискання поточної спрацювало б
//! (перемкнуло пресет чи сцену) замість того, щоб записатися.

use crate::state;
use opti_core::hotkey;
use opti_win::keys;
use std::sync::atomic::{AtomicBool, Ordering};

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

/// Комбінацію вже вводять: друге введення паралельно не починаємо, а реєстрацію комбінацій
/// відкладаємо до кінця введення. Спільний для всіх потоків — його читає й потік служби трею
/// (`App::register_hotkeys` через `sound_available`).
static ACTIVE: AtomicBool = AtomicBool::new(false);

/// Чи триває введення комбінації (з будь-якого потоку).
pub fn active() -> bool {
    ACTIVE.load(Ordering::SeqCst)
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

fn finish(ticket: keys::Ticket, captured: keys::Captured) -> Captured {
    if ticket == keys::ticket() {
        convert(captured)
    } else {
        Captured::Cancelled
    }
}

/// Знімає всі комбінації й чекає нову (до 10 с) в окремому потоці. `on_done` викликається
/// в потоці інтерфейсу; після нього комбінації реєструються знову, а вікно оновлюється.
/// Викликати з потоку інтерфейсу, коли [`active`] — `false`.
pub fn start(on_done: impl FnOnce(Captured) + Send + 'static) {
    ACTIVE.store(true, Ordering::SeqCst);
    state::app().unregister_hotkeys();
    let ticket = keys::ticket();
    std::thread::spawn(move || {
        let captured = keys::capture(ticket, 10_000);
        let _ = slint::invoke_from_event_loop(move || {
            let result = finish(ticket, captured);
            state::log(&format!("hotkey capture: {result:?}"));
            ACTIVE.store(false, Ordering::SeqCst);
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
    fn cancellation_discards_a_combo_already_waiting_for_the_ui() {
        let ticket = keys::ticket();
        keys::cancel_capture();
        let combo = keys::Captured::Combo { modifiers: MOD_CONTROL, vk: 0x43 };
        assert_eq!(finish(ticket, combo), Captured::Cancelled);
    }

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

    #[test]
    fn capture_in_progress_is_seen_from_other_threads() {
        // Реєстрацію комбінацій може запустити потік служби трею — він мусить бачити введення.
        ACTIVE.store(true, Ordering::SeqCst);
        let seen = std::thread::spawn(active).join().expect("потік");
        ACTIVE.store(false, Ordering::SeqCst);
        assert!(seen);
        assert!(!std::thread::spawn(active).join().expect("потік"));
    }
}
