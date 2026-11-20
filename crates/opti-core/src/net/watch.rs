//! Сторож з'єднання: автомат без побічних дій.
//!
//! Оболонка раз на [`STEP_MS`] пінгує шлюз та інтернет і передає результати в [`Watch::step`],
//! а події WLAN — у [`Watch::wifi`]. Автомат вирішує, чи це обрив і якого типу, коли
//! перепідключати Wi-Fi і що записати в журнал. `at` — мілісекунди монотонного годинника
//! від старту, `wall` — unix-секунди (для журналу).

use serde::{Deserialize, Serialize};

/// Крок сторожа.
pub const STEP_MS: u64 = 2000;
/// Скільки пропусків поспіль — обрив.
pub const MISSES: u32 = 3;
/// Скільки пропусків поспіль без жодної відповіді від початку підключення (≈ 20 с), щоб вирішити,
/// що ціль просто не відповідає на пінг: шлюз пропускається, інтернет перевіряється через TCP.
/// Менше не можна: підключення може підніматися повільно.
pub const NEVER_ANSWERED: u32 = 10;
/// Стрибок між кроками, довший за цей, — сон ПК: скидання, а не обрив.
pub const SLEEP_GAP_MS: u64 = 10_000;
/// Скільки чекати, чи Windows підключиться сама, перш ніж перепідключати.
pub const WINDOWS_GRACE_MS: u64 = 5000;
/// Перепідключати не довше за стільки від обриву.
pub const RECONNECT_LIMIT_MS: u64 = 600_000;
/// Паузи між спробами перепідключення; після останньої — вона ж.
pub const BACKOFF_MS: [u64; 5] = [5000, 10_000, 20_000, 40_000, 60_000];
/// Коди причини відключення, після яких Opti не перепідключає: Windows перейшла на іншу мережу
/// за вибором користувача (3), політика автопідключення (5), Wi-Fi вимкнено, режим «У літаку»
/// чи сон (11), тимчасове відключення (13).
pub const NO_RECONNECT: [u32; 4] = [3, 5, 11, 13];
/// Коди, що не пишуться в журнал: дія користувача, сон, тимчасове відключення.
const NOT_RECORDED: [u32; 3] = [5, 11, 13];

/// Скільки спроб перепідключення за один обрив.
pub const RECONNECT_ATTEMPTS: u32 = 6;

/// Скільки чекати після попередньої спроби перед спробою номер `attempt` (з нуля): 2 с · 2^n, не
/// більше хвилини. `None` — спробу пропустити: вичерпано [`RECONNECT_ATTEMPTS`] або справжнього SSID
/// профілю немає серед видимих. Порожній `visible` — «невідомо» (немає дозволу на розташування), а
/// не «мережі не видно»; `ssid == None` (не вдалося з'ясувати чи мережа прихована) — теж не заважає.
pub fn reconnect_delay(attempt: u32, visible: &[String], ssid: Option<&str>) -> Option<std::time::Duration> {
    if attempt >= RECONNECT_ATTEMPTS || ssid.is_some_and(|ssid| !visible.is_empty() && !visible.iter().any(|s| s == ssid)) {
        return None;
    }
    Some(std::time::Duration::from_secs((2u64 << attempt).min(60)))
}

/// Спроби перепідключення в межах одного обриву.
#[derive(Debug, Default)]
pub struct Retry {
    attempts: u32,
    /// Мілісекунди (монотонні) останньої спроби.
    last: Option<u64>,
}

impl Retry {
    /// Чи пробувати зараз (`at` — мілісекунди монотонного годинника); якщо так, спробу враховано.
    pub fn allow(&mut self, at: u64, visible: &[String], ssid: Option<&str>) -> bool {
        let Some(delay) = reconnect_delay(self.attempts, visible, ssid) else { return false };
        let due = self.last.is_none_or(|last| at.saturating_sub(last) >= delay.as_millis() as u64);
        if due {
            self.attempts += 1;
            self.last = Some(at);
        }
        due
    }

    /// З'єднання повернулося: наступний обрив починає з нуля.
    pub fn reset(&mut self) {
        *self = Retry::default();
    }
}

/// Результат однієї перевірки.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Probe {
    /// Відповідь за стільки мілісекунд.
    Reply(u32),
    Lost,
    /// Не перевірялося (шлюз пропущено, шлюзу немає).
    Skipped,
}

/// Один крок сторожа.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tick {
    /// Мілісекунди від старту, монотонно.
    pub at: u64,
    /// Unix-секунди.
    pub wall: i64,
    /// Чи підключено Wi-Fi; `None` — Wi-Fi-адаптера немає.
    pub wifi_connected: Option<bool>,
    pub gateway: Probe,
    pub internet: Probe,
    /// Поточне підключення (маршрут `0.0.0.0/0` з найменшою метрикою): SSID або назва адаптера.
    /// Порожнє — маршруту за замовчуванням немає (тоді й `via_wifi` — `false`).
    pub connection: String,
    /// Поточне підключення (маршрут за замовчуванням) — це Wi-Fi-адаптер.
    pub via_wifi: bool,
    /// `connection` — тимчасова назва Wi-Fi (назва адаптера), бо мережа ще невідома. Перша
    /// справжня назва після неї — те саме підключення, а не нове.
    pub provisional: bool,
}

/// Тип обриву.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Обірвався Wi-Fi.
    WifiDropped,
    /// Телефон чи роутер не відповідає, хоч Wi-Fi є.
    GatewaySilent,
    /// Шлюз відповідає, інтернет — ні.
    NoInternet,
    /// Opti сама перезапустила адаптер.
    OwnRestart,
}

/// Хто відновив Wi-Fi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum By {
    Windows,
    Opti,
}

/// Завершений обрив — запис журналу.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outage {
    /// Початок, unix-секунди.
    pub start: i64,
    /// Тривалість у секундах.
    pub secs: u32,
    pub kind: Kind,
    /// Профіль Wi-Fi або назва адаптера.
    pub network: String,
    /// Профіль, до якого Wi-Fi підключився після обриву, якщо інший.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    /// Причина від Windows (мовою Windows).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Код причини відключення Wi-Fi.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reconnected: Option<By>,
    /// Обрив стався на Wi-Fi (`true`) чи на кабелі (`false`); `None` — старий запис, невідомо.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wifi: Option<bool>,
}

/// Подія WLAN.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WifiEvent {
    Connected { profile: String },
    Disconnected { profile: String, code: u32, reason: String },
}

