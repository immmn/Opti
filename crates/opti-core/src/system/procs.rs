//! Вкладка «Процеси»: знімок процесів → програми (групи за іменем exe) із часткою процесора.
//!
//! Чиста логіка без WinAPI: знімок збирає `opti-win`, тут лише групування, відсотки й порядок.

use std::cmp::Reverse;
use std::collections::HashMap;

/// Один процес у знімку системи.
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub pid: u32,
    /// Час створення (FILETIME як u64); 0 — невідомо.
    pub created: u64,
    /// Ім'я exe в нижньому регістрі (`chrome.exe`).
    pub name: String,
    /// Повний шлях exe; `None` — процес не відкрився.
    pub path: Option<String>,
    /// Сумарний час процесора (ядро + користувач), одиниці 100 нс.
    pub cpu_time: u64,
    /// Робочий набір, байти.
    pub memory: u64,
}

/// Програма: усі процеси з одним ім'ям exe.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    /// Ім'я exe в нижньому регістрі — ключ групи.
    pub key: String,
    /// Перший відомий шлях exe.
    pub path: Option<String>,
    /// (pid, час створення) кожного процесу.
    pub pids: Vec<(u32, u64)>,
    /// % від усього процесора, 0–100.
    pub cpu: f64,
    pub memory: u64,
    pub protected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Cpu,
    Memory,
}

/// Пам'ятає час процесора кожного процесу між вимірами.
#[derive(Debug, Default)]
pub struct Table {
    prev: HashMap<(u32, u64), u64>,
}

/// Системні процеси, які не можна завершувати.
const PROTECTED: &[&str] = &[
    "system",
    "idle",
    "registry",
    "memory compression",
    "secure system",
    "csrss.exe",
    "wininit.exe",
    "winlogon.exe",
    "services.exe",
    "lsass.exe",
    "lsaiso.exe",
    "smss.exe",
    "svchost.exe",
    "dwm.exe",
    "explorer.exe",
    "fontdrvhost.exe",
    "sihost.exe",
    "ctfmon.exe",
    "audiodg.exe",
    "msmpeng.exe",
    "spoolsv.exe",
    "taskhostw.exe",
    "conhost.exe",
    "runtimebroker.exe",
    "searchhost.exe",
    "startmenuexperiencehost.exe",
    "shellexperiencehost.exe",
    "textinputhost.exe",
    "securityhealthservice.exe",
    "wudfhost.exe",
    "dllhost.exe",
];

/// Чи можна завершувати процес із таким ім'ям exe (без урахування pid).
pub fn is_protected_name(name: &str) -> bool {
    PROTECTED.iter().any(|p| p.eq_ignore_ascii_case(name))
}

impl Table {
    /// `elapsed_100ns` — реальний час від попереднього виміру; `cores` ≥ 1; `own_pid` — pid самої Opti.
    pub fn update(&mut self, samples: &[Sample], elapsed_100ns: u64, cores: u32, own_pid: u32) -> Vec<Group> {
        let capacity = elapsed_100ns as f64 * f64::from(cores.max(1));
        let mut next = HashMap::with_capacity(samples.len());
        let mut groups: Vec<Group> = Vec::new();
        let mut index: HashMap<String, usize> = HashMap::new();

        for s in samples.iter().filter(|s| s.pid != 0) {
            let key = (s.pid, s.created);
            // Новий процес або перевикористаний pid (інший `created`) не має попереднього виміру.
            let delta = self.prev.get(&key).map_or(0, |&p| s.cpu_time.saturating_sub(p));
            next.insert(key, s.cpu_time);

            let i = *index.entry(s.name.clone()).or_insert_with(|| {
                groups.push(Group {
                    key: s.name.clone(),
                    path: None,
                    pids: Vec::new(),
                    cpu: 0.0,
                    memory: 0,
                    protected: is_protected_name(&s.name),
                });
                groups.len() - 1
            });
            let g = &mut groups[i];
            if g.path.is_none() {
                g.path.clone_from(&s.path);
            }
            g.pids.push(key);
            g.memory += s.memory;
            if capacity > 0.0 {
                g.cpu += delta as f64 / capacity * 100.0;
            }
            g.protected |= s.pid == 4 || s.pid == own_pid;
        }
        for g in &mut groups {
            g.cpu = g.cpu.clamp(0.0, 100.0);
        }
        // Зниклі процеси забуваються: `prev` повністю замінюється поточним знімком.
        self.prev = next;
        groups
    }
}

