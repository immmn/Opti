//! Картки «Тест швидкості» і «DNS»: рядки, примітки й дії будуються чистими функціями,
//! без Slint, тож їх можна перевірити тестами. Збирає вхідні дані й прив'язує моделі `netpage`.

use crate::speedtest::State;
use crate::NetRow;
use opti_core::i18n;
use opti_core::net::dns::Measured;
use opti_core::net::fixes::DnsSaved;
use opti_core::net::speedtest::{grade, Grade, Phase, PingStats};
use opti_core::system::format;
use std::net::Ipv4Addr;

/// Результати тесту DNS разом з тим, для чого вони зняті.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnsRun {
    /// GUID адаптера маршруту під час тесту.
    pub adapter: String,
    /// Його DNS під час тесту: від них залежить, хто «поточний».
    pub current: Vec<Ipv4Addr>,
    /// Відсортовані результати.
    pub list: Vec<Measured>,
}

impl DnsRun {
    /// Результати ще чинні, лише якщо адаптер маршруту й його DNS ті самі, що були на тесті.
    pub fn fresh(&self, adapter: &str, current: &[Ipv4Addr]) -> bool {
        self.adapter.eq_ignore_ascii_case(adapter) && self.current == current
    }
}

/// Що потрібно, щоб показати картку DNS.
#[derive(Debug, Default)]
pub struct DnsInput {
    /// Поточні DNS адаптера маршруту.
    pub current: Vec<Ipv4Addr>,
    /// Результати тесту, уже відсортовані; `None` — тест ще не робили.
    pub results: Option<Vec<Measured>>,
    pub running: bool,
    /// Чи є в системі зміна DNS (Windows 10 2004+).
    pub supported: bool,
    /// Копія для відкату цього адаптера.
    pub saved: Option<DnsSaved>,
    /// Дія, що триває (`NetRow::id`).
    pub busy: Option<String>,
    /// Підсумки дій: (id, текст, тон).
    pub statuses: Vec<(String, String, &'static str)>,
}

/// Рядок з рівнем, без кнопок.
fn row(level: &str, title: String, text: String) -> NetRow {
    NetRow { level: level.into(), title: title.into(), text: text.into(), ..NetRow::default() }
}

fn mbps(value: f64) -> String {
    format!("{} {}", format::one_decimal(value), i18n::t("speed.mbit"))
}

fn ms(value: u32) -> String {
    i18n::tv("net.test.ms", &[("ms", &value.to_string())])
}

fn grade_key(grade: Grade) -> &'static str {
    match grade {
        Grade::Good => "net.test.grade.good",
        Grade::Noticeable => "net.test.grade.noticeable",
        Grade::Bad => "net.test.grade.bad",
        Grade::VeryBad => "net.test.grade.very_bad",
    }
}

fn grade_level(grade: Option<Grade>) -> &'static str {
    match grade {
        Some(Grade::Good) => "ok",
        Some(Grade::Noticeable) => "warn",
        Some(Grade::Bad | Grade::VeryBad) => "bad",
        None => "unknown",
    }
}

/// Чи можна зараз перевіряти DNS: є адаптер маршруту (дані готові), DNS не змінюється,
/// тест DNS і тест швидкості не йдуть (вони б заважали один одному).
pub fn dns_test_allowed(has_route: bool, dns_running: bool, changing: bool, speed_running: bool) -> bool {
    has_route && !dns_running && !changing && !speed_running
}

/// Що робить клік по кнопці тесту швидкості.
#[derive(Debug, PartialEq, Eq)]
pub enum SpeedClick {
    Start,
    Stop,
    Ignore,
}

/// Іде тест — зупиняємо; не йде — запускаємо, але не поки триває тест DNS.
pub fn speed_click(speed_running: bool, dns_running: bool) -> SpeedClick {
    match (speed_running, dns_running) {
        (true, _) => SpeedClick::Stop,
        (false, false) => SpeedClick::Start,
        (false, true) => SpeedClick::Ignore,
    }
}