/// Що має зробити оболонка.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Записати обрив у журнал.
    Record(Outage),
    /// Підключити цей профіль Wi-Fi (якщо мережа видна й радіо ввімкнене).
    Reconnect { profile: String },
}

/// Момент: монотонний і настінний час.
#[derive(Debug, Clone, Copy)]
struct Mark {
    at: u64,
    wall: i64,
}

/// Обрив шлюзу чи інтернету, що ще триває.
#[derive(Debug, Clone)]
struct Open {
    kind: Kind,
    since: Mark,
    network: String,
    /// Підключення в момент обриву — Wi-Fi.
    wifi: bool,
}

impl Open {
    fn finish(self, end: u64) -> Outage {
        Outage {
            start: self.since.wall,
            secs: secs(self.since.at, end),
            kind: self.kind,
            network: self.network,
            next: None,
            reason: None,
            code: None,
            reconnected: None,
            wifi: Some(self.wifi),
        }
    }
}

/// Тривалість у цілих секундах (з округленням).
fn secs(from: u64, to: u64) -> u32 {
    u32::try_from(to.saturating_sub(from).saturating_add(500) / 1000).unwrap_or(u32::MAX)
}

/// Настінний час моменту `at`, зведений від відомої позначки `known`.
fn wall_at(known: Mark, at: u64) -> i64 {
    let ms = |t: u64| i64::try_from(t).unwrap_or(i64::MAX);
    known.wall + ms(at).saturating_sub(ms(known.at)).div_euclid(1000)
}

/// Серія перевірок однієї цілі (шлюзу чи інтернету).
#[derive(Debug, Default)]
struct Series {
    /// Пропуски поспіль.
    misses: u32,
    /// Перший пропуск серії — початок можливого обриву.
    first: Option<Mark>,
    /// Відповідала хоч раз у цьому підключенні.
    replied: bool,
    open: Option<Open>,
}

impl Series {
    /// Відповідь: серія скінчилася; повертає обрив, що тривав.
    fn reply(&mut self) -> Option<Open> {
        self.replied = true;
        self.restart();
        self.open.take()
    }

    fn miss(&mut self, now: Mark) {
        if self.misses == 0 {
            self.first = Some(now);
        }
        self.misses += 1;
    }

    /// Рахувати пропуски наново.
    fn restart(&mut self) {
        self.misses = 0;
        self.first = None;
    }
}

/// Wi-Fi відключився і ще не підключився.
#[derive(Debug)]
struct WifiDown {
    since: Mark,
    profile: String,
    code: u32,
    reason: String,
    /// `None` — не пишеться в журнал (дія користувача, сон).
    kind: Option<Kind>,
    reconnect: bool,
    /// Скільки спроб перепідключення вже минуло.
    attempts: usize,
}

impl WifiDown {
    /// Час наступної спроби: розклад рахується від відключення, а не від попередньої спроби.
    fn next_try(&self) -> u64 {
        let pauses: u64 = (0..self.attempts).map(|i| BACKOFF_MS[i.min(BACKOFF_MS.len() - 1)]).sum();
        self.since.at + WINDOWS_GRACE_MS + pauses
    }
}

/// Сторож з'єднання.
#[derive(Debug)]
pub struct Watch {
    /// Останній крок.
    last: Option<Mark>,
    /// Останнє непорожнє `Tick::connection`.
    connection: Option<String>,
    /// `connection` — тимчасова назва Wi-Fi (`Tick::provisional`).
    provisional: bool,
    /// Останній профіль Wi-Fi з подій.
    profile: Option<String>,
    gateway: Series,
    internet: Series,
    gateway_skipped: bool,
    internet_via_tcp: bool,
    /// Поточне підключення в останньому кроці з маршрутом — Wi-Fi.
    via_wifi: bool,
    down: Option<WifiDown>,
    /// Обриви, що почалися до цього моменту включно, — власний перезапуск адаптера.
    restart_until: Option<u64>,
    reconnect: bool,
}

impl Default for Watch {
    fn default() -> Self {
        Watch {
            last: None,
            connection: None,
            provisional: false,
            profile: None,
            gateway: Series::default(),
            internet: Series::default(),
            gateway_skipped: false,
            internet_via_tcp: false,
            via_wifi: false,
            down: None,
            restart_until: None,
            reconnect: true,
        }
    }
}

impl Watch {
    pub fn new() -> Watch {
        Watch::default()
    }

    /// Чи перепідключати Wi-Fi (`settings.net.reconnect`, типово так). Без нього
    /// `Action::Reconnect` немає, і відновлення зараховується Windows.
    pub fn set_reconnect(&mut self, on: bool) {
        self.reconnect = on;
    }

    /// Обриви, що почнуться до `until` (мс від старту) включно, — це Opti перезапускає адаптер:
    /// вони пишуться як [`Kind::OwnRestart`] і не перепідключаються.
    pub fn expect_restart(&mut self, until: u64) {
        self.restart_until = Some(until);
    }

    /// Шлюз у цьому підключенні не відповів на пінг жодного разу за [`NEVER_ANSWERED`] кроків —
    /// його не пінгуємо.
    pub fn gateway_skipped(&self) -> bool {
        self.gateway_skipped
    }

    /// ICMP до інтернету в цьому підключенні не відповів жодного разу за [`NEVER_ANSWERED`]
    /// кроків — інтернет перевіряємо через TCP.
    pub fn internet_via_tcp(&self) -> bool {
        self.internet_via_tcp
    }

    /// Тип і початок (unix-секунди) обриву, що триває зараз.
    /// Обрив поточного підключення (на кабелі він можливий і під час обриву Wi-Fi) — першим.
    pub fn current(&self) -> Option<(Kind, i64)> {
        let open = self.gateway.open.as_ref().or(self.internet.open.as_ref());
        open.map(|open| (open.kind, open.since.wall))
            .or_else(|| self.down.as_ref().and_then(|down| down.kind.map(|kind| (kind, down.since.wall))))
    }

