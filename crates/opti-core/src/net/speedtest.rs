//! Тест швидкості: чиста статистика (Мбіт/с, медіана й p95 пінгу, приріст, оцінка).
//!
//! Тут немає жодного звернення до мережі: заміри робить оболонка, а сюди приходять сирі
//! результати фаз.

use std::net::Ipv4Addr;

/// Сервер тесту (HTTPS).
pub const HOST: &str = "speed.cloudflare.com";
/// Завантаження: 25 МБ за запит.
pub const DOWN_PATH: &str = "/__down?bytes=25000000";
/// Віддача: POST шматками по `UP_CHUNK` байтів.
pub const UP_PATH: &str = "/__up";
pub const UP_CHUNK: usize = 2_000_000;
/// Тривалість кожної з трьох фаз.
pub const PHASE_MS: u32 = 10_000;
/// Розгін TCP: перші мс фаз завантаження й віддачі не входять у швидкість і пінг під навантаженням.
pub const WARMUP_MS: u32 = 2000;
pub const PING_EVERY_MS: u32 = 100;
pub const PING_TIMEOUT_MS: u32 = 1000;
/// Паралельних з'єднань на фазу.
pub const STREAMS: usize = 4;
/// На лімітному з'єднанні фаза закінчується, щойно набрано стільки байтів.
pub const METERED_CAP: u64 = 100_000_000;
pub const PING_TARGET: Ipv4Addr = Ipv4Addr::new(1, 1, 1, 1);

/// Після розгону має лишитися хоча б стільки замірів, інакше беремо всю фазу.
const MIN_PINGS_AFTER_WARMUP: usize = 10;
/// Коротша за це фаза після розгону не дає надійної швидкості: рахуємо від початку.
const MIN_AFTER_WARMUP_MS: u32 = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Down,
    Up,
}

