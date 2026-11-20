//! Поради вкладки «Мережа»: які пункти показати у зведенні й до якої картки вони ведуть.

use crate::net::fixes::FixState;
use crate::net::watch::{Kind, Outage};

/// Що відомо про підключення й журнал за 7 днів.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AdviceInput {
    /// Є Wi-Fi-адаптер.
    pub wifi: bool,
    pub fixes: FixState,
    /// Мережі, на які Windows перейшла з волі «користувача» (код 3), без повторів.
    pub switched_to: Vec<String>,
    /// Обриви Wi-Fi (крім коду 3) і «телефон не відповідає» (крім кабелю) за 7 днів.
    pub phone_drops: u32,
    /// Та сама мережа видна на 5 ГГц із добрим сигналом, а підключено на 2,4 ГГц.
    pub band_5_available: bool,
    /// Гігабітна карта працює на 100 Мбіт/с.
    pub link_warning: bool,
    /// Поточне підключення — кабель: енергозбереження Wi-Fi зараз нічого не вирішує.
    pub wired: bool,
}

/// Пункт зведення: ключ тексту й картка, до якої прокрутити.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chip {
    pub key: &'static str,
    pub card: &'static str,
    /// Назва мережі для `{name}`; порожньо — без підстановки.
    pub name: String,
}

/// Поради для телефона — від стількох обривів за 7 днів (рішення 8 плану: окремого коду «точка
/// доступу зникла» в журналі немає; ціна помилки — зайва порада).
pub const PHONE_DROPS: u32 = 2;
/// Код причини «користувач обрав нове підключення»: Windows перейшла на іншу мережу.
const SWITCHED: u32 = 3;
const DAY: i64 = 86_400;
/// «За тиждень» — сьогодні й шість попередніх днів, як у [`crate::net::journal::Journal::stats`].
const WEEK_DAYS: i64 = 7;

/// Пункти зведення в порядку важливості. Усе про Wi-Fi — лише коли Wi-Fi-адаптер є.
pub fn chips(input: &AdviceInput) -> Vec<Chip> {
    let chip = |key, card| Chip { key, card, name: String::new() };
    let mut out = Vec::new();
    if input.wifi {
        if !input.fixes.power_ok && !input.wired {
            out.push(chip("net.chip.power", "fixes"));
        }
        if !input.fixes.sleep_ok && !input.wired {
            out.push(chip("net.chip.sleep", "fixes"));
        }
        if !input.switched_to.is_empty() {
            out.push(Chip { name: input.switched_to.join(", "), ..chip("net.chip.switched", "networks") });
        }
        if phone_tips(input) {
            out.push(chip("net.chip.phone", "phone"));
        }
        if input.band_5_available {
            out.push(chip("net.chip.band", "fixes"));
        }
    }
    if input.link_warning {
        out.push(chip("net.chip.cable", "adapters"));
    }
    out
}

/// Чи показувати поради для телефона.
pub fn phone_tips(input: &AdviceInput) -> bool {
    input.wifi && input.phone_drops >= PHONE_DROPS
}