    /// Крок сторожа (раз на [`STEP_MS`]): що записати в журнал і кого перепідключити.
    pub fn step(&mut self, tick: Tick) -> Vec<Action> {
        let mut actions = Vec::new();
        let now = Mark { at: tick.at, wall: tick.wall };
        match self.last {
            Some(last) if tick.at.saturating_sub(last.at) > SLEEP_GAP_MS => self.slept(),
            Some(_) => {}
            // Подія Wi-Fi прийшла раніше за перший крок: її настінний час ще не було з чим звести.
            None => {
                if let Some(down) = &mut self.down {
                    down.since.wall = wall_at(now, down.since.at);
                }
            }
        }
        self.last = Some(now);
        let no_route = tick.connection.is_empty();
        // Без маршруту `via_wifi` — `false`, але підключення, що зникло, лишається тим, чим було.
        if !no_route {
            self.via_wifi = tick.via_wifi;
        }
        if !no_route && self.connection.as_deref() != Some(tick.connection.as_str()) {
            // Тимчасова назва Wi-Fi → перша справжня: те саме підключення, лише назване. Обриви, що
            // тривають, дістають справжню назву.
            let named = self.provisional && tick.via_wifi && !tick.provisional;
            if named {
                for series in [&mut self.gateway, &mut self.internet] {
                    if let Some(open) = series.open.as_mut() {
                        open.network.clone_from(&tick.connection);
                    }
                }
            } else if self.connection.is_some() {
                self.close(tick.at, &mut actions);
                self.forget_connection();
            }
            self.connection = Some(tick.connection);
        }
        if !no_route {
            self.provisional = tick.provisional;
        }
        // Wi-Fi уже підключений, хоч подію Connected пропущено: обрив не має застигнути.
        if tick.wifi_connected == Some(true) {
            self.wifi_back(tick.at, None, &mut actions);
        }
        if let Some(down) = &mut self.down {
            let next = down.next_try();
            if down.reconnect && self.reconnect && tick.at >= next && next <= down.since.at + RECONNECT_LIMIT_MS {
                actions.push(Action::Reconnect { profile: down.profile.clone() });
                down.attempts += 1;
                // Пропущені спроби (кроки рідші за паузи) не наздоганяємо.
                while down.next_try() <= tick.at {
                    down.attempts += 1;
                }
            }
            // Поки обірваний Wi-Fi — це поточне підключення (або іншого маршруту немає взагалі),
            // шлюз та інтернет окремо не рахуються: це один обрив. На кабелі вони стежаться далі.
            if tick.via_wifi || no_route {
                return actions;
            }
        }
        // Маршрут зник без обриву Wi-Fi (висмикнули кабель, втрачено DHCP): шлюзу немає, і оболонка
        // його не пінгує. Шлюз, що відповідав, рахуємо пропуском — це «роутер мовчить», а не «немає
        // інтернету» з комп'ютером «у порядку». Шлюз, що не відповідав ніколи, не перевіриш, тож
        // і «немає інтернету» без маршруту не буває.
        let (gateway, internet) = match (no_route, self.gateway.replied) {
            (true, true) => (Probe::Lost, tick.internet),
            (true, false) => (tick.gateway, Probe::Skipped),
            (false, _) => (tick.gateway, tick.internet),
        };
        self.probe_gateway(gateway, now, &mut actions);
        self.probe_internet(internet, now, &mut actions);
        actions
    }

    /// Подія WLAN у момент `at` (мс від старту, той самий годинник, що й `Tick::at`).
    pub fn wifi(&mut self, at: u64, event: WifiEvent) -> Vec<Action> {
        let mut actions = Vec::new();
        match event {
            WifiEvent::Disconnected { profile, code, reason } => {
                if self.down.is_some() {
                    return actions;
                }
                // Що встигло обірватися раніше на Wi-Fi, закінчилося разом з ним.
                if self.via_wifi {
                    self.close(at, &mut actions);
                }
                let own = self.restart_until.is_some_and(|until| at <= until);
                let kind = if own {
                    Some(Kind::OwnRestart)
                } else if NOT_RECORDED.contains(&code) {
                    None
                } else {
                    Some(Kind::WifiDropped)
                };
                let since = Mark { at, wall: self.last.map_or(0, |last| wall_at(last, at)) };
                let reconnect = !own && !NO_RECONNECT.contains(&code);
                self.profile = Some(profile.clone());
                self.down = Some(WifiDown { since, profile, code, reason, kind, reconnect, attempts: 0 });
            }
            WifiEvent::Connected { profile } => {
                self.wifi_back(at, Some(&profile), &mut actions);
                if self.profile.as_deref() != Some(profile.as_str()) {
                    self.forget_connection();
                }
                self.profile = Some(profile);
            }
        }
        actions
    }

    /// Wi-Fi знову підключений (`profile` — з події; з кроку він невідомий): обрив закінчився.
    fn wifi_back(&mut self, at: u64, profile: Option<&str>, actions: &mut Vec<Action>) {
        let Some(down) = self.down.take() else { return };
        let Some(kind) = down.kind else { return };
        let next = profile.filter(|p| *p != down.profile).map(String::from);
        let by = if next.is_none() && down.attempts > 0 { By::Opti } else { By::Windows };
        actions.push(Action::Record(Outage {
            start: down.since.wall,
            secs: secs(down.since.at, at),
            kind,
            network: down.profile,
            next,
            reason: (!down.reason.is_empty()).then_some(down.reason),
            code: Some(down.code),
            reconnected: Some(by),
            wifi: Some(true),
        }));
    }

    fn probe_gateway(&mut self, probe: Probe, now: Mark, actions: &mut Vec<Action>) {
        match probe {
            Probe::Skipped => {}
            Probe::Reply(_) => {
                self.gateway_skipped = false;
                if let Some(open) = self.gateway.reply() {
                    actions.push(Action::Record(open.finish(now.at)));
                    // Пропуски інтернету під час обриву шлюзу — той самий обрив: рахуємо наново.
                    self.internet.restart();
                }
            }
            // Пропущений шлюз не рахуємо, навіть якщо його все ж пінгували.
            Probe::Lost if self.gateway_skipped => {}
            Probe::Lost => {
                self.gateway.miss(now);
                if !self.gateway.replied {
                    // Шлюз у цьому підключенні ще не відповідав: обриву не пишемо. Після
                    // NEVER_ANSWERED пропусків він просто не відповідає на пінг (так налаштовано
                    // роутер), а не мовчить.
                    if self.gateway.misses >= NEVER_ANSWERED {
                        self.gateway_skipped = true;
                        self.gateway.restart();
                    }
                    return;
                }
                if self.gateway.misses < MISSES || self.gateway.open.is_some() {
                    return;
                }
                let since = self.gateway.first.unwrap_or(now);
                if let Some(open) = self.internet.open.take() {
                    actions.push(Action::Record(open.finish(since.at)));
                }
                self.gateway.open = Some(self.open(Kind::GatewaySilent, since));
            }
        }
    }

