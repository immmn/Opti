//! Ядро Opti: логіка без інтерфейсу й без прямих викликів Windows.
//!
//! Усе тут тестується на будь-якій машині: файлові операції працюють у теці,
//! яку передає викликач, а системні речі (реєстр, трей, клавіші) живуть у `opti-win`.

pub mod apps;
pub mod audio;
pub mod autoruns;
pub mod clean;
pub mod display;
pub mod fsutil;
pub mod hotkey;
pub mod i18n;
pub mod listview;
pub mod nav;
pub mod pclook;
pub mod play;
pub mod settings;
pub mod splash;
pub mod startup;
pub mod system;
#[cfg(test)]
mod testutil;
pub mod themes;
pub mod tray;
pub mod tweaks;
