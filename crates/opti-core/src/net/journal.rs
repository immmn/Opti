//! Журнал обривів (`<тека даних>/net-journal.json`): лише завершені обриви, новіші першими,
//! за останні 30 днів і не більше 500 записів.

use crate::net::watch::{Kind, Outage};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

const DAY: i64 = 86_400;
/// Скільки днів зберігати.
const KEEP_DAYS: i64 = 30;
/// Найбільше записів.
const MAX_ENTRIES: usize = 500;
/// «За тиждень» — сьогодні й шість попередніх днів.
const WEEK_DAYS: i64 = 7;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Journal {
    entries: Vec<Outage>,
}

/// Зведення для вкладки: обриви сьогодні й за 7 днів за місцевим часом.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stats {
    pub today: u32,
    pub week: u32,
    /// Найчастіша причина від Windows за 7 днів.
    pub top_reason: Option<String>,
    /// Код цієї причини, якщо записаний: за ним вкладка показує власний текст.
    pub top_code: Option<u32>,
}

impl Journal {
    /// Читає журнал; відсутній чи зіпсований файл — порожній журнал.
    pub fn load(path: &Path) -> Journal {
        crate::fsutil::read_json(path).unwrap_or_default()
    }

    /// Зберігає файл цілком або ніяк (тимчасовий файл + перейменування).
    pub fn save(&self, path: &Path) -> io::Result<()> {
        crate::fsutil::write_json(path, self)
    }

    /// Додає обрив на його місце за початком і прибирає старше 30 днів (від `now`, unix-секунди)
    /// та понад 500 записів.
    pub fn push(&mut self, outage: Outage, now: i64) {
        let at = self.entries.partition_point(|e| e.start > outage.start);
        self.entries.insert(at, outage);
        let oldest = now - KEEP_DAYS * DAY;
        self.entries.retain(|e| e.start >= oldest);
        self.entries.truncate(MAX_ENTRIES);
    }

    /// Журнал із готових записів (наприклад, копії [`Journal::entries`]): новіші першими.
    pub fn from_entries(mut entries: Vec<Outage>) -> Journal {
        entries.sort_by_key(|e| std::cmp::Reverse(e.start));
        Journal { entries }
    }