    fn probe_internet(&mut self, probe: Probe, now: Mark, actions: &mut Vec<Action>) {
        match probe {
            Probe::Skipped => {}
            Probe::Reply(_) => {
                if let Some(open) = self.internet.reply() {
                    actions.push(Action::Record(open.finish(now.at)));
                }
            }
            Probe::Lost => {
                self.internet.miss(now);
                if !self.internet.replied && !self.internet_via_tcp {
                    // ICMP до 1.1.1.1 і 8.8.8.8 у цьому підключенні ще не відповідав: обриву не пишемо.
                    // Після NEVER_ANSWERED пропусків при живому шлюзі ICMP блокують — далі TCP.
                    if self.internet.misses >= NEVER_ANSWERED && self.gateway.misses == 0 {
                        self.internet_via_tcp = true;
                        self.internet.restart();
                    }
                    return;
                }
                // «Немає інтернету» — лише коли шлюз відповідає (чи пропущений).
                if self.internet.misses < MISSES || self.internet.open.is_some() || self.gateway.misses > 0 {
                    return;
                }
                let since = self.internet.first.unwrap_or(now);
                self.internet.open = Some(self.open(Kind::NoInternet, since));
            }
        }
    }

    fn open(&self, kind: Kind, since: Mark) -> Open {
        let own = self.restart_until.is_some_and(|until| since.at <= until);
        Open {
            kind: if own { Kind::OwnRestart } else { kind },
            since,
            network: self.connection.clone().unwrap_or_default(),
            wifi: self.via_wifi,
        }
    }

    /// Закриває обриви шлюзу й інтернету на момент `end` і починає рахувати наново.
    fn close(&mut self, end: u64, actions: &mut Vec<Action>) {
        for series in [&mut self.gateway, &mut self.internet] {
            if let Some(open) = series.open.take() {
                actions.push(Action::Record(open.finish(end)));
            }
            series.restart();
        }
    }

    /// Нове підключення: усе, що знали про старе, не діє.
    fn forget_connection(&mut self) {
        self.gateway = Series::default();
        self.internet = Series::default();
        self.gateway_skipped = false;
        self.internet_via_tcp = false;
    }