/// Пінг під навантаженням: медіана, гірші 5 %, приріст проти спокою, втрати.
fn load_text(load: &PingStats, idle: Option<&PingStats>) -> String {
    let rise = idle.map_or(String::new(), |i| {
        i18n::tv("net.test.rise", &[("ms", &load.median.saturating_sub(i.median).to_string())])
    });
    let mut text = i18n::tv(
        "net.test.load",
        &[("median", &load.median.to_string()), ("p95", &load.p95.to_string()), ("rise", &rise)],
    );
    if load.loss > 0 {
        text.push_str(&i18n::tv("net.test.loss", &[("loss", &load.loss.to_string())]));
    }
    text
}

/// Рядки, примітка й підпис дії картки «Тест швидкості».
pub fn test_view(state: &State, metered: bool) -> (Vec<NetRow>, String, String) {
    match state {
        State::Idle => (Vec::new(), i18n::t("net.test.hint"), i18n::t("net.test.start")),
        State::Confirm => {
            let ask = NetRow {
                id: "test:confirm".into(),
                button: i18n::t("net.test.confirm_go").into(),
                undo: i18n::t("net.test.confirm_cancel").into(),
                ..row("warn", i18n::t("net.test.confirm_title"), i18n::t("net.test.metered"))
            };
            (vec![ask], String::new(), i18n::t("net.test.start"))
        }
        State::Running { phase, mbps: now, ping, .. } => {
            let (n, name) = match phase {
                Phase::Idle => (1, "net.test.phase.idle"),
                Phase::Down => (2, "net.test.phase.down"),
                Phase::Up => (3, "net.test.phase.up"),
            };
            let title = i18n::tv("net.test.phase", &[("n", &n.to_string()), ("name", &i18n::t(name))]);
            let text = match (phase, ping) {
                (Phase::Idle, Some(p)) => i18n::tv("net.test.live_ping", &[("ping", &p.to_string())]),
                (Phase::Idle, None) => String::new(),
                (_, Some(p)) => i18n::tv("net.test.live", &[("speed", &mbps(*now)), ("ping", &p.to_string())]),
                (_, None) => i18n::tv("net.test.live_speed", &[("speed", &mbps(*now))]),
            };
            (vec![row("info", title, text)], String::new(), i18n::t("net.test.stop"))
        }
        State::Done(r) => {
            let level = grade_level(r.grade);
            let mut rows = vec![
                row("info", i18n::t("net.test.down"), mbps(r.down_mbps)),
                row("info", i18n::t("net.test.up"), mbps(r.up_mbps)),
            ];
            if let Some(idle) = &r.idle {
                rows.push(row("info", i18n::t("net.test.idle"), ms(idle.median)));
            }
            for (key, load) in [("net.test.load_down", &r.down), ("net.test.load_up", &r.up)] {
                if let Some(load) = load {
                    // Колір рядка — за його власним приростом, а не за найгіршою фазою.
                    let own = r.idle.as_ref().map(|i| grade(load.median.saturating_sub(i.median)));
                    let own = if own.is_some() { grade_level(own) } else { level };
                    rows.push(row(own, i18n::t(key), load_text(load, r.idle.as_ref())));
                }
            }
            rows.push(match (r.grade, r.rise) {
                (Some(grade), Some(rise)) => {
                    let mut text = i18n::tv("net.test.grade_text", &[("ms", &rise.to_string())]);
                    if grade != Grade::Good {
                        let advice = if metered { "net.test.advice.phone" } else { "net.test.advice.router" };
                        text = format!("{text}\n{}", i18n::t(advice));
                    }
                    let title = i18n::tv("net.test.grade", &[("grade", &i18n::t(grade_key(grade)))]);
                    row(level, title, text)
                }
                _ => row(level, i18n::t("net.test.grade_unknown"), i18n::t("net.test.ping_unknown")),
            });
            let note = i18n::tv("net.test.traffic", &[("size", &format::bytes(r.traffic))]);
            (rows, note, i18n::t("net.test.again"))
        }
        State::Failed(code) => (
            vec![row(
                "bad",
                i18n::t("net.test.failed"),
                i18n::tv("net.test.failed_text", &[("code", &code.to_string())]),
            )],
            String::new(),
            i18n::t("net.test.retry"),
        ),
    }
}

