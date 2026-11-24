//! Ігровий режим і сцени: правила без Windows, тож усе перевіряється тестами.

pub mod games;
pub mod rules;
pub mod scenes;
pub mod session;

pub use games::{classify, GameLog, Lists, Verdict};
pub use rules::{AppRule, When};
pub use scenes::{Hdr, Power, Refresh, Scene};
pub use session::{AutoSession, Change, GameSession, PlayState, Priority, SceneSession, ScreenChange, Undo};