    /// Сон ПК: лічильники й незавершені обриви скидаються без запису. Обірваний до сну Wi-Fi
    /// лишається обірваним (поки не підключиться, шлюз та інтернет не рахуються), але вже не як
    /// обрив: не пишеться й не перепідключається.
    fn slept(&mut self) {
        for series in [&mut self.gateway, &mut self.internet] {
            series.open = None;
            series.restart();
        }
        if let Some(down) = &mut self.down {
            down.kind = None;
            down.reconnect = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn invisible_profile_skips_attempt() {
        assert_eq!(reconnect_delay(0, &names(&["Other"]), Some("Home")), None);
        assert!(reconnect_delay(0, &names(&["Other", "Home"]), Some("Home")).is_some());
    }

    #[test]
    fn renamed_profile_is_checked_by_its_real_ssid() {
        // Профіль «Home 2» веде до мережі «Home»: вона видна, спробу не пропускаємо.
        assert!(reconnect_delay(0, &names(&["Home", "Other"]), Some("Home")).is_some());
    }

    #[test]
    fn unresolved_or_hidden_ssid_always_tries() {
        // `None` — SSID невідомий чи мережа прихована (її в списку не буває).
        assert_eq!(reconnect_delay(0, &names(&["Other"]), None), Some(Duration::from_secs(2)));
        let mut retry = Retry::default();
        assert!(retry.allow(0, &names(&["Other"]), None));
    }

    #[test]
    fn empty_visible_list_does_not_block() {
        // Порожній список — «невідомо» (немає дозволу на розташування), а не «мережі не видно».
        assert_eq!(reconnect_delay(0, &[], Some("Home")), Some(Duration::from_secs(2)));
    }

    #[test]
    fn backoff_doubles_and_caps() {
        let secs: Vec<_> = (0..6).map(|a| reconnect_delay(a, &[], Some("Home")).map(|d| d.as_secs())).collect();
        assert_eq!(secs, [Some(2), Some(4), Some(8), Some(16), Some(32), Some(60)]);
        assert_eq!(reconnect_delay(6, &[], Some("Home")), None);
        assert_eq!(reconnect_delay(u32::MAX, &[], Some("Home")), None);
    }

    #[test]
    fn retry_counts_only_real_attempts_and_resets() {
        let mut retry = Retry::default();
        let seen = names(&["Home"]);
        // Мережі не видно: спроба пропущена й не рахується.
        assert!(!retry.allow(0, &names(&["Other"]), Some("Home")));
        assert!(retry.allow(0, &seen, Some("Home")));
        // Друга спроба — не раніше за 4 с після першої.
        assert!(!retry.allow(3_999, &seen, Some("Home")));
        assert!(retry.allow(4_000, &seen, Some("Home")));
        // Шість спроб — і досить, поки з'єднання не повернулося.
        let mut at = 4_000;
        for _ in 0..4 {
            at += 60_000;
            assert!(retry.allow(at, &seen, Some("Home")));
        }
        assert!(!retry.allow(at + 600_000, &seen, Some("Home")));
        retry.reset();
        assert!(retry.allow(at + 600_001, &seen, Some("Home")));
    }


    const WALL0: i64 = 1_700_000_000;
    const OK: Probe = Probe::Reply(20);
    const LOST: Probe = Probe::Lost;

    fn tick(at: u64, wifi: Option<bool>, gw: Probe, inet: Probe) -> Tick {
        Tick {
            at,
            wall: WALL0 + (at / 1000) as i64,
            wifi_connected: wifi,
            gateway: gw,
            internet: inet,
            connection: "Home".into(),
            via_wifi: true,
            provisional: false,
        }
    }

    /// Крок на кабелі: Wi-Fi не є поточним підключенням.
    fn cable(at: u64, wifi: Option<bool>, gw: Probe, inet: Probe) -> Tick {
        Tick { connection: "Ethernet".into(), via_wifi: false, ..tick(at, wifi, gw, inet) }
    }

    fn up(at: u64) -> Tick {
        tick(at, Some(true), OK, OK)
    }

    fn down(at: u64) -> Tick {
        tick(at, Some(false), LOST, LOST)
    }

    fn dropped(profile: &str, code: u32) -> WifiEvent {
        WifiEvent::Disconnected { profile: profile.into(), code, reason: format!("причина {code}") }
    }

    fn connected(profile: &str) -> WifiEvent {
        WifiEvent::Connected { profile: profile.into() }
    }

    fn records(actions: &[Action]) -> Vec<Outage> {
        actions
            .iter()
            .filter_map(|a| match a {
                Action::Record(o) => Some(o.clone()),
                Action::Reconnect { .. } => None,
            })
            .collect()
    }

    /// Кроки сторожа від `from` до `to` включно з кроком `every`; повертає (момент, дія).
    fn run(w: &mut Watch, from: u64, to: u64, every: u64, make: fn(u64) -> Tick) -> Vec<(u64, Action)> {
        let mut out = Vec::new();
        let mut at = from;
        while at <= to {
            out.extend(w.step(make(at)).into_iter().map(|a| (at, a)));
            at += every;
        }
        out
    }

    fn reconnect_times(actions: &[(u64, Action)]) -> Vec<u64> {
        actions.iter().filter(|(_, a)| matches!(a, Action::Reconnect { .. })).map(|(at, _)| *at).collect()
    }

    fn only(actions: &[(u64, Action)]) -> Vec<Action> {
        actions.iter().map(|(_, a)| a.clone()).collect()
    }

    #[test]
    fn three_lost_gateway_probes_start_gateway_outage() {
        let mut w = Watch::new();
        w.step(up(0));
        w.step(down(2000));
        w.step(down(4000));
        assert_eq!(w.current(), None);
        w.step(down(6000));
        assert_eq!(w.current(), Some((Kind::GatewaySilent, WALL0 + 2)));
    }

    #[test]
    fn recovery_records_outage_with_duration() {
        let mut w = Watch::new();
        let mut actions = Vec::new();
        for t in [up(0), down(2000), down(4000), down(6000), up(8000)] {
            actions.extend(w.step(t));
        }
        assert_eq!(
            records(&actions),
            vec![Outage {
                start: WALL0 + 2,
                secs: 6,
                kind: Kind::GatewaySilent,
                network: "Home".into(),
                next: None,
                reason: None,
                code: None,
                reconnected: None,
                wifi: Some(true),
            }]
        );
        assert_eq!(w.current(), None);
    }

    #[test]
    fn gateway_ok_internet_lost_is_no_internet() {
        let mut w = Watch::new();
        w.step(up(0));
        for at in [2000, 4000, 6000] {
            w.step(tick(at, Some(true), OK, LOST));
        }
        assert_eq!(w.current(), Some((Kind::NoInternet, WALL0 + 2)));
        let recorded = records(&w.step(up(8000)));
        assert_eq!(recorded.len(), 1);
        assert_eq!((recorded[0].kind, recorded[0].secs), (Kind::NoInternet, 6));
    }

    #[test]
    fn wifi_drop_suppresses_gateway_and_internet() {
        let mut w = Watch::new();
        let mut actions = only(&run(&mut w, 0, 0, 2000, up));
        actions.extend(w.wifi(1000, dropped("Home", 4)));
        actions.extend(only(&run(&mut w, 2000, 20_000, 2000, down)));
        assert_eq!(w.current(), Some((Kind::WifiDropped, WALL0 + 1)));
        actions.extend(w.wifi(21_000, connected("Home")));
        actions.extend(only(&run(&mut w, 22_000, 30_000, 2000, up)));
        let recorded = records(&actions);
        assert_eq!(recorded.len(), 1, "{recorded:?}");
        let o = &recorded[0];
        assert_eq!((o.kind, o.secs, o.start), (Kind::WifiDropped, 20, WALL0 + 1));
        assert_eq!((o.reason.as_deref(), o.code), (Some("причина 4"), Some(4)));
        assert_eq!((o.network.as_str(), o.next.as_deref()), ("Home", None));
    }

    #[test]
    fn user_disconnect_is_not_reconnected() {
        for code in NO_RECONNECT {
            let mut w = Watch::new();
            w.step(up(0));
            w.wifi(1000, dropped("Home", code));
            let actions = run(&mut w, 2000, 700_000, 1000, down);
            assert_eq!(reconnect_times(&actions), Vec::<u64>::new(), "код {code}");
        }
    }

    #[test]
    fn user_off_codes_are_not_recorded() {
        for code in [5, 11, 13] {
            let mut w = Watch::new();
            let mut actions = only(&run(&mut w, 0, 0, 2000, up));
            actions.extend(w.wifi(1000, dropped("Home", code)));
            actions.extend(only(&run(&mut w, 2000, 60_000, 2000, down)));
            assert_eq!(w.current(), None, "код {code}");
            actions.extend(w.wifi(61_000, connected("Home")));
            actions.extend(only(&run(&mut w, 62_000, 80_000, 2000, up)));
            assert_eq!(records(&actions), Vec::new(), "код {code}");
        }
    }

    #[test]
    fn switch_records_next_network() {
        let mut w = Watch::new();
        w.step(Tick { connection: "iPhone".into(), ..up(0) });
        assert!(w.wifi(1000, dropped("iPhone", 3)).is_empty());
        let recorded = records(&w.wifi(3000, connected("Home")));
        assert_eq!(recorded.len(), 1);
        let o = &recorded[0];
        assert_eq!((o.kind, o.network.as_str(), o.next.as_deref()), (Kind::WifiDropped, "iPhone", Some("Home")));
        assert_eq!((o.code, o.secs, o.reconnected), (Some(3), 2, Some(By::Windows)));
    }

    #[test]
    fn driver_drop_reconnects_after_grace_with_backoff() {
        let mut w = Watch::new();
        w.step(up(0));
        let at = 1000;
        assert!(w.wifi(at, dropped("Home", 0)).is_empty());
        let actions = run(&mut w, 2000, 700_000, 1000, down);
        let mut expected = vec![5000, 10_000, 20_000, 40_000, 80_000];
        while let Some(&last) = expected.last() {
            if last + 60_000 > 600_000 {
                break;
            }
            expected.push(last + 60_000);
        }
        let expected: Vec<u64> = expected.into_iter().map(|offset| at + offset).collect();
        assert_eq!(reconnect_times(&actions), expected);
        for (_, action) in &actions {
            if let Action::Reconnect { profile } = action {
                assert_eq!(profile, "Home");
            }
        }
    }

    #[test]
    fn windows_reconnect_within_grace_needs_no_opti() {
        let mut w = Watch::new();
        w.step(up(0));
        w.wifi(1000, dropped("Home", 0));
        let mut actions = run(&mut w, 2000, 5000, 1000, down);
        let recorded = records(&w.wifi(5500, connected("Home")));
        actions.extend(run(&mut w, 6000, 30_000, 1000, up));
        assert_eq!(reconnect_times(&actions), Vec::<u64>::new());
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].reconnected, Some(By::Windows));
    }