    /// Записи, новіші першими.
    pub fn entries(&self) -> &[Outage] {
        &self.entries
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Обриви сьогодні й за 7 днів (сьогодні й шість днів перед ним) за місцевим часом
    /// зі зсувом `utc_offset_secs`. Власний перезапуск адаптера — не обрив і не рахується.
    pub fn stats(&self, now: i64, utc_offset_secs: i32) -> Stats {
        let day = |t: i64| (t + i64::from(utc_offset_secs)).div_euclid(DAY);
        let today = day(now);
        let mut stats = Stats::default();
        // (код, текст першого — найновішого — запису, скільки разів). Записи з кодом групуються
        // за кодом: Windows пише ту саму причину мовою системи, і мова могла змінитися.
        let mut reasons: Vec<(Option<u32>, &str, u32)> = Vec::new();
        for entry in self.entries.iter().filter(|e| e.kind != Kind::OwnRestart) {
            let d = day(entry.start);
            if d > today || d <= today - WEEK_DAYS {
                continue;
            }
            stats.week += 1;
            if d == today {
                stats.today += 1;
            }
            if let Some(reason) = entry.reason.as_deref() {
                let same = |(code, text, _): &&mut (Option<u32>, &str, u32)| match entry.code {
                    Some(c) => *code == Some(c),
                    None => code.is_none() && *text == reason,
                };
                match reasons.iter_mut().find(same) {
                    Some((_, _, count)) => *count += 1,
                    None => reasons.push((entry.code, reason, 1)),
                }
            }
        }
        // За рівної кількості — та, що трапилась останньою (записи йдуть від новіших).
        let mut top: Option<(Option<u32>, &str, u32)> = None;
        for (code, reason, count) in reasons {
            if top.is_none_or(|(_, _, best)| count > best) {
                top = Some((code, reason, count));
            }
        }
        stats.top_reason = top.map(|(_, reason, _)| reason.to_string());
        stats.top_code = top.and_then(|(code, _, _)| code);
        stats
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::watch::{By, Kind, Outage};
    use std::fs;
    use std::path::PathBuf;

    const DAY: i64 = 86_400;
    /// Північ за UTC.
    const MIDNIGHT: i64 = 20_000 * DAY;

    fn outage(start: i64, kind: Kind, reason: Option<&str>) -> Outage {
        Outage {
            start,
            secs: 12,
            kind,
            network: "iPhone".into(),
            next: None,
            reason: reason.map(String::from),
            code: None,
            reconnected: None,
            wifi: None,
        }
    }

    fn at(start: i64) -> Outage {
        outage(start, Kind::GatewaySilent, None)
    }

    fn temp_file(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("opti-journal-{}-{name}", std::process::id())).join("net-journal.json")
    }

    #[test]
    fn push_keeps_newest_first_and_trims_to_500() {
        let now = MIDNIGHT;
        let mut j = Journal::default();
        for i in 0..510 {
            j.push(at(now - 1000 + i), now);
        }
        // Старіший обрив, що закінчився пізніше, стає на своє місце за початком.
        j.push(at(now - 995), now);
        let starts: Vec<i64> = j.entries().iter().map(|o| o.start).collect();
        assert_eq!(starts.len(), 500);
        assert_eq!(starts[0], now - 1000 + 509);
        assert!(starts.windows(2).all(|w| w[0] >= w[1]), "{starts:?}");
    }

    #[test]
    fn push_drops_entries_older_than_30_days() {
        let now = MIDNIGHT;
        let mut j = Journal::default();
        j.push(at(now - 31 * DAY), now - 2 * DAY);
        j.push(at(now - 29 * DAY), now - 2 * DAY);
        assert_eq!(j.entries().len(), 2);
        j.push(at(now), now);
        let starts: Vec<i64> = j.entries().iter().map(|o| o.start).collect();
        assert_eq!(starts, vec![now, now - 29 * DAY]);
        j.push(at(now - 40 * DAY), now);
        assert_eq!(j.entries().len(), 2);
    }

    #[test]
    fn stats_count_today_and_week_in_local_time() {
        let now = MIDNIGHT + 10 * 3600;
        let mut j = Journal::default();
        // UTC+2: 23:30 UTC попередньої доби — це 01:30 сьогодні.
        j.push(at(MIDNIGHT - 1800), now);
        // 21:30 UTC попередньої доби — це 23:30 учора.
        j.push(at(MIDNIGHT - 2 * 3600 - 1800), now);
        // Шостий день тому — ще в тижні; сьомий — уже ні.
        j.push(at(MIDNIGHT - 6 * DAY + 3600), now);
        j.push(at(MIDNIGHT - 7 * DAY + 3600), now);
        // Власний перезапуск адаптера — не обрив.
        j.push(outage(MIDNIGHT + 3600, Kind::OwnRestart, Some("перезапуск")), now);
        let stats = j.stats(now, 7200);
        assert_eq!((stats.today, stats.week), (1, 3));
        let utc = j.stats(now, 0);
        assert_eq!((utc.today, utc.week), (0, 3));
    }

    #[test]
    fn stats_top_reason_is_most_frequent() {
        let now = MIDNIGHT;
        let mut j = Journal::default();
        assert_eq!(j.stats(now, 0), Stats { today: 0, week: 0, top_reason: None, top_code: None });
        j.push(outage(now - 100, Kind::WifiDropped, Some("сигнал")), now);
        j.push(outage(now - 200, Kind::WifiDropped, Some("драйвер")), now);
        j.push(outage(now - 300, Kind::WifiDropped, Some("драйвер")), now);
        j.push(at(now - 400), now);
        j.push(at(now - 500), now);
        j.push(at(now - 600), now);
        // Причина поза тижнем не рахується.
        for i in 0..5 {
            j.push(outage(now - 10 * DAY - i, Kind::WifiDropped, Some("сигнал")), now);
        }
        assert_eq!(j.stats(now, 0).top_reason.as_deref(), Some("драйвер"));
    }

    #[test]
    fn from_entries_orders_newest_first() {
        let j = Journal::from_entries(vec![at(10), at(30), at(20)]);
        let starts: Vec<i64> = j.entries().iter().map(|o| o.start).collect();
        assert_eq!(starts, vec![30, 20, 10]);
    }

    #[test]
    fn stats_top_reason_groups_by_code() {
        let now = MIDNIGHT;
        let coded =
            |start, code, reason: &str| Outage { code: Some(code), ..outage(start, Kind::WifiDropped, Some(reason)) };
        let mut j = Journal::default();
        // Той самий код — та сама причина, хоч Windows писала її різними мовами.
        j.push(coded(now - 100, 0, "Сеть отключена драйвером."), now);
        j.push(coded(now - 200, 0, "The network is disconnected by the driver."), now);
        j.push(coded(now - 300, 3, "Пользователь выбрал новое подключение."), now);
        j.push(outage(now - 400, Kind::WifiDropped, Some("Без коду")), now);
        let stats = j.stats(now, 0);
        assert_eq!(stats.top_code, Some(0));
        assert_eq!(stats.top_reason.as_deref(), Some("Сеть отключена драйвером."));
        // Без коду — за текстом, як і раніше.
        let mut j = Journal::default();
        j.push(outage(now - 100, Kind::WifiDropped, Some("сигнал")), now);
        assert_eq!(j.stats(now, 0).top_code, None);
    }

    #[test]
    fn broken_journal_loads_empty() {
        let path = temp_file("broken");
        fs::create_dir_all(path.parent().expect("тека")).expect("тека");
        fs::write(&path, "{oops").expect("запис");
        assert!(Journal::load(&path).entries().is_empty());
        assert!(Journal::load(Path::new("Z:/no/such/net-journal.json")).entries().is_empty());
        let _ = fs::remove_dir_all(path.parent().expect("тека"));
    }

    #[test]
    fn journal_round_trips() {
        let path = temp_file("roundtrip");
        let now = MIDNIGHT;
        let mut j = Journal::default();
        j.push(at(now - 50), now);
        j.push(
            Outage {
                next: Some("Home".into()),
                reconnected: Some(By::Opti),
                ..outage(now - 10, Kind::WifiDropped, Some("Користувач обрав нове підключення"))
            },
            now,
        );
        j.save(&path).expect("запис");
        let loaded = Journal::load(&path);
        assert_eq!(loaded, j);
        assert_eq!(loaded.entries().len(), 2);
        let mut cleared = loaded;
        cleared.clear();
        assert!(cleared.entries().is_empty());
        let _ = fs::remove_dir_all(path.parent().expect("тека"));
    }
}
