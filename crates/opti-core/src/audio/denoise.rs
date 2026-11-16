//! Шумоприглушення мікрофона: рівень, що вибирає користувач.

use serde::{Deserialize, Serialize};

/// Наскільки сильно глушити все, що не схоже на голос.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    #[default]
    Off,
    Light,
    Medium,
    Strong,
}