    #[test]
    fn opti_reconnect_is_credited() {
        let mut w = Watch::new();
        w.step(up(0));
        w.wifi(1000, dropped("Home", 0));
        let actions = run(&mut w, 2000, 6000, 1000, down);
        assert_eq!(reconnect_times(&actions), vec![6000]);
        let recorded = records(&w.wifi(7000, connected("Home")));
        assert_eq!(recorded.len(), 1);
        assert_eq!((recorded[0].reconnected, recorded[0].secs), (Some(By::Opti), 6));
    }

    #[test]
    fn reconnect_off_sends_nothing_and_credits_windows() {
        let mut w = Watch::new();
        w.set_reconnect(false);
        w.step(up(0));
        w.wifi(1000, dropped("Home", 0));
        let actions = run(&mut w, 2000, 60_000, 1000, down);
        assert_eq!(reconnect_times(&actions), Vec::<u64>::new());
        let recorded = records(&w.wifi(61_000, connected("Home")));
        assert_eq!(recorded[0].reconnected, Some(By::Windows));
    }

    #[test]
    fn sleep_gap_resets_without_outage() {
        let mut w = Watch::new();
        let mut actions = only(&run(&mut w, 0, 0, 2000, up));
        actions.extend(only(&run(&mut w, 2000, 4000, 2000, down)));
        actions.extend(w.step(down(3_604_000)));
        assert_eq!(w.current(), None);
        actions.extend(w.step(down(3_606_000)));
        assert_eq!(w.current(), None);
        actions.extend(w.step(down(3_608_000)));
        assert_eq!(records(&actions), Vec::new());
        assert_eq!(w.current(), Some((Kind::GatewaySilent, WALL0 + 3604)));
    }

    #[test]
    fn sleep_during_wifi_drop_is_not_recorded() {
        let mut w = Watch::new();
        let mut actions = only(&run(&mut w, 0, 0, 2000, up));
        actions.extend(w.wifi(1000, dropped("Home", 0)));
        actions.extend(only(&run(&mut w, 2000, 4000, 2000, down)));
        // Після сну Wi-Fi ще не підключився: пропуски шлюзу — не «роутер мовчить».
        let woke = run(&mut w, 3_600_000, 3_700_000, 2000, down);
        assert_eq!(reconnect_times(&woke), Vec::<u64>::new());
        actions.extend(only(&woke));
        assert_eq!(w.current(), None);
        actions.extend(w.wifi(3_701_000, connected("Home")));
        assert_eq!(records(&actions), Vec::new());
    }

    #[test]
    fn silent_gateway_is_skipped() {
        let mut w = Watch::new();
        let silent = |at| tick(at, Some(true), LOST, OK);
        let last = (u64::from(NEVER_ANSWERED) - 1) * 2000;
        let mut actions = only(&run(&mut w, 0, last - 2000, 2000, silent));
        assert!(!w.gateway_skipped());
        assert_eq!(w.current(), None);
        actions.extend(w.step(silent(last)));
        assert!(w.gateway_skipped());
        actions.extend(only(&run(&mut w, last + 2000, 40_000, 2000, silent)));
        actions.extend(only(&run(&mut w, 42_000, 60_000, 2000, |at| tick(at, Some(true), Probe::Skipped, OK))));
        assert_eq!(w.current(), None);
        assert_eq!(records(&actions), Vec::new());
    }

    #[test]
    fn gateway_that_answered_once_is_watched() {
        let mut w = Watch::new();
        w.step(tick(0, Some(true), OK, OK));
        for at in [2000, 4000, 6000] {
            w.step(tick(at, Some(true), LOST, OK));
        }
        assert!(!w.gateway_skipped());
        assert_eq!(w.current(), Some((Kind::GatewaySilent, WALL0 + 2)));
    }

    #[test]
    fn icmp_blocked_internet_switches_to_tcp() {
        let mut w = Watch::new();
        let blocked = |at| tick(at, Some(true), OK, LOST);
        let last = (u64::from(NEVER_ANSWERED) - 1) * 2000;
        let mut actions = only(&run(&mut w, 0, last - 2000, 2000, blocked));
        assert!(!w.internet_via_tcp());
        assert_eq!(w.current(), None);
        actions.extend(w.step(blocked(last)));
        assert!(w.internet_via_tcp());
        assert_eq!(w.current(), None);
        assert_eq!(records(&actions), Vec::new());
        // Далі перевіряє TCP: його пропуски — це вже справжній обрив.
        w.step(up(20_000));
        for at in [22_000, 24_000, 26_000] {
            w.step(blocked(at));
        }
        assert_eq!(w.current(), Some((Kind::NoInternet, WALL0 + 22)));
    }

    #[test]
    fn own_restart_is_recorded_as_own() {
        for code in [0, 11] {
            let mut w = Watch::new();
            w.step(up(0));
            w.expect_restart(1000 + 30_000);
            assert!(w.wifi(2000, dropped("Home", code)).is_empty());
            assert_eq!(w.current(), Some((Kind::OwnRestart, WALL0 + 2)), "код {code}");
            let actions = run(&mut w, 3000, 60_000, 1000, down);
            assert_eq!(reconnect_times(&actions), Vec::<u64>::new(), "код {code}");
            let recorded = records(&w.wifi(60_500, connected("Home")));
            assert_eq!(recorded.len(), 1, "код {code}");
            assert_eq!(recorded[0].kind, Kind::OwnRestart, "код {code}");
        }
    }

    #[test]
    fn restart_window_expires() {
        let mut w = Watch::new();
        w.step(up(0));
        w.expect_restart(5000);
        w.step(up(2000));
        w.step(up(4000));
        w.step(up(6000));
        w.wifi(7000, dropped("Home", 0));
        assert_eq!(w.current(), Some((Kind::WifiDropped, WALL0 + 7)));
    }

    /// Обидві перевірки «здалися»: шлюз і ICMP до інтернету жодного разу не відповіли.
    fn gave_up(w: &mut Watch) {
        for i in 0..u64::from(NEVER_ANSWERED) {
            w.step(tick(i * 1000, Some(true), LOST, LOST));
        }
        assert!(w.gateway_skipped() && w.internet_via_tcp());
    }

    #[test]
    fn new_connection_resets_skips() {
        let mut w = Watch::new();
        gave_up(&mut w);
        w.wifi(11_000, dropped("Home", 3));
        w.wifi(12_000, connected("Office"));
        assert!(!w.gateway_skipped());
        assert!(!w.internet_via_tcp());
    }

    #[test]
    fn same_network_after_drop_keeps_skips() {
        let mut w = Watch::new();
        gave_up(&mut w);
        w.wifi(11_000, dropped("Home", 0));
        w.wifi(12_000, connected("Home"));
        assert!(w.gateway_skipped() && w.internet_via_tcp());
    }