/// З журналу за 7 днів (за місцевим часом зі зсувом `utc_offset_secs`): мережі, на які перейшла
/// Windows (код 3, без повторів, у порядку журналу), і кількість обривів «для поради телефону».
pub fn week(entries: &[Outage], now: i64, utc_offset_secs: i32) -> (Vec<String>, u32) {
    let day = |t: i64| (t + i64::from(utc_offset_secs)).div_euclid(DAY);
    let today = day(now);
    let mut switched: Vec<String> = Vec::new();
    let mut drops = 0;
    for entry in entries.iter().filter(|e| (today - WEEK_DAYS + 1..=today).contains(&day(e.start))) {
        match entry.kind {
            Kind::WifiDropped if entry.code == Some(SWITCHED) => {
                if let Some(next) = entry.next.as_ref().filter(|n| !switched.contains(n)) {
                    switched.push(next.clone());
                }
            }
            // Роутер, що мовчить на кабелі, — не телефон. Старі записи (`None`) рахуються, як і раніше.
            Kind::GatewaySilent if entry.wifi == Some(false) => {}
            Kind::WifiDropped | Kind::GatewaySilent => drops += 1,
            Kind::NoInternet | Kind::OwnRestart => {}
        }
    }
    (switched, drops)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 20_000 * DAY + 12 * 3600;

    fn fine() -> AdviceInput {
        AdviceInput { wifi: true, fixes: FixState { power_ok: true, sleep_ok: true }, ..AdviceInput::default() }
    }

    fn keys(input: &AdviceInput) -> Vec<&'static str> {
        chips(input).iter().map(|c| c.key).collect()
    }

    #[test]
    fn no_chips_when_all_fine() {
        assert!(chips(&fine()).is_empty());
    }

    #[test]
    fn power_and_sleep_chips_only_with_wifi() {
        let broken = AdviceInput { fixes: FixState { power_ok: false, sleep_ok: false }, ..fine() };
        let found = chips(&broken);
        assert_eq!(keys(&broken), vec!["net.chip.power", "net.chip.sleep"]);
        assert!(found.iter().all(|c| c.card == "fixes"));
        // Без Wi-Fi — жодного пункту про Wi-Fi, навіть коли «виправлення» не діють.
        let no_wifi = AdviceInput {
            wifi: false,
            switched_to: vec!["Home".into()],
            phone_drops: 5,
            band_5_available: true,
            ..broken
        };
        assert!(chips(&no_wifi).is_empty());
    }

    #[test]
    fn power_chips_hidden_while_on_cable() {
        let broken = AdviceInput { fixes: FixState { power_ok: false, sleep_ok: false }, ..fine() };
        let wired = AdviceInput { wired: true, ..broken };
        assert!(chips(&wired).is_empty());
        // Кабельне попередження живе окремо й лишається.
        assert_eq!(keys(&AdviceInput { link_warning: true, ..wired }), vec!["net.chip.cable"]);
    }

    #[test]
    fn switched_network_chip_names_network() {
        let input = AdviceInput { switched_to: vec!["Home".into(), "Office".into()], ..fine() };
        let chip = chips(&input).into_iter().find(|c| c.key == "net.chip.switched").expect("пункт");
        assert_eq!(chip.card, "networks");
        assert_eq!(chip.name, "Home, Office");
    }

    #[test]
    fn phone_tips_after_two_drops() {
        let one = AdviceInput { phone_drops: 1, ..fine() };
        assert!(chips(&one).is_empty());
        assert!(!phone_tips(&one));
        let two = AdviceInput { phone_drops: 2, ..fine() };
        assert_eq!(keys(&two), vec!["net.chip.phone"]);
        assert_eq!(chips(&two)[0].card, "phone");
        assert!(phone_tips(&two));
    }

    #[test]
    fn band_chip_needs_5ghz() {
        assert!(!keys(&fine()).contains(&"net.chip.band"));
        let input = AdviceInput { band_5_available: true, ..fine() };
        assert_eq!(chips(&input), vec![Chip { key: "net.chip.band", card: "fixes", name: String::new() }]);
    }

    #[test]
    fn cable_chip_does_not_need_wifi() {
        let input = AdviceInput { wifi: false, link_warning: true, ..AdviceInput::default() };
        assert_eq!(keys(&input), vec!["net.chip.cable"]);
        assert_eq!(chips(&input)[0].card, "adapters");
    }

    fn outage(start: i64, kind: Kind, code: Option<u32>, next: Option<&str>) -> Outage {
        Outage {
            start,
            secs: 10,
            kind,
            network: "iPhone".into(),
            next: next.map(String::from),
            reason: None,
            code,
            reconnected: None,
            wifi: None,
        }
    }

    #[test]
    fn week_counts_phone_drops_and_switched_networks() {
        let entries = vec![
            outage(NOW - 100, Kind::WifiDropped, Some(3), Some("Home")),
            outage(NOW - 200, Kind::WifiDropped, Some(3), Some("Home")),
            outage(NOW - 300, Kind::WifiDropped, Some(3), Some("Office")),
            // Код 3 без мережі — нікуди не перейшов.
            outage(NOW - 350, Kind::WifiDropped, Some(3), None),
            outage(NOW - 400, Kind::WifiDropped, Some(0), None),
            outage(NOW - 500, Kind::WifiDropped, None, None),
            outage(NOW - 600, Kind::GatewaySilent, None, None),
            // Не рахуються: інші типи й записи старші за тиждень.
            outage(NOW - 700, Kind::NoInternet, None, None),
            outage(NOW - 800, Kind::OwnRestart, None, None),
            outage(NOW - 8 * DAY, Kind::GatewaySilent, None, None),
            outage(NOW - 8 * DAY, Kind::WifiDropped, Some(3), Some("Old")),
        ];
        let (switched, drops) = week(&entries, NOW, 0);
        assert_eq!(switched, vec!["Home".to_string(), "Office".to_string()]);
        assert_eq!(drops, 3);
    }

    #[test]
    fn router_silent_on_cable_is_not_a_phone_drop() {
        let silent = |wifi| Outage { wifi, ..outage(NOW - 100, Kind::GatewaySilent, None, None) };
        // На кабелі роутер мовчить — до телефона це не стосується.
        assert_eq!(week(&[silent(Some(false)), silent(Some(false))], NOW, 0).1, 0);
        assert_eq!(week(&[silent(Some(true)), silent(Some(true))], NOW, 0).1, 2);
        // Старі записи — як і раніше: невідомо, тож рахуються.
        assert_eq!(week(&[silent(None)], NOW, 0).1, 1);
    }
}
