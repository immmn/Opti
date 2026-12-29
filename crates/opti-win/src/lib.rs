//! Тонкі обгортки над WinAPI. Увесь `unsafe` проєкту зібрано тут.
#![cfg(windows)]

pub mod apo;
pub mod appx;
pub mod autoruns;
pub mod bg;
pub mod caption;
pub mod clipboard;
pub mod devices;
pub mod dialogs;
pub mod display;
pub mod fsdelete;
pub mod fxreg;
pub mod gputemp;
pub mod hardware;
pub mod hash;
pub mod health;
pub mod info;
pub mod keys;
pub mod metrics;
pub mod pin;
pub mod power;
pub mod procs;
pub mod reg;
pub mod services;
pub mod shortcut;
pub mod startup;
pub mod system;
pub mod tweaksys;
pub mod watch;
pub mod winframe;
pub mod winicon;
pub mod wmi;

/// Рядок у UTF-16 із завершальним нулем — так його чекає WinAPI.
pub(crate) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}
