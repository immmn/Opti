//! Стан комп'ютера для Головної: знімок, оцінка, рекомендації, форматування, історія показників.
//!
//! Збирає дані `opti-win`; тут — лише рішення над ними, тому все тестується без Windows.

pub mod advice;
pub mod format;
pub mod health;
pub mod history;
pub mod junk;
pub mod score;
pub mod tier;

pub const GB: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drive {
    /// Літера без двокрапки: `C`.
    pub letter: char,
    pub label: String,
    pub total: u64,
    pub free: u64,
    /// Диск, на якому стоїть Windows.
    pub system: bool,
}

impl Drive {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.free)
    }

    /// Частка вільного місця, 0–1.
    pub fn free_ratio(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            self.free as f64 / self.total as f64
        }
    }

    /// Місця справді мало. Малий, але майже порожній розділ і десята частина дуже великого диска — ні.
    pub fn low(&self) -> bool {
        let ratio = self.free_ratio();
        self.total > 0 && (self.free < 15 * GB && ratio < 0.25 || self.free < 100 * GB && ratio < 0.10)
    }
}

/// Усе, що треба для оцінки й порад. Необов'язкові поля — те, що рахується довго
/// (сміття, автозапуск): до першого підрахунку їх немає, і оцінка обходиться без них.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    pub ram_total: u64,
    pub ram_used_pct: f64,
    pub uptime_secs: u64,
    pub drives: Vec<Drive>,
    pub startup_enabled: Option<u32>,
    pub junk_bytes: Option<u64>,
    pub power_saver: bool,
    /// Чи встановлено Equalizer APO (без нього не працюють звукові пресети).
    pub sound_engine: bool,
    /// Оптимізації: (застосовано рекомендованих, усього доступних рекомендованих).
    pub tweaks: Option<(u32, u32)>,
    /// A monitor runs below what it can: (rate now, best rate).
    pub low_refresh: Option<(u32, u32)>,
    /// Updates waiting (not skipped), if the last check is fresh.
    pub updates: Option<u32>,
}

impl Snapshot {
    pub fn system_drive(&self) -> Option<&Drive> {
        self.drives.iter().find(|d| d.system)
    }
}