    #[test]
    fn wifi_off_on_cable_watches_the_cable() {
        let mut w = Watch::new();
        w.step(up(0));
        w.wifi(1000, dropped("Home", 11));
        w.step(cable(2000, Some(false), OK, OK));
        for at in [4000, 6000, 8000] {
            w.step(cable(at, Some(false), LOST, LOST));
        }
        assert_eq!(w.current(), Some((Kind::GatewaySilent, WALL0 + 4)));
    }

    #[test]
    fn open_outage_ends_when_wifi_drops() {
        let mut w = Watch::new();
        for t in [up(0), down(2000), down(4000), down(6000)] {
            w.step(t);
        }
        let recorded = records(&w.wifi(9000, dropped("Home", 0)));
        assert_eq!(recorded.len(), 1);
        assert_eq!((recorded[0].kind, recorded[0].secs), (Kind::GatewaySilent, 7));
        assert_eq!(w.current(), Some((Kind::WifiDropped, WALL0 + 9)));
    }

    #[test]
    fn slow_link_up_does_not_skip_gateway() {
        let mut w = Watch::new();
        for at in [0, 2000, 4000, 6000, 8000] {
            w.step(tick(at, Some(true), LOST, OK));
        }
        assert_eq!(w.current(), None);
        assert!(!w.gateway_skipped(), "5 пропусків на старті — ще не «шлюз не відповідає на пінг»");
        w.step(up(10_000));
        assert!(!w.gateway_skipped());
        for at in [12_000, 14_000, 16_000] {
            w.step(tick(at, Some(true), LOST, OK));
        }
        assert!(!w.gateway_skipped());
        assert_eq!(w.current(), Some((Kind::GatewaySilent, WALL0 + 12)));
    }

    #[test]
    fn tick_with_wifi_connected_ends_wifi_drop() {
        // Подію Connected пропущено: Windows підключилась сама.
        let mut w = Watch::new();
        w.step(up(0));
        w.wifi(1000, dropped("Home", 0));
        let mut actions = run(&mut w, 2000, 4000, 1000, down);
        actions.extend(run(&mut w, 5000, 5000, 1000, up));
        let recorded = records(&only(&actions));
        assert_eq!(recorded.len(), 1);
        assert_eq!(
            (recorded[0].kind, recorded[0].secs, recorded[0].reconnected),
            (Kind::WifiDropped, 4, Some(By::Windows))
        );
        assert_eq!(w.current(), None);
        // Подію пропущено після спроби Opti.
        let mut w = Watch::new();
        w.step(up(0));
        w.wifi(1000, dropped("Home", 0));
        let mut actions = run(&mut w, 2000, 6000, 1000, down);
        assert_eq!(reconnect_times(&actions), vec![6000]);
        actions.extend(run(&mut w, 7000, 7000, 1000, up));
        let recorded = records(&only(&actions));
        assert_eq!((recorded.len(), recorded[0].reconnected), (1, Some(By::Opti)));
        // Пізня подія Connected уже нічого не пише.
        assert!(records(&w.wifi(7500, connected("Home"))).is_empty());
    }

    #[test]
    fn wifi_drop_without_other_route_records_once() {
        // Лише Wi-Fi: після обриву маршруту за замовчуванням немає взагалі.
        let mut w = Watch::new();
        let mut actions = only(&run(&mut w, 0, 0, 2000, up));
        actions.extend(w.wifi(1000, dropped("Home", 0)));
        assert_eq!(w.current(), Some((Kind::WifiDropped, WALL0 + 1)));
        let mut at = 2000;
        while at <= 30_000 {
            let no_route = Tick { connection: String::new(), via_wifi: false, ..tick(at, Some(false), LOST, LOST) };
            actions.extend(w.step(no_route));
            assert_eq!(w.current(), Some((Kind::WifiDropped, WALL0 + 1)), "крок {at}");
            at += 2000;
        }
        actions.extend(w.wifi(31_000, connected("Home")));
        actions.extend(only(&run(&mut w, 32_000, 40_000, 2000, up)));
        let recorded = records(&actions);
        assert_eq!(recorded.len(), 1, "{recorded:?}");
        assert_eq!((recorded[0].kind, recorded[0].secs), (Kind::WifiDropped, 30));
    }

    #[test]
    fn wifi_drop_on_ethernet_keeps_internet_checks() {
        let mut w = Watch::new();
        let mut actions = only(&run(&mut w, 0, 0, 2000, |at| cable(at, Some(true), OK, OK)));
        actions.extend(w.wifi(1000, dropped("Home", 0)));
        // Wi-Fi обірвався, а кабель працює далі: його обрив ловиться окремо.
        for at in [2000, 4000, 6000] {
            actions.extend(w.step(cable(at, Some(false), OK, LOST)));
        }
        assert_eq!(w.current(), Some((Kind::NoInternet, WALL0 + 2)));
        actions.extend(w.step(cable(8000, Some(false), OK, OK)));
        assert_eq!(w.current(), Some((Kind::WifiDropped, WALL0 + 1)));
        actions.extend(w.wifi(9000, connected("Home")));
        let kinds: Vec<Kind> = records(&actions).iter().map(|o| o.kind).collect();
        assert_eq!(kinds, vec![Kind::NoInternet, Kind::WifiDropped]);
    }

    /// Крок без маршруту за замовчуванням — як його шле оболонка: шлюзу немає, тож він `Skipped`.
    fn no_route(at: u64) -> Tick {
        Tick { connection: String::new(), via_wifi: false, ..tick(at, None, Probe::Skipped, LOST) }
    }

    #[test]
    fn lost_route_is_not_no_internet() {
        // Висмикнули кабель: Windows прибрала маршрут, обриву Wi-Fi немає.
        let mut w = Watch::new();
        let mut actions = only(&run(&mut w, 0, 2000, 2000, |at| cable(at, None, OK, OK)));
        actions.extend(only(&run(&mut w, 4000, 8000, 2000, no_route)));
        assert_ne!(w.current().map(|c| c.0), Some(Kind::NoInternet));
        assert_eq!(w.current(), Some((Kind::GatewaySilent, WALL0 + 4)));
        actions.extend(w.step(cable(10_000, None, OK, OK)));
        let recorded = records(&actions);
        assert_eq!(recorded.len(), 1, "{recorded:?}");
        assert_eq!((recorded[0].kind, recorded[0].secs), (Kind::GatewaySilent, 6));
        assert_eq!(recorded[0].network, "Ethernet");
    }

