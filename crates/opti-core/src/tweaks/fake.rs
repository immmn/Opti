//! Підставна система для тестів: реєстр у пам'яті й імітація `powercfg` та `sc`.

use super::{Hive, RegValue, Sys, SysError};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct FakeSys {
    values: HashMap<(Hive, String, String), RegValue>,
    keys: HashSet<(Hive, String)>,
    /// Значення, запис яких відмовляє (як драйвер UCPD).
    pub denied: HashSet<(Hive, String, String)>,
    /// Лише цей запис відмовляє: (ім'я значення, що пишуть).
    pub denied_value: Option<(String, RegValue)>,
    pub unreadable: bool,
    pub fail_delete: bool,
    pub commands: Vec<String>,
    pub active_scheme: String,
    pub schemes: Vec<String>,
    /// Команди, що завершуються помилкою (початок рядка команди).
    pub failing: Vec<String>,
    /// `sc start` відповідає, що служба вже працює.
    pub already_running: bool,
}

fn k(key: &str) -> String {
    key.to_lowercase()
}

const SERVICES: &str = r"system\currentcontrolset\services";

impl FakeSys {
    pub fn new() -> FakeSys {
        FakeSys {
            active_scheme: super::engine::BALANCED.into(),
            schemes: vec![super::engine::BALANCED.into(), super::engine::HIGH.into()],
            ..Default::default()
        }
    }

    pub fn set(&mut self, hive: Hive, key: &str, name: &str, value: RegValue) {
        self.keys.insert((hive, k(key)));
        self.values.insert((hive, k(key), k(name)), value);
    }

    pub fn service(&mut self, name: &str, start: u32) {
        self.set(Hive::LocalMachine, &format!(r"{SERVICES}\{name}"), "Start", RegValue::dword(start));
    }

    pub fn get(&self, hive: Hive, key: &str, name: &str) -> Option<&RegValue> {
        self.values.get(&(hive, k(key), k(name)))
    }

    /// Знімок усього реєстру — щоб порівняти «до» і «після».
    pub fn snapshot(&self) -> Vec<((Hive, String, String), RegValue)> {
        let mut all: Vec<_> = self.values.iter().map(|(a, b)| (a.clone(), b.clone())).collect();
        all.sort_by(|a, b| format!("{:?}", a.0).cmp(&format!("{:?}", b.0)));
        all
    }
}

impl Sys for FakeSys {
    fn read_checked(&self, hive: Hive, key: &str, name: &str) -> Result<Option<RegValue>, SysError> {
        if self.unreadable {
            return Err(SysError::Denied);
        }
        Ok(self.values.get(&(hive, k(key), k(name))).cloned())
    }

    fn write(&mut self, hive: Hive, key: &str, name: &str, value: &RegValue) -> Result<(), SysError> {
        let refused = self.denied_value.as_ref().is_some_and(|(n, v)| n == name && v == value);
        if refused || self.denied.contains(&(hive, k(key), k(name))) {
            return Err(SysError::Denied);
        }
        self.set(hive, key, name, value.clone());
        Ok(())
    }

    fn delete(&mut self, hive: Hive, key: &str, name: &str) -> Result<(), SysError> {
        if self.denied.contains(&(hive, k(key), k(name))) {
            return Err(SysError::Denied);
        }
        if self.fail_delete {
            return Err(SysError::Other("delete failed".into()));
        }
        self.values.remove(&(hive, k(key), k(name)));
        Ok(())
    }

    fn key_exists(&self, hive: Hive, key: &str) -> bool {
        self.keys.contains(&(hive, k(key)))
    }

    fn delete_tree(&mut self, hive: Hive, key: &str) -> Result<(), SysError> {
        let prefix = k(key);
        let inside = |p: &str| p == prefix || p.starts_with(&format!("{prefix}\\"));
        self.values.retain(|(h, p, _), _| !(*h == hive && inside(p)));
        self.keys.retain(|(h, p)| !(*h == hive && inside(p)));
        Ok(())
    }

    fn run(&mut self, program: &str, args: &[&str]) -> (i32, String) {
        let line = format!("{program} {}", args.join(" "));
        self.commands.push(line.clone());
        if self.failing.iter().any(|f| line.starts_with(f.as_str())) {
            return (1, "failed".into());
        }
        if self.already_running && line.starts_with("sc start") {
            return (1056, "already running".into());
        }
        match (program, args) {
            ("powercfg", ["/getactivescheme"]) => (0, format!("Power Scheme GUID: {}  (x)", self.active_scheme)),
            ("powercfg", ["/list"]) => (0, self.schemes.iter().map(|g| format!("GUID: {g}\n")).collect()),
            ("powercfg", ["/setactive", guid]) if self.schemes.iter().any(|g| g == guid) => {
                self.active_scheme = guid.to_string();
                (0, String::new())
            }
            ("powercfg", ["/setactive", _]) => (1, "no such scheme".into()),
            ("powercfg", ["-duplicatescheme", _]) => {
                let g = "11111111-2222-3333-4444-555555555555".to_string();
                self.schemes.push(g.clone());
                (0, format!("Power Scheme GUID: {g}  (copy)"))
            }
            ("powercfg", ["/delete", guid]) => {
                self.schemes.retain(|g| g != guid);
                (0, String::new())
            }
            ("powercfg", ["/hibernate", state]) => {
                let on = u32::from(*state == "on");
                self.set(
                    Hive::LocalMachine,
                    r"SYSTEM\CurrentControlSet\Control\Power",
                    "HibernateEnabled",
                    RegValue::dword(on),
                );
                (0, String::new())
            }
            ("sc", ["config", name, "start=", mode]) => {
                let (start, delayed) = match *mode {
                    "disabled" => (4, 0),
                    "auto" => (2, 0),
                    "delayed-auto" => (2, 1),
                    _ => (3, 0),
                };
                let key = format!(r"{SERVICES}\{name}");
                self.set(Hive::LocalMachine, &key, "Start", RegValue::dword(start));
                self.set(Hive::LocalMachine, &key, "DelayedAutostart", RegValue::dword(delayed));
                (0, String::new())
            }
            ("sc", _) | ("secedit", _) => (0, String::new()),
            _ => (1, "unknown command".into()),
        }
    }
}