/// Сортує за `by`, при рівності — за показаною назвою (`title`, без огляду на регістр), далі
/// за ключем. Процесор порівнюється з точністю, з якою його видно (0.1 %): інакше рядки з
/// однаковим «0.1%» мінялися б місцями від виміру до виміру.
pub fn sort(groups: &mut [Group], by: Sort, title: impl Fn(&Group) -> String) {
    groups.sort_by_cached_key(|g| {
        let load = match by {
            Sort::Cpu => (g.cpu * 10.0).round() as u64,
            Sort::Memory => g.memory,
        };
        (Reverse(load), title(g).to_lowercase(), g.key.clone())
    });
}

/// Розставляє групи в порядку `order` (ключі); нових у `order` — у кінець у поточному порядку, зниклих — немає.
pub fn keep_order(groups: Vec<Group>, order: &[String]) -> Vec<Group> {
    let mut rest = groups;
    let mut out = Vec::with_capacity(rest.len());
    for key in order {
        if let Some(i) = rest.iter().position(|g| &g.key == key) {
            out.push(rest.remove(i));
        }
    }
    out.extend(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(pid: u32, created: u64, name: &str, cpu_time: u64, memory: u64) -> Sample {
        Sample { pid, created, name: name.into(), path: None, cpu_time, memory }
    }

    fn g(key: &str, cpu: f64, memory: u64) -> Group {
        Group { key: key.into(), path: None, pids: vec![], cpu, memory, protected: false }
    }

    const SEC: u64 = 10_000_000;

    #[test]
    fn first_sample_of_a_process_counts_zero_cpu() {
        let mut t = Table::default();
        let r = t.update(&[s(10, 1, "a.exe", 50 * SEC, 1)], SEC, 4, 1);
        assert_eq!(r[0].cpu, 0.0);
    }

    #[test]
    fn cpu_is_the_share_of_all_cores() {
        let mut t = Table::default();
        t.update(&[s(10, 1, "a.exe", 0, 1)], SEC, 4, 1);
        let r = t.update(&[s(10, 1, "a.exe", SEC, 1)], SEC, 4, 1);
        assert!((r[0].cpu - 25.0).abs() < 1e-9);
    }

    #[test]
    fn reused_pid_is_a_new_process() {
        let mut t = Table::default();
        t.update(&[s(10, 1, "a.exe", 900 * SEC, 1)], SEC, 4, 1);
        let r = t.update(&[s(10, 2, "b.exe", 5, 1)], SEC, 4, 1);
        assert_eq!(r[0].cpu, 0.0);
    }

    #[test]
    fn processes_with_one_exe_form_one_group() {
        let mut t = Table::default();
        let a = [s(10, 1, "chrome.exe", 0, 100), s(11, 1, "code.exe", 0, 7), s(12, 1, "chrome.exe", 0, 200)];
        t.update(&a, SEC, 1, 1);
        let b =
            [s(10, 1, "chrome.exe", SEC / 10, 100), s(11, 1, "code.exe", 0, 7), s(12, 1, "chrome.exe", SEC / 5, 200)];
        let r = t.update(&b, SEC, 1, 1);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].key, "chrome.exe");
        assert_eq!(r[0].pids.len(), 2);
        assert_eq!(r[0].memory, 300);
        assert!((r[0].cpu - 30.0).abs() < 1e-9);
    }

    #[test]
    fn idle_process_is_not_listed() {
        let mut t = Table::default();
        let r = t.update(&[s(0, 0, "system idle process", 0, 0)], SEC, 1, 1);
        assert!(r.is_empty());
    }

    #[test]
    fn system_and_own_processes_are_protected() {
        assert!(is_protected_name("svchost.exe"));
        assert!(is_protected_name("Explorer.EXE"));
        assert!(!is_protected_name("notepad.exe"));
        let mut t = Table::default();
        let r = t.update(
            &[
                s(10, 1, "notepad.exe", 0, 1),
                s(20, 1, "opti.exe", 0, 1),
                s(4, 1, "weird.exe", 0, 1),
                s(30, 1, "svchost.exe", 0, 1),
            ],
            SEC,
            1,
            20,
        );
        let p = |k: &str| r.iter().find(|g| g.key == k).expect("група є").protected;
        assert!(!p("notepad.exe"));
        assert!(p("opti.exe"));
        assert!(p("weird.exe"));
        assert!(p("svchost.exe"));
    }

    #[test]
    fn every_ruled_name_is_protected() {
        let names: [&str; 31] = [
            "system",
            "idle",
            "registry",
            "memory compression",
            "secure system",
            "csrss.exe",
            "wininit.exe",
            "winlogon.exe",
            "services.exe",
            "lsass.exe",
            "lsaiso.exe",
            "smss.exe",
            "svchost.exe",
            "dwm.exe",
            "explorer.exe",
            "fontdrvhost.exe",
            "sihost.exe",
            "ctfmon.exe",
            "audiodg.exe",
            "msmpeng.exe",
            "spoolsv.exe",
            "taskhostw.exe",
            "conhost.exe",
            "runtimebroker.exe",
            "searchhost.exe",
            "startmenuexperiencehost.exe",
            "shellexperiencehost.exe",
            "textinputhost.exe",
            "securityhealthservice.exe",
            "wudfhost.exe",
            "dllhost.exe",
        ];
        for n in names {
            assert!(is_protected_name(n), "{n}");
            assert!(is_protected_name(&n.to_uppercase()), "{n}");
        }
        assert!(is_protected_name("Memory Compression"));
    }

    #[test]
    fn vanished_processes_are_forgotten() {
        let mut t = Table::default();
        t.update(&[s(10, 1, "a.exe", 0, 1)], SEC, 1, 1);
        t.update(&[s(11, 1, "b.exe", 0, 1)], SEC, 1, 1);
        let r = t.update(&[s(10, 1, "a.exe", 5 * SEC, 1)], SEC, 1, 1);
        assert_eq!(r[0].cpu, 0.0);
        assert_eq!(t.prev.len(), 1);
    }

    fn key_title(g: &Group) -> String {
        g.key.clone()
    }

    #[test]
    fn sort_by_cpu_then_name() {
        let mut v = vec![g("b", 5.0, 0), g("c", 9.0, 0), g("a", 5.0, 0)];
        sort(&mut v, Sort::Cpu, key_title);
        let keys: Vec<_> = v.iter().map(|g| g.key.as_str()).collect();
        assert_eq!(keys, ["c", "a", "b"]);
    }

    #[test]
    fn sort_by_memory() {
        let mut v = vec![g("a", 0.0, 1), g("b", 0.0, 3), g("c", 0.0, 2)];
        sort(&mut v, Sort::Memory, key_title);
        let keys: Vec<_> = v.iter().map(|g| g.key.as_str()).collect();
        assert_eq!(keys, ["b", "c", "a"]);
    }

    /// Назви навмисно не в порядку ключів, а «beta»/«Charlie» перевіряють регістр.
    fn title_of(g: &Group) -> String {
        match g.key.as_str() {
            "a.exe" => "Charlie",
            "z.exe" => "beta",
            _ => "Alpha",
        }
        .to_string()
    }

    #[test]
    fn equal_visible_cpu_is_ordered_by_title() {
        // 0.01 % і 0.04 % на екрані однакові («0%»): порядок — за назвою, без огляду на регістр.
        let mut v = vec![g("a.exe", 0.04, 0), g("z.exe", 0.01, 0), g("m.exe", 1.0, 0)];
        sort(&mut v, Sort::Cpu, title_of);
        let keys: Vec<_> = v.iter().map(|g| g.key.as_str()).collect();
        assert_eq!(keys, ["m.exe", "z.exe", "a.exe"], "1.0 % вище за 0.04 %, далі beta < Charlie");
        // Наступний вимір з іншими дрібними значеннями — той самий порядок.
        let mut v = vec![g("a.exe", 0.01, 0), g("z.exe", 0.04, 0), g("m.exe", 1.0, 0)];
        sort(&mut v, Sort::Cpu, title_of);
        let keys: Vec<_> = v.iter().map(|g| g.key.as_str()).collect();
        assert_eq!(keys, ["m.exe", "z.exe", "a.exe"]);
    }

    #[test]
    fn equal_memory_is_ordered_by_title() {
        let mut v = vec![g("a.exe", 0.0, 5), g("z.exe", 0.0, 5), g("m.exe", 0.0, 9)];
        sort(&mut v, Sort::Memory, title_of);
        let keys: Vec<_> = v.iter().map(|g| g.key.as_str()).collect();
        assert_eq!(keys, ["m.exe", "z.exe", "a.exe"]);
    }

    #[test]
    fn frozen_order_keeps_rows_and_appends_new_ones() {
        let v = vec![g("a", 0.0, 0), g("c", 0.0, 0), g("b", 0.0, 0)];
        let order = ["b".to_string(), "d".to_string(), "a".to_string()];
        let r = keep_order(v, &order);
        let keys: Vec<_> = r.iter().map(|g| g.key.as_str()).collect();
        assert_eq!(keys, ["b", "a", "c"]);
    }

    #[test]
    fn cpu_share_is_clamped() {
        let mut t = Table::default();
        t.update(&[s(10, 1, "a.exe", 0, 1)], SEC, 1, 1);
        let r = t.update(&[s(10, 1, "a.exe", 5 * SEC, 1)], SEC, 1, 1);
        assert_eq!(r[0].cpu, 100.0);
    }
}