    #[test]
    fn lost_route_without_answered_gateway_is_not_no_internet() {
        // Роутер ніколи не відповідав на пінг (пропущений): без маршруту «немає інтернету» не буває.
        let mut w = Watch::new();
        let silent = |at| cable(at, None, LOST, OK);
        run(&mut w, 0, u64::from(NEVER_ANSWERED) * 2000, 2000, silent);
        assert!(w.gateway_skipped());
        let actions = run(&mut w, 30_000, 60_000, 2000, no_route);
        assert_eq!(w.current(), None);
        assert_eq!(records(&only(&actions)), Vec::new());
    }

    #[test]
    fn outage_knows_wifi_or_cable() {
        // Wi-Fi: обрив Wi-Fi і мовчання шлюзу — на Wi-Fi.
        let mut w = Watch::new();
        let mut actions = only(&run(&mut w, 0, 0, 2000, up));
        actions.extend(w.wifi(1000, dropped("Home", 0)));
        actions.extend(w.wifi(3000, connected("Home")));
        actions.extend(only(&run(&mut w, 4000, 4000, 2000, up)));
        actions.extend(only(&run(&mut w, 6000, 10_000, 2000, down)));
        actions.extend(w.step(up(12_000)));
        let kinds: Vec<(Kind, Option<bool>)> = records(&actions).iter().map(|o| (o.kind, o.wifi)).collect();
        assert_eq!(kinds, vec![(Kind::WifiDropped, Some(true)), (Kind::GatewaySilent, Some(true))]);
        // Кабель: роутер мовчить і немає інтернету — на кабелі.
        let mut w = Watch::new();
        let mut actions = only(&run(&mut w, 0, 0, 2000, |at| cable(at, None, OK, OK)));
        actions.extend(only(&run(&mut w, 2000, 6000, 2000, |at| cable(at, None, LOST, LOST))));
        actions.extend(only(&run(&mut w, 8000, 12_000, 2000, |at| cable(at, None, OK, LOST))));
        actions.extend(w.step(cable(14_000, None, OK, OK)));
        let kinds: Vec<(Kind, Option<bool>)> = records(&actions).iter().map(|o| (o.kind, o.wifi)).collect();
        assert_eq!(kinds, vec![(Kind::GatewaySilent, Some(false)), (Kind::NoInternet, Some(false))]);
    }

    #[test]
    fn lost_route_on_wifi_stays_wifi() {
        // Маршрут Wi-Fi зник без події WLAN: обрив — на Wi-Fi, а не «на кабелі».
        let mut w = Watch::new();
        let mut actions = only(&run(&mut w, 0, 2000, 2000, up));
        actions.extend(only(&run(&mut w, 4000, 8000, 2000, no_route)));
        actions.extend(w.step(up(10_000)));
        let recorded = records(&actions);
        assert_eq!(recorded.len(), 1, "{recorded:?}");
        assert_eq!((recorded[0].kind, recorded[0].wifi), (Kind::GatewaySilent, Some(true)));
    }

    #[test]
    fn old_outage_without_wifi_loads() {
        let text = r#"{"start":1700000000,"secs":5,"kind":"gateway_silent","network":"Home"}"#;
        let o: Outage = serde_json::from_str(text).expect("старий запис читається");
        assert_eq!((o.kind, o.wifi), (Kind::GatewaySilent, None));
        // `None` не пишеться — файл лишається таким, як був.
        assert!(!serde_json::to_string(&o).expect("json").contains("wifi"));
    }

    /// Крок Wi-Fi, поки мережа невідома: підключення названо адаптером.
    fn unnamed(t: Tick) -> Tick {
        Tick { connection: "Wi-Fi".into(), provisional: true, ..t }
    }

    #[test]
    fn first_network_name_is_not_a_connection_change() {
        // Opti запустилась уже підключеною: мережу названо адаптером. Шлюз не відповідає на пінг.
        let mut w = Watch::new();
        let silent = |at| unnamed(tick(at, Some(true), LOST, OK));
        let last = u64::from(NEVER_ANSWERED) * 2000;
        let mut actions = only(&run(&mut w, 0, last, 2000, silent));
        assert!(w.gateway_skipped());
        // Перша подія WLAN — сам обрив; маршрут ще тримається, а назва вже справжня.
        actions.extend(w.wifi(last + 1000, dropped("Home", 0)));
        actions.extend(only(&run(&mut w, last + 2000, last + 6000, 2000, down)));
        assert_eq!(w.current(), Some((Kind::WifiDropped, WALL0 + (last as i64 + 1000) / 1000)));
        actions.extend(w.wifi(last + 15_000, connected("Home")));
        actions.extend(only(&run(&mut w, last + 16_000, last + 20_000, 2000, |at| tick(at, Some(true), LOST, OK))));
        let recorded = records(&actions);
        assert_eq!(recorded.len(), 1, "{recorded:?}");
        assert_eq!((recorded[0].kind, recorded[0].secs), (Kind::WifiDropped, 14));
        // Та сама мережа: що шлюз не відповідає на пінг, сторож пам'ятає.
        assert!(w.gateway_skipped());

        // «Немає інтернету», що почалося під тимчасовою назвою, — один обрив, уже зі справжньою.
        let mut w = Watch::new();
        let mut actions = only(&run(&mut w, 0, 2000, 2000, |at| unnamed(up(at))));
        actions.extend(only(&run(&mut w, 4000, 8000, 2000, |at| unnamed(tick(at, Some(true), OK, LOST)))));
        assert_eq!(w.current(), Some((Kind::NoInternet, WALL0 + 4)));
        actions.extend(w.step(tick(10_000, Some(true), OK, LOST)));
        actions.extend(w.step(up(12_000)));
        let recorded = records(&actions);
        assert_eq!(recorded.len(), 1, "{recorded:?}");
        assert_eq!((recorded[0].kind, recorded[0].secs, recorded[0].network.as_str()), (Kind::NoInternet, 8, "Home"));

        // А кабель після тимчасової назви Wi-Fi — справді інше підключення.
        let mut w = Watch::new();
        run(&mut w, 0, u64::from(NEVER_ANSWERED) * 2000, 2000, silent);
        assert!(w.gateway_skipped());
        w.step(cable(30_000, Some(true), OK, OK));
        assert!(!w.gateway_skipped());
    }

    #[test]
    fn connection_change_resets_skips() {
        let mut w = Watch::new();
        gave_up(&mut w);
        w.step(cable(12_000, None, Probe::Skipped, OK));
        assert!(!w.gateway_skipped());
        assert!(!w.internet_via_tcp());
    }
}
