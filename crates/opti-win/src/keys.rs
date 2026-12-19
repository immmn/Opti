//! Перехоплення комбінації клавіш для налаштування гарячих клавіш.
//!
//! Звичайні події клавіатури вікна тут не годяться: вони несуть символ, який залежить
//! від розкладки (на українській «.» — це клавіша «/»). Тому стан фізичних клавіш
//! опитується напряму (`GetAsyncKeyState`) раз на 20 мс — це віртуальні коди, однакові
//! для будь-якої розкладки.
//!
//! Низькорівневий хук (`WH_KEYBOARD_LL`) тут не підійшов: у процесі з вікном winit він
//! встановлювався, але Windows його жодного разу не викликала (перевірено 13.11.2026),
//! хоча той самий код в окремій програмі працював. До того ж хук поглинав би натискання
//! в інших програмах.

use opti_core::hotkey::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_ESCAPE, VK_LBUTTON, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MBUTTON,
    VK_MENU, VK_RBUTTON, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_XBUTTON1, VK_XBUTTON2,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Captured {
    /// Натиснуто клавішу разом із модифікаторами (`MOD_*` з `opti_core::hotkey`).
    Combo { modifiers: u32, vk: u32 },
    /// Esc або вичерпано час.
    Cancelled,
}

const POLL: Duration = Duration::from_millis(20);

/// Counts [`cancel_capture`] calls (the user left the page).
static CANCELS: AtomicU32 = AtomicU32::new(0);

/// A capture's place in time: it ends once [`cancel_capture`] is called after the ticket was taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ticket(u32);

/// Take it before starting the capture thread: a cancel that comes before the thread runs
/// still counts.
pub fn ticket() -> Ticket {
    Ticket(CANCELS.load(Ordering::SeqCst))
}

/// Припиняє поточне [`capture`]: воно повертає `Cancelled` за один крок опитування.
pub fn cancel_capture() {
    CANCELS.fetch_add(1, Ordering::SeqCst);
}

/// Клавіші, які самі не утворюють комбінацію: модифікатори й кнопки миші.
fn ignored(vk: u16) -> bool {
    [
        VK_CONTROL,
        VK_LCONTROL,
        VK_RCONTROL,
        VK_MENU,
        VK_LMENU,
        VK_RMENU,
        VK_SHIFT,
        VK_LSHIFT,
        VK_RSHIFT,
        VK_LWIN,
        VK_RWIN,
        VK_LBUTTON,
        VK_RBUTTON,
        VK_MBUTTON,
        VK_XBUTTON1,
        VK_XBUTTON2,
    ]
    .contains(&vk)
}

/// (затиснута зараз, натискалася з минулого запиту).
fn state(vk: u16) -> (bool, bool) {
    // SAFETY: функція без вказівників.
    let bits = unsafe { GetAsyncKeyState(i32::from(vk)) } as u16;
    (bits & 0x8000 != 0, bits & 1 != 0)
}

/// Модифікатори, затиснуті зараз або натиснуті з минулого запиту (для швидкого дотику
/// вся комбінація може відпуститися між двома опитуваннями). Викликати на кожному кроці опитування.
fn modifiers_now() -> u32 {
    let touched = |vk: u16| {
        let (down, tapped) = state(vk);
        down || tapped
    };
    let mut mods = 0;
    if touched(VK_CONTROL) {
        mods |= MOD_CONTROL;
    }
    if touched(VK_MENU) {
        mods |= MOD_ALT;
    }
    if touched(VK_SHIFT) {
        mods |= MOD_SHIFT;
    }
    // Обидві клавіші Win опитуються завжди: `||` не має пропустити другу й лишити її позначку.
    let (left, right) = (touched(VK_LWIN), touched(VK_RWIN));
    if left || right {
        mods |= MOD_WIN;
    }
    mods
}

/// Звичайні клавіші: (затиснуті зараз, натиснуті й уже відпущені з минулого опитування).
/// Друге — для швидких дотиків, коротших за крок опитування.
fn scan() -> (Vec<u16>, Vec<u16>) {
    let (mut down, mut tapped) = (Vec::new(), Vec::new());
    for vk in (0x08u16..=0xFE).filter(|&vk| !ignored(vk)) {
        match state(vk) {
            (true, _) => down.push(vk),
            (false, true) => tapped.push(vk),
            _ => {}
        }
    }
    (down, tapped)
}

/// Чекає, поки користувач натисне комбінацію, але не довше `timeout_ms`.
/// Блокує потік, тож викликати — з окремого.
pub fn capture(ticket: Ticket, timeout_ms: u32) -> Captured {
    let deadline = Instant::now() + Duration::from_millis(u64::from(timeout_ms));
    // Клавіша, затиснута ще до початку (наприклад, Enter, яким натиснули кнопку), не рахується,
    // доки її не відпустять і не натиснуть знову.
    let mut already = scan().0;
    // Скидаємо позначки «натискалася» в модифікаторів: давні натискання не рахуються.
    modifiers_now();
    while Instant::now() < deadline {
        std::thread::sleep(POLL);
        if CANCELS.load(Ordering::SeqCst) != ticket.0 {
            return Captured::Cancelled;
        }
        // Модифікатори читаємо щоразу (це ще й скидає позначки «натискалася»): у комбінацію йдуть
        // лише ті, що затиснуті чи торкнуті впритул до основної клавіші, а не за кілька секунд до неї.
        let modifiers = modifiers_now();
        let (now, tapped) = scan();
        if let Some(&vk) = now.iter().find(|vk| !already.contains(vk)).or(tapped.first()) {
            if vk == VK_ESCAPE {
                return Captured::Cancelled;
            }
            return Captured::Combo { modifiers, vk: u32::from(vk) };
        }
        already = now;
    }
    Captured::Cancelled
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_ends_a_capture_early() {
        let ticket = ticket();
        let cancel = std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(200));
            cancel_capture();
        });
        let started = Instant::now();
        let result = capture(ticket, 5_000);
        cancel.join().expect("потік");
        assert_eq!(result, Captured::Cancelled);
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
    }

    #[test]
    fn a_cancel_before_the_capture_starts_still_ends_it() {
        // The page can be left between the click and the start of the capture thread.
        let ticket = ticket();
        cancel_capture();
        let started = Instant::now();
        assert_eq!(capture(ticket, 5_000), Captured::Cancelled);
        assert!(started.elapsed() < Duration::from_secs(1), "{:?}", started.elapsed());
    }
}