/// Рядки, примітка й підпис дії картки «DNS».
pub fn dns_view(input: &DnsInput) -> (Vec<NetRow>, String, String) {
    // Підсумок дії під рядком: триває чи скінчилась.
    let with_status = |mut r: NetRow, id: &str| {
        let (text, tone) = if input.busy.as_deref() == Some(id) {
            (i18n::t("net.fix.working"), "neutral")
        } else {
            input
                .statuses
                .iter()
                .find(|(row, _, _)| row == id)
                .map_or((String::new(), ""), |(_, t, tone)| (t.clone(), *tone))
        };
        r.status = text.into();
        r.tone = tone.into();
        r
    };
    let mut rows = Vec::new();
    match &input.results {
        None => {
            if !input.current.is_empty() {
                let list = input.current.iter().map(Ipv4Addr::to_string).collect::<Vec<_>>().join(", ");
                // Результатів немає, тож рядок, під яким стояв підсумок зміни, зник: показуємо його тут
                // (дія, що триває, або остання зі змін DNS).
                let id = input
                    .busy
                    .iter()
                    .chain(input.statuses.iter().rev().map(|(id, _, _)| id))
                    .find(|id| {
                        id.starts_with("dns:")
                            && (id.as_str() != "dns:undo" || input.saved.is_none() || !input.supported)
                    })
                    .cloned()
                    .unwrap_or_default();
                rows.push(with_status(row("info", i18n::t("net.dns.current"), list), &id));
            }
        }
        Some(list) => {
            let fastest = list.iter().position(|m| m.ms.is_some());
            for (i, m) in list.iter().enumerate() {
                let level = match (m.ms, fastest == Some(i)) {
                    (None, _) => "bad",
                    (Some(_), true) => "ok",
                    (Some(_), false) => "info",
                };
                let mut parts = Vec::new();
                if m.provider {
                    parts.push(m.addr.to_string());
                }
                parts.push(m.ms.map_or_else(|| i18n::t("net.dns.silent"), ms));
                if m.current {
                    parts.push(i18n::t("net.dns.current_mark"));
                }
                if fastest == Some(i) {
                    parts.push(i18n::t("net.dns.fastest"));
                }
                let mut r = row(level, m.name.clone(), parts.join(" · "));
                if m.provider {
                    let id = format!("dns:{}", m.name);
                    if input.supported && !m.current && m.ms.is_some() {
                        r.button = i18n::t("net.dns.use").into();
                    }
                    r = with_status(NetRow { id: id.clone().into(), ..r }, &id);
                }
                rows.push(r);
            }
        }
    }
    if let Some(saved) = input.saved.as_ref().filter(|_| input.supported) {
        let text = if saved.manual {
            i18n::tv("net.dns.saved_manual", &[("list", &saved.servers.join(", "))])
        } else {
            i18n::t("net.dns.saved_auto")
        };
        let undo = NetRow {
            id: "dns:undo".into(),
            undo: i18n::t("net.fix.undo").into(),
            ..row("info", i18n::t("net.dns.saved"), text)
        };
        rows.push(with_status(undo, "dns:undo"));
    }
    let note = if !input.supported {
        i18n::t("net.dns.old_windows")
    } else if input.running {
        i18n::t("net.dns.running")
    } else if input.results.is_none() {
        i18n::t("net.dns.hint")
    } else {
        String::new()
    };
    (rows, note, i18n::t("net.dns.test"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use opti_core::net::dns::{self, PROVIDERS};
    use opti_core::net::speedtest::Report;

    fn t(key: &str) -> String {
        i18n::t(key)
    }

    fn stats(median: u32, p95: u32) -> Option<PingStats> {
        Some(PingStats { median, p95, loss: 0 })
    }

    fn report(rise: Option<u32>, grade: Option<Grade>) -> Report {
        Report {
            down_mbps: 93.4,
            up_mbps: 12.2,
            idle: stats(20, 24),
            down: stats(130, 210),
            up: stats(60, 90),
            rise,
            grade,
            traffic: 180_000_000,
        }
    }

    #[test]
    fn idle_shows_start_only() {
        let (rows, note, action) = test_view(&State::Idle, false);
        assert!(rows.is_empty());
        assert_eq!(note, t("net.test.hint"));
        assert_eq!(action, t("net.test.start"));
    }

    #[test]
    fn confirm_row_has_start_and_cancel() {
        let (rows, _, _) = test_view(&State::Confirm, true);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id.as_str(), "test:confirm");
        assert!(!rows[0].button.is_empty() && !rows[0].undo.is_empty());
        assert_eq!(rows[0].text.as_str(), t("net.test.metered"));
    }

    #[test]
    fn running_offers_stop() {
        let state = State::Running {
            phase: opti_core::net::speedtest::Phase::Down,
            elapsed_ms: 4000,
            mbps: 50.0,
            ping: Some(40),
        };
        let (rows, _, action) = test_view(&state, false);
        assert_eq!(action, t("net.test.stop"));
        assert!(rows[0].title.contains('2') && rows[0].title.contains('3'));
        assert!(rows[0].text.contains("40"));
    }

    #[test]
    fn done_rows_carry_grade_level() {
        let (rows, note, action) = test_view(&State::Done(report(Some(110), Some(Grade::Bad))), false);
        assert_eq!(action, t("net.test.again"));
        assert!(note.contains("172"), "{note}");
        let loaded = rows.iter().find(|r| r.text.contains("210")).expect("рядок під завантаженням");
        assert_eq!(loaded.level.as_str(), "bad");
        assert!(rows.last().is_some_and(|r| r.level.as_str() == "bad"));
    }

    #[test]
    fn done_without_grade_says_ping_unknown() {
        let (rows, _, _) = test_view(&State::Done(report(None, None)), false);
        let last = rows.last().expect("рядок оцінки");
        assert_eq!(last.level.as_str(), "unknown");
        assert!(last.text.contains(&t("net.test.ping_unknown")));
        assert!(!rows.iter().any(|r| r.text.contains(&t("net.test.advice.router"))));
    }

    #[test]
    fn advice_depends_on_metered() {
        let done = State::Done(report(Some(60), Some(Grade::Noticeable)));
        let text = |metered| test_view(&done, metered).0.last().expect("оцінка").text.to_string();
        assert!(text(true).contains(&t("net.test.advice.phone")));
        assert!(text(false).contains(&t("net.test.advice.router")));
        let good = State::Done(report(Some(5), Some(Grade::Good)));
        let last = test_view(&good, false).0.last().expect("оцінка").text.to_string();
        assert!(!last.contains(&t("net.test.advice.router")) && !last.contains(&t("net.test.advice.phone")));
    }

    #[test]
    fn failed_shows_bad_row_with_code() {
        let (rows, _, action) = test_view(&State::Failed(12029), false);
        assert_eq!(rows[0].level.as_str(), "bad");
        assert!(rows[0].text.contains("12029"));
        assert_eq!(action, t("net.test.retry"));
    }

    fn input(results: Option<Vec<Measured>>) -> DnsInput {
        DnsInput { current: vec![PROVIDERS[0].1[0]], results, supported: true, ..DnsInput::default() }
    }

    fn measured(current: &[Ipv4Addr]) -> Vec<Measured> {
        let mut list = dns::targets(current);
        for (i, m) in list.iter_mut().enumerate() {
            m.ms = Some(10 + i as u32);
        }
        dns::rank(list)
    }

    fn use_ids(rows: &[NetRow]) -> Vec<String> {
        rows.iter().filter(|r| !r.button.is_empty()).map(|r| r.id.to_string()).collect()
    }

    #[test]
    fn dns_before_test_has_no_use_buttons() {
        let (rows, note, _) = dns_view(&input(None));
        assert!(rows.iter().all(|r| !r.id.starts_with("dns:")));
        assert!(rows.iter().all(|r| r.button.is_empty()));
        assert_eq!(note, t("net.dns.hint"));
    }

    #[test]
    fn dns_after_test_offers_all_but_current() {
        let (rows, _, _) = dns_view(&input(Some(measured(&[PROVIDERS[0].1[0]]))));
        let ids = use_ids(&rows);
        assert_eq!(ids.len(), 4, "{ids:?}");
        assert!(!ids.contains(&format!("dns:{}", PROVIDERS[0].0)));
        let fastest = &rows[0];
        assert_eq!(fastest.level.as_str(), "ok");
        assert_eq!(rows[1].level.as_str(), "info");
    }

    #[test]
    fn dns_silent_server_is_bad_without_button() {
        let mut list = measured(&[]);
        list.last_mut().expect("рядки").ms = None;
        let (rows, _, _) = dns_view(&input(Some(list)));
        let last = rows.last().expect("рядки");
        assert_eq!(last.level.as_str(), "bad");
        assert!(last.button.is_empty());
        assert!(last.text.contains(&t("net.dns.silent")));
    }

    #[test]
    fn dns_without_support_has_no_buttons() {
        let mut i = input(Some(measured(&[PROVIDERS[0].1[0]])));
        i.supported = false;
        i.saved = Some(DnsSaved { adapter: "{A}".into(), manual: false, servers: vec![] });
        let (rows, note, _) = dns_view(&i);
        assert!(rows.iter().all(|r| r.button.is_empty() && r.undo.is_empty()));
        assert_eq!(note, t("net.dns.old_windows"));
    }

    #[test]
    fn dns_undo_row_when_saved() {
        let mut i = input(None);
        i.saved = Some(DnsSaved { adapter: "{A}".into(), manual: true, servers: vec!["9.9.9.9".into()] });
        let (rows, _, _) = dns_view(&i);
        let undo = rows.iter().find(|r| r.id.as_str() == "dns:undo").expect("рядок відкату");
        assert!(!undo.undo.is_empty());
        assert!(undo.text.contains("9.9.9.9"));
    }

    #[test]
    fn dns_foreign_current_gets_its_own_row() {
        let router = Ipv4Addr::new(192, 168, 1, 1);
        let (rows, _, _) = dns_view(&input(Some(measured(&[router]))));
        assert!(rows.iter().any(|r| r.title.as_str() == "192.168.1.1" && r.id.is_empty() && r.button.is_empty()));
        assert_eq!(use_ids(&rows).len(), 5);
    }

    #[test]
    fn dns_results_are_fresh_only_for_the_same_adapter_and_dns() {
        let cf = PROVIDERS[0].1[0];
        let run = DnsRun { adapter: "{A}".into(), current: vec![cf], list: measured(&[cf]) };
        assert!(run.fresh("{a}", &[cf]));
        // Інший адаптер маршруту (Wi-Fi → кабель).
        assert!(!run.fresh("{B}", &[cf]));
        // DNS змінили (Opti, частково чи ззовні).
        assert!(!run.fresh("{A}", &[PROVIDERS[1].1[0]]));
        assert!(!run.fresh("{A}", &[]));
    }

    #[test]
    fn dns_running_has_note_and_status_shows() {
        let mut i = input(None);
        i.running = true;
        i.statuses = vec![("dns:undo".into(), "Готово".into(), "ok")];
        let (rows, note, _) = dns_view(&i);
        assert_eq!(note, t("net.dns.running"));
        assert!(rows.iter().any(|r| r.status.as_str() == "Готово"));
    }

    #[test]
    fn load_rows_use_their_own_rise() {
        // Спокій 20: завантаження +25 (добре), віддача +110 (погано).
        let r = Report { up: stats(130, 210), down: stats(45, 60), ..report(Some(110), Some(Grade::Bad)) };
        let (rows, _, _) = test_view(&State::Done(r), false);
        let down = rows.iter().find(|r| r.title.as_str() == t("net.test.load_down")).expect("завантаження");
        let up = rows.iter().find(|r| r.title.as_str() == t("net.test.load_up")).expect("віддача");
        assert_eq!((down.level.as_str(), up.level.as_str()), ("ok", "bad"));
        assert_eq!(rows.last().map(|r| r.level.as_str().to_string()), Some("bad".to_string()));
        // Помітний приріст — попередження.
        let r = Report { down: stats(70, 80), ..report(Some(50), Some(Grade::Noticeable)) };
        let (rows, _, _) = test_view(&State::Done(r), false);
        let down = rows.iter().find(|r| r.title.as_str() == t("net.test.load_down")).expect("завантаження");
        assert_eq!(down.level.as_str(), "warn");
    }

    #[test]
    fn dns_and_speed_tests_exclude_each_other() {
        assert!(dns_test_allowed(true, false, false, false));
        assert!(!dns_test_allowed(false, false, false, false), "ще немає адаптера маршруту");
        assert!(!dns_test_allowed(true, true, false, false));
        assert!(!dns_test_allowed(true, false, true, false));
        assert!(!dns_test_allowed(true, false, false, true), "іде тест швидкості");
        assert_eq!(speed_click(false, false), SpeedClick::Start);
        assert_eq!(speed_click(true, false), SpeedClick::Stop);
        assert_eq!(speed_click(false, true), SpeedClick::Ignore);
    }
}