/// Сирі результати однієї фази.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PhaseRaw {
    pub elapsed_ms: u32,
    pub bytes: u64,
    /// Мс і байти в кінці розгону (`None`, якщо фаза до нього не дожила).
    pub mark: Option<(u32, u64)>,
    /// Пінги: мс від початку фази й затримка (`None` — втрачено).
    pub pings: Vec<(u32, Option<u32>)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PingStats {
    pub median: u32,
    pub p95: u32,
    /// Частка втрачених, %.
    pub loss: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grade {
    Good,
    Noticeable,
    Bad,
    VeryBad,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub down_mbps: f64,
    pub up_mbps: f64,
    pub idle: Option<PingStats>,
    pub down: Option<PingStats>,
    pub up: Option<PingStats>,
    /// Приріст пінгу під навантаженням, мс.
    pub rise: Option<u32>,
    pub grade: Option<Grade>,
    /// Скільки байтів витрачено разом.
    pub traffic: u64,
}

/// Швидкість фази, Мбіт/с: від кінця розгону; якщо після нього менше 500 мс — від початку.
pub fn mbps(raw: &PhaseRaw) -> f64 {
    let (from_ms, from_bytes) = match raw.mark {
        Some((ms, bytes)) if raw.elapsed_ms.saturating_sub(ms) >= MIN_AFTER_WARMUP_MS => (ms, bytes),
        _ => (0, 0),
    };
    let ms = raw.elapsed_ms.saturating_sub(from_ms);
    if ms == 0 {
        return 0.0;
    }
    raw.bytes.saturating_sub(from_bytes) as f64 * 8.0 / (f64::from(ms) / 1000.0) / 1e6
}

/// Жива швидкість фази, байт/с, за замірами `(мс, байтів разом)`. До кінця розгону (`warmup_ms`) —
/// байти за останню секунду: старт, що осів у буферах, не завищує число. Далі, як і в підсумку, —
/// від мітки розгону (перший замір після нього); поки після мітки менше 500 мс — знову остання секунда.
pub fn live_rate(samples: &[(u64, u64)], now_ms: u64, warmup_ms: u64) -> f64 {
    let Some(&(_, last)) = samples.last() else {
        return 0.0;
    };
    let mark = samples.iter().find(|(t, _)| *t >= warmup_ms).filter(|(t, _)| {
        now_ms.saturating_sub(*t) >= u64::from(MIN_AFTER_WARMUP_MS)
    });
    let &(from_ms, from_bytes) = mark.unwrap_or_else(|| {
        // Остання секунда: найпізніший замір не пізніше `now - 1000`, інакше найперший.
        let window = now_ms.saturating_sub(1000);
        samples.iter().rev().find(|(t, _)| *t <= window).unwrap_or(&samples[0])
    });
    let ms = now_ms.saturating_sub(from_ms);
    if ms == 0 {
        return 0.0;
    }
    last.saturating_sub(from_bytes) as f64 / (ms as f64 / 1000.0)
}

/// Медіана, p95 (найближчий ранг) і втрати. `None` — жодної відповіді.
/// З `skip_warmup` розгін відкидається, якщо після нього лишається не менше 10 замірів.
pub fn ping_stats(raw: &PhaseRaw, skip_warmup: bool) -> Option<PingStats> {
    stats(raw, skip_warmup, false)
}

/// Те саме, але з `lost_as_timeout` кожен утрачений пінг рахується як `PING_TIMEOUT_MS`
/// у медіані й p95 (під навантаженням втрата — це найгірша затримка, а не відсутність даних).
fn stats(raw: &PhaseRaw, skip_warmup: bool, lost_as_timeout: bool) -> Option<PingStats> {
    let after = || raw.pings.iter().filter(|(t, _)| *t >= WARMUP_MS);
    let used: Vec<Option<u32>> = if skip_warmup && after().count() >= MIN_PINGS_AFTER_WARMUP {
        after().map(|(_, v)| *v).collect()
    } else {
        raw.pings.iter().map(|(_, v)| *v).collect()
    };
    let total = used.len();
    let got = used.iter().flatten().count();
    if got == 0 && !(lost_as_timeout && total > 0) {
        return None;
    }
    let mut replies: Vec<u32> =
        used.into_iter().filter_map(|v| v.or(lost_as_timeout.then_some(PING_TIMEOUT_MS))).collect();
    replies.sort_unstable();
    let n = replies.len();
    let median = if n % 2 == 1 { replies[n / 2] } else { (replies[n / 2 - 1] + replies[n / 2]).div_ceil(2) };
    let p95 = replies[(95 * n).div_ceil(100) - 1];
    let lost = (total - got) as u32;
    let loss = (lost * 100 + total as u32 / 2) / total as u32;
    Some(PingStats { median, p95, loss })
}

/// Оцінка за приростом пінгу: ≤ 30 мс добре, ≤ 100 помітно, ≤ 300 погано, далі дуже погано.
pub fn grade(rise_ms: u32) -> Grade {
    match rise_ms {
        0..=30 => Grade::Good,
        31..=100 => Grade::Noticeable,
        101..=300 => Grade::Bad,
        _ => Grade::VeryBad,
    }
}

/// Підсумок трьох фаз. Приріст — більша з медіан під навантаженням мінус медіана в спокої
/// (якщо є лише одна з двох, то вона).
pub fn report(idle: &PhaseRaw, down: &PhaseRaw, up: &PhaseRaw) -> Report {
    let idle_stats = ping_stats(idle, false);
    // Утрачені пінги під навантаженням рахуємо як таймаут, але лише коли в спокої є відповіді.
    let count_lost = idle_stats.is_some();
    let down_stats = stats(down, true, count_lost);
    let up_stats = stats(up, true, count_lost);
    let loaded = [down_stats, up_stats].into_iter().flatten().map(|s| s.median).max();
    let rise = idle_stats.zip(loaded).map(|(i, l)| l.saturating_sub(i.median));
    Report {
        down_mbps: mbps(down),
        up_mbps: mbps(up),
        idle: idle_stats,
        down: down_stats,
        up: up_stats,
        rise,
        grade: rise.map(grade),
        traffic: down.bytes + up.bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pings(values: &[Option<u32>]) -> PhaseRaw {
        PhaseRaw {
            pings: values.iter().enumerate().map(|(i, v)| (i as u32 * 100, *v)).collect(),
            ..PhaseRaw::default()
        }
    }

    fn with_median(ms: u32) -> PhaseRaw {
        pings(&[Some(ms)])
    }

    #[test]
    fn grade_bounds() {
        let g = [(0, Grade::Good), (30, Grade::Good), (31, Grade::Noticeable), (100, Grade::Noticeable)];
        for (ms, want) in g {
            assert_eq!(grade(ms), want, "{ms}");
        }
        assert_eq!(grade(101), Grade::Bad);
        assert_eq!(grade(300), Grade::Bad);
        assert_eq!(grade(301), Grade::VeryBad);
    }

    #[test]
    fn p95_is_nearest_rank() {
        let hundred: Vec<_> = (1..=100).map(Some).collect();
        let s = ping_stats(&pings(&hundred), false).expect("є відповіді");
        assert_eq!((s.median, s.p95), (51, 95));
        let twenty: Vec<_> = (1..=20).map(Some).collect();
        assert_eq!(ping_stats(&pings(&twenty), false).expect("є відповіді").p95, 19);
    }

    #[test]
    fn lost_pings_count_as_loss_not_latency() {
        let s = ping_stats(&pings(&[Some(10), None, Some(30), None]), false).expect("є відповіді");
        assert_eq!(s, PingStats { median: 20, p95: 30, loss: 50 });
    }

    #[test]
    fn no_replies_give_no_stats() {
        assert_eq!(ping_stats(&pings(&[None, None]), false), None);
        assert_eq!(ping_stats(&pings(&[]), true), None);
    }

    #[test]
    fn warmup_pings_are_skipped_for_load_phases() {
        let mut raw = PhaseRaw::default();
        raw.pings.extend((0..15).map(|i| (i * 100, Some(500))));
        raw.pings.extend((0..15).map(|i| (2000 + i * 100, Some(40))));
        assert_eq!(ping_stats(&raw, true).expect("є відповіді").median, 40);
        assert_eq!(ping_stats(&raw, false).expect("є відповіді").median, 270);
    }

    #[test]
    fn few_pings_after_warmup_use_whole_phase() {
        let mut raw = PhaseRaw::default();
        raw.pings.extend((0..20).map(|i| (i * 100, Some(500))));
        raw.pings.extend((0..5).map(|i| (2000 + i * 100, Some(40))));
        assert_eq!(ping_stats(&raw, true).expect("є відповіді").median, 500);
    }

    #[test]
    fn mbps_counts_from_mark() {
        let raw = PhaseRaw { elapsed_ms: 10_000, bytes: 125_000_000, mark: Some((2000, 25_000_000)), pings: vec![] };
        assert!((mbps(&raw) - 100.0).abs() < 1e-9);
    }

    #[test]
    fn short_phase_counts_from_start() {
        let raw = PhaseRaw { elapsed_ms: 2300, bytes: 30_000_000, mark: Some((2000, 25_000_000)), pings: vec![] };
        assert!((mbps(&raw) - 30_000_000.0 * 8.0 / 2.3 / 1e6).abs() < 1e-9);
        assert_eq!(mbps(&PhaseRaw::default()), 0.0);
    }

    #[test]
    fn rise_uses_worse_loaded_median() {
        let r = report(&with_median(20), &with_median(45), &with_median(130));
        assert_eq!((r.rise, r.grade), (Some(110), Some(Grade::Bad)));
        let only_down = report(&with_median(20), &with_median(45), &PhaseRaw::default());
        assert_eq!(only_down.rise, Some(25));
    }

    #[test]
    fn lost_pings_under_load_count_as_timeout() {
        let all_lost = pings(&[None, None, None]);
        let r = report(&with_median(20), &with_median(45), &all_lost);
        let up = r.up.expect("рядок віддачі є");
        assert_eq!((up.median, up.p95, up.loss), (1000, 1000, 100));
        assert_eq!((r.rise, r.grade), (Some(980), Some(Grade::VeryBad)));
        // Спокій і далі рахує лише відповіді.
        assert_eq!(ping_stats(&all_lost, false), None);
    }

    #[test]
    fn half_lost_under_load_shifts_median() {
        let half = pings(&[Some(40), None, Some(50), None]);
        let r = report(&with_median(20), &half, &with_median(30));
        let down = r.down.expect("є");
        assert_eq!((down.median, down.p95, down.loss), (525, 1000, 50));
    }

    #[test]
    fn loaded_phases_without_idle_replies_keep_old_rule() {
        let r = report(&pings(&[None]), &pings(&[Some(40), None]), &pings(&[None]));
        assert_eq!((r.down.map(|s| s.median), r.up, r.rise), (Some(40), None, None));
    }

    #[test]
    fn report_without_replies_has_no_grade() {
        let down = PhaseRaw { bytes: 7, ..with_median(45) };
        let up = PhaseRaw { bytes: 5, ..with_median(50) };
        let r = report(&pings(&[None]), &down, &up);
        assert_eq!((r.idle, r.rise, r.grade, r.traffic), (None, None, None, 12));
    }

    #[test]
    fn live_rate_uses_last_second_during_warmup() {
        let samples = [(0, 0), (500, 5_000_000), (1500, 5_100_000)];
        let rate = live_rate(&samples, 1500, 2000);
        assert!((rate - 100_000.0).abs() < 1e-6, "{rate}");
        assert_eq!(live_rate(&[], 0, 2000), 0.0);
    }

    #[test]
    fn live_rate_counts_from_the_mark_after_warmup() {
        let samples = [(0, 0), (1000, 9_000_000), (2000, 20_000_000), (3000, 32_500_000)];
        let rate = live_rate(&samples, 3000, 2000);
        assert!((rate - 12_500_000.0).abs() < 1e-6, "{rate}");
        // Мітка щойно стала: ще немає надійного вікна, беремо останню секунду.
        let just = [(0, 0), (1000, 9_000_000), (2000, 20_000_000), (2100, 21_000_000)];
        let rate = live_rate(&just, 2100, 2000);
        assert!((rate - 12_000_000.0 / 1.1).abs() < 1e-3, "{rate}");
    }
}
