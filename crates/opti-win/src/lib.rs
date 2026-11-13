//! Тонкі обгортки над WinAPI. Увесь `unsafe` проєкту зібрано тут.
#![cfg(windows)]

pub mod apo;
pub mod bg;
pub mod dialogs;
pub mod keys;
pub mod system;

/// Рядок у UTF-16 із завершальним нулем — так його чекає WinAPI.
pub(crate) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}
