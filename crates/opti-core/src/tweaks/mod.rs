//! Оптимізації Windows. Кожна зміна оборотна: перед застосуванням її початковий стан
//! записується в журнал, а відкат повертає саме його (або стандарт Windows, якщо запису немає).
//!
//! Ядро не звертається до Windows напряму — лише через [`Sys`]. Справжню реалізацію дає
//! `opti-win`, у тестах — підставна система, тож відкат перевіряється без змін у Windows.

pub mod catalog;
pub mod engine;
#[cfg(test)]
pub mod fake;
pub mod journal;

use serde::{Deserialize, Serialize};

pub use catalog::{profile, Profile, PROFILES, TWEAKS};
pub use engine::{apply, available, is_applied, revert, Env, Hardware, Reason};
pub use journal::Journal;

pub const REG_SZ: u32 = 1;
pub const REG_EXPAND_SZ: u32 = 2;
pub const REG_BINARY: u32 = 3;
pub const REG_DWORD: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Hive {
    #[serde(rename = "HKCU")]
    CurrentUser,
    #[serde(rename = "HKLM")]
    LocalMachine,
}

/// Значення реєстру як є: тип і сирі байти. Так відкат повертає рівно те, що було.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegValue {
    pub kind: u32,
    #[serde(with = "hex")]
    pub data: Vec<u8>,
}

mod hex {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(data: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&data.iter().map(|b| format!("{b:02x}")).collect::<String>())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(d)?;
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(text.get(i..i + 2).unwrap_or("zz"), 16).map_err(serde::de::Error::custom))
            .collect()
    }
}

impl RegValue {
    pub fn dword(value: u32) -> RegValue {
        RegValue { kind: REG_DWORD, data: value.to_le_bytes().to_vec() }
    }

    pub fn sz(text: &str) -> RegValue {
        let data = text.encode_utf16().chain(std::iter::once(0)).flat_map(u16::to_le_bytes).collect();
        RegValue { kind: REG_SZ, data }
    }

    pub fn as_dword(&self) -> Option<u32> {
        (self.kind == REG_DWORD && self.data.len() >= 4)
            .then(|| u32::from_le_bytes([self.data[0], self.data[1], self.data[2], self.data[3]]))
    }

    pub fn as_string(&self) -> Option<String> {
        if self.kind != REG_SZ && self.kind != REG_EXPAND_SZ {
            return None;
        }
        let units: Vec<u16> = self.data.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let len = units.iter().position(|&u| u == 0).unwrap_or(units.len());
        Some(String::from_utf16_lossy(&units[..len]))
    }

    /// Чи збігається з бажаним значенням. Як і Python-версія, «0» рядком і 0 числом —
    /// одне й те саме: програми й ручні правки іноді пишуть не той тип.
    pub fn matches(&self, want: &Want) -> bool {
        let text = self.as_string().map(|s| s.trim().to_string()).or_else(|| self.as_dword().map(|d| d.to_string()));
        match want {
            Want::Dword(n) => self.as_dword() == Some(*n) || text.as_deref() == Some(n.to_string().as_str()),
            Want::Sz(s) => text.as_deref() == Some(*s),
            Want::ClearBits(bits, _) => text.and_then(|t| t.parse::<u32>().ok()).is_some_and(|n| n & bits == 0),
        }
    }
}

/// Значення, яке записує оптимізація.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Want {
    Dword(u32),
    Sz(&'static str),
    /// Число рядком, у якому знімаються ці біти, а решта лишаються користувачеві.
    /// Другим іде значення на випадок, коли числа ще немає.
    ClearBits(u32, &'static str),
}

impl Want {
    /// Що записати, коли зараз у реєстрі `current`.
    pub fn value(&self, current: Option<&RegValue>) -> RegValue {
        match self {
            Want::Dword(n) => RegValue::dword(*n),
            Want::Sz(s) => RegValue::sz(s),
            Want::ClearBits(bits, missing) => {
                let flags = current.and_then(RegValue::as_string).and_then(|t| t.trim().parse::<u32>().ok());
                RegValue::sz(&flags.map_or(missing.to_string(), |n| (n & !bits).to_string()))
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SysError {
    /// Відмовлено в доступі (немає прав або значення захищене драйвером UCPD).
    Denied,
    Other(String),
}

impl std::fmt::Display for SysError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SysError::Denied => write!(f, "access denied"),
            SysError::Other(text) => write!(f, "{text}"),
        }
    }
}

/// Усе, що оптимізації читають і змінюють у системі.
pub trait Sys {
    fn read_checked(&self, hive: Hive, key: &str, name: &str) -> Result<Option<RegValue>, SysError>;
    fn read(&self, hive: Hive, key: &str, name: &str) -> Option<RegValue> {
        self.read_checked(hive, key, name).ok().flatten()
    }
    fn write(&mut self, hive: Hive, key: &str, name: &str, value: &RegValue) -> Result<(), SysError>;
    /// Відсутнє значення — не помилка.
    fn delete(&mut self, hive: Hive, key: &str, name: &str) -> Result<(), SysError>;
    fn key_exists(&self, hive: Hive, key: &str) -> bool;
    fn delete_tree(&mut self, hive: Hive, key: &str) -> Result<(), SysError>;
    /// Консольна програма без вікна: (код виходу, вивід).
    fn run(&mut self, program: &str, args: &[&str]) -> (i32, String);
}
