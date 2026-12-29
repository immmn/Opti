//! «Стан ПК»: типи знімка й рішення над ними — що червоне, що жовте, що сіре.
//!
//! Збирають дані `opti-win` та сторінка; тут лише чисті правила, тому все перевіряється на вигаданих даних.
//! Тексти знахідок — ключі перекладу (`health.*`); їхні змінні лежать у `Finding::vars`.

use serde::{Deserialize, Serialize};

/// Один продукт Центру безпеки (`productState`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Product {
    pub name: String,
    pub state: u32,
}

/// Профіль брандмауера (ключі реєстру Domain / Standard / Public).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Profile {
    Domain,
    Private,
    Public,
}

/// Стан TPM; `Found` тримає покоління: 1 (1.2) або 2 (2.0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Tpm {
    Found(u8),
    Missing,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Security {
    /// `None` — запит не вдався.
    pub antivirus: Option<Vec<Product>>,
    /// Збій — порожньо, як у старій версії.
    pub firewall_products: Vec<Product>,
    /// Порожньо — не прочиталось.
    pub firewall_profiles: Vec<(Profile, bool)>,
    pub lua: Option<u32>,
    pub consent: Option<u32>,
    pub secure_boot: Option<bool>,
    pub tpm: Tpm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Media {
    Ssd,
    Hdd,
    Unknown,
}

/// `MediaType` фізичного диска: 4 — SSD, 3 — HDD.
pub fn media_of(code: i64) -> Media {
    match code {
        4 => Media::Ssd,
        3 => Media::Hdd,
        _ => Media::Unknown,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Bus {
    Nvme,
    Sata,
    Usb,
    Other,
}

/// `BusType` фізичного диска: 17 — NVMe, 11 — SATA, 7 — USB.
pub fn bus_of(code: i64) -> Bus {
    match code {
        17 => Bus::Nvme,
        11 => Bus::Sata,
        7 => Bus::Usb,
        _ => Bus::Other,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiskHealth {
    Healthy,
    Warning,
    Unhealthy,
    Unknown,
}

/// `HealthStatus` фізичного диска: 0 — справний, 1 — попередження, 2 — несправний.
pub fn health_of(code: i64) -> DiskHealth {
    match code {
        0 => DiskHealth::Healthy,
        1 => DiskHealth::Warning,
        2 => DiskHealth::Unhealthy,
        _ => DiskHealth::Unknown,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Disk {
    /// Номер диска: після заміни диска Windows дає його новому.
    pub device_id: String,
    /// Незмінний ідентифікатор самого диска; порожній — Windows його не назвала.
    #[serde(default)]
    pub unique_id: String,
    pub name: String,
    pub media: Media,
    pub bus: Bus,
    pub size: u64,
    pub health: DiskHealth,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    pub name: String,
    pub code: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gpu {
    pub name: String,
    pub version: String,
    /// Рік, місяць, день.
    pub date: Option<(u16, u8, u8)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Battery {
    pub designed: u32,
    pub full: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Snapshot {
    pub security: Security,
    /// `None` — запит не вдався.
    pub disks: Option<Vec<Disk>>,
    /// `None` — SetupAPI не відповів.
    pub problems: Option<Vec<Problem>>,
    pub gpus: Vec<Gpu>,
    pub activated: Option<bool>,
    pub reboot: bool,
    pub battery: Option<Battery>,
    /// `None` — збірка чи редакція невідома.
    #[serde(default)]
    pub support: Option<Support>,
}

/// Коли закінчується (чи закінчилася) підтримка цієї версії Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Support {
    /// Рік, місяць, день.
    pub end: (u16, u8, u8),
    /// Скільки днів лишилося; від'ємне — вже минуло.
    pub days_left: i64,
}

/// Підтримка збірки `build` редакції `edition` (`EditionID` з реєстру) на день `today`.
/// `None` — невідома збірка, LTSC, сервер тощо: здогадів не показуємо.
pub fn support(build: u32, edition: &str, today: (u16, u8, u8)) -> Option<Support> {
    let home = edition.starts_with("Core") || edition.starts_with("Professional");
    let work = matches!(edition, "Enterprise" | "EnterpriseN" | "Education" | "EducationN");
    if !home && !work {
        return None;
    }
    // Останній день за learn.microsoft.com/lifecycle (Home і Pro; Enterprise і Education).
    let (for_home, for_work) = match build {
        17763 => ((2020, 11, 10), None),
        18362 => ((2020, 12, 8), None),
        18363 => ((2021, 5, 11), None),
        19041 => ((2021, 12, 14), None),
        19042 => ((2022, 5, 10), None),
        19043 => ((2022, 12, 13), None),
        19044 => ((2023, 6, 13), None),
        19045 => ((2025, 10, 14), Some((2025, 10, 14))),
        22000 => ((2023, 10, 10), Some((2024, 10, 8))),
        22621 => ((2024, 10, 8), Some((2025, 10, 14))),
        22631 => ((2025, 11, 11), Some((2026, 11, 10))),
        26100 => ((2026, 10, 13), Some((2027, 10, 12))),
        26200 => ((2027, 10, 12), Some((2028, 10, 10))),
        28000 => ((2028, 3, 14), Some((2029, 3, 13))),
        26300 => ((2028, 10, 10), Some((2029, 10, 9))),
        _ => return None,
    };
    let end = if home { for_home } else { for_work? };
    Some(Support { end, days_left: day_number(end) - day_number(today) })
}

/// Порядковий номер дня: різниця двох таких чисел — дні між датами.
fn day_number((year, month, day): (u16, u8, u8)) -> i64 {
    // Рік рахуємо від березня: високосний день тоді останній.
    let month = i64::from(month);
    let (y, m) = if month > 2 { (i64::from(year), month - 3) } else { (i64::from(year) - 1, month + 9) };
    y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + i64::from(day)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reliability {
    pub device_id: String,
    /// Див. `Disk::unique_id`.
    #[serde(default)]
    pub unique_id: String,
    pub wear: Option<u8>,
    pub temperature: Option<u16>,
    pub hours: Option<u32>,
    pub read_errors: Option<u64>,
    pub write_errors: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
    pub sequence: u32,
    pub description: String,
    /// «дд.мм.рррр гг:хх».
    pub created: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Boot {
    pub when: String,
    pub ms: u32,
}

/// Підсумок спроби створити точку відновлення.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Created {
    Done,
    Skipped,
    Failed(u32),
    /// Windows прийняла запит, але список точок до чи після не прочитався — підтвердити не можемо.
    Unconfirmed,
}

/// Повільні відомості, які збирає окремий процес.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Details {
    /// `DETAILS_VERSION`.
    pub version: u32,
    pub reliability: Vec<Reliability>,
    /// Новіші першими.
    pub points: Option<Vec<Point>>,
    /// До 5 останніх, новіші першими.
    pub boots: Option<Vec<Boot>>,
    /// Лише після `--restore-point`.
    pub created: Option<Created>,
}

pub const DETAILS_VERSION: u32 = 1;

impl Details {
    /// Лічильники саме цього диска, а не того, що мав його номер раніше.
    pub fn reliability_of(&self, disk: &Disk) -> Option<&Reliability> {
        let same = |a: &str, b: &str| a.is_empty() || b.is_empty() || a == b;
        self.reliability.iter().find(|r| r.device_id == disk.device_id && same(&r.unique_id, &disk.unique_id))
    }
}

/// `None` — текст зіпсовано або версія не збігається.
pub fn parse_details(text: &str) -> Option<Details> {
    let details: Details = serde_json::from_str(text).ok()?;
    (details.version == DETAILS_VERSION).then_some(details)
}

/// Список точок відновлення не прочитався (на відміну від порожнього списку).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unread;

/// Підсумок створення точки за найновішим `sequence` до й після.
pub fn created(
    before: Result<Option<u32>, Unread>,
    after: Result<Option<u32>, Unread>,
    ok: Result<(), u32>,
) -> Created {
    match (ok, before, after) {
        (Err(code), _, _) => Created::Failed(code),
        // Не прочиталось до чи після, або після створення точок немає зовсім — «створено» було б здогадом.
        (Ok(()), Err(Unread), _) | (Ok(()), _, Err(Unread) | Ok(None)) => Created::Unconfirmed,
        // Найновіша точка не змінилась — Windows пропустила створення (раз на добу).
        (Ok(()), Ok(before), Ok(after)) if after == before => Created::Skipped,
        (Ok(()), Ok(_), Ok(Some(_))) => Created::Done,
    }
}

/// «03.05.2025».
pub fn date_text(date: (u16, u8, u8)) -> String {
    let (year, month, day) = date;
    format!("{day:02}.{month:02}.{year}")
}

/// Ключ тексту для коду помилки пристрою; невідомі коди — `health.code_other`.
pub fn problem_key(code: u32) -> &'static str {
    match code {
        28 => "health.code.no_driver",
        1 => "health.code.bad_config",
        3 => "health.code.broken",
        10 => "health.code.not_started",
        14 => "health.code.needs_reboot",
        18 => "health.code.reinstall",
        31 => "health.code.not_working",
        37 => "health.code.no_start",
        39 => "health.code.no_load",
        43 => "health.code.reported_error",
        48 => "health.code.blocked",
        52 => "health.code.unsigned",
        _ => "health.code_other",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Ok,
    Warn,
    Bad,
    Unknown,
    Info,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Card {
    Security,
    Disks,
    Devices,
    Restore,
    Boot,
    System,
}

/// Що відкрити кнопкою: `windowsdefender:`, `firewall.cpl`, `UserAccountControlSettings.exe`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Open {
    Defender,
    Firewall,
    Uac,
}

/// `title` і `text` — ключі перекладу (`text` порожній, коли пояснення не потрібне).
/// У `vars` є ключ `profiles` — ключі профілів через «,» (сторінка перекладає кожен окремо).
#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    pub card: Card,
    pub level: Level,
    pub title: &'static str,
    pub text: &'static str,
    pub vars: Vec<(&'static str, String)>,
    pub open: Option<Open>,
    /// Ключ короткого заголовка для зведення, коли `title` не називає проблему; порожній — `title`.
    pub chip: &'static str,
}

pub fn evaluate(snapshot: &Snapshot, details: Option<&Details>) -> Vec<Finding> {
    let mut findings = Vec::new();
    security(&snapshot.security, &mut findings);
    disks(snapshot.disks.as_deref(), details, &mut findings);
    devices(snapshot.problems.as_deref(), &mut findings);
    system(snapshot, &mut findings);
    findings
}

/// Лише `Warn` і `Bad`, `Bad` першими; усередині рівня — початковий порядок.
pub fn to_fix(findings: &[Finding]) -> Vec<&Finding> {
    let of = |level| findings.iter().filter(move |f| f.level == level);
    of(Level::Bad).chain(of(Level::Warn)).collect()
}

/// Підсумок зведення вгорі сторінки.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Скільки варто виправити й найгірший рівень серед них (`Bad` або `Warn`).
    Fix(usize, Level),
    /// Виправляти нічого, але стільки перевірок не вдалося: сіре, а не «Усе гаразд».
    Unchecked(usize),
    /// Усе прочиталось і все гаразд.
    AllOk,
}

pub fn verdict(findings: &[Finding]) -> Verdict {
    let fix = to_fix(findings);
    if let Some(worst) = fix.first() {
        return Verdict::Fix(fix.len(), worst.level);
    }
    match findings.iter().filter(|f| f.level == Level::Unknown).count() {
        0 => Verdict::AllOk,
        n => Verdict::Unchecked(n),
    }
}

fn finding(card: Card, level: Level, title: &'static str, text: &'static str) -> Finding {
    Finding { card, level, title, text, vars: Vec::new(), open: None, chip: "" }
}

fn with(mut f: Finding, name: &'static str, value: String) -> Finding {
    f.vars.push((name, value));
    f
}

fn open(mut f: Finding, open: Open) -> Finding {
    f.open = Some(open);
    f
}

fn chip(mut f: Finding, chip: &'static str) -> Finding {
    f.chip = chip;
    f
}

/// `productState` Центру безпеки: стан — усе поле 0xF000. 0x1000 — увімкнено, 0x2000 — призупинено,
/// 0x3000 — прострочено (біт 0x1000 є й там).
fn product_on(state: u32) -> bool {
    state & 0xF000 == 0x1000
}

/// Біт 0x10 — бази застарілі.
fn product_current(state: u32) -> bool {
    state & 0x10 == 0
}

fn names(products: &[&Product]) -> String {
    products.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")
}

fn profile_key(profile: Profile) -> &'static str {
    match profile {
        Profile::Domain => "health.p_domain",
        Profile::Private => "health.p_private",
        Profile::Public => "health.p_public",
    }
}

fn security(s: &Security, out: &mut Vec<Finding>) {
    out.push(antivirus(s.antivirus.as_deref()));
    out.push(firewall(s));
    out.push(uac(s.lua, s.consent));
    out.push(secure_boot(s.secure_boot));
    out.push(tpm(s.tpm));
}

fn antivirus(products: Option<&[Product]>) -> Finding {
    let c = Card::Security;
    let Some(products) = products else {
        return finding(c, Level::Unknown, "health.av_unknown_t", "health.av_unknown_x");
    };
    let active: Vec<&Product> = products.iter().filter(|p| product_on(p.state)).collect();
    let f = if active.is_empty() {
        finding(c, Level::Bad, "health.av_off_t", "health.av_off_x")
    } else if active.iter().any(|p| !product_current(p.state)) {
        let f = with(finding(c, Level::Warn, "health.av_title", "health.av_stale_x"), "names", names(&active));
        chip(f, "health.av_stale_c")
    } else {
        with(finding(c, Level::Ok, "health.av_title", "health.av_ok_x"), "names", names(&active))
    };
    open(f, Open::Defender)
}

/// Сторонній брандмауер закриває вимкнений Windows-брандмауер.
fn firewall(s: &Security) -> Finding {
    let c = Card::Security;
    let third: Vec<&Product> = s.firewall_products.iter().filter(|p| product_on(p.state)).collect();
    if !third.is_empty() {
        return with(finding(c, Level::Ok, "health.fw_title", "health.fw_on_x"), "names", names(&third));
    }
    let off: Vec<&str> = s.firewall_profiles.iter().filter(|(_, on)| !on).map(|(p, _)| profile_key(*p)).collect();
    let f = if off.is_empty() {
        if ![Profile::Domain, Profile::Private, Profile::Public]
            .iter()
            .all(|p| s.firewall_profiles.contains(&(*p, true)))
        {
            return finding(c, Level::Unknown, "health.fw_unknown_t", "health.fw_unknown_x");
        }
        finding(c, Level::Ok, "health.fw_win_t", "health.fw_all_x")
    } else {
        let f = with(finding(c, Level::Bad, "health.fw_win_t", "health.fw_off_x"), "profiles", off.join(","));
        chip(f, "health.fw_off_c")
    };
    open(f, Open::Firewall)
}

fn uac(lua: Option<u32>, consent: Option<u32>) -> Finding {
    let c = Card::Security;
    if lua == Some(0) {
        open(finding(c, Level::Bad, "health.uac_off_t", "health.uac_off_x"), Open::Uac)
    } else if consent == Some(0) {
        open(finding(c, Level::Warn, "health.uac_silent_t", "health.uac_silent_x"), Open::Uac)
    } else if lua.is_none() || consent.is_none() {
        // Ключ не прочитався — «невідомо», а не «усе гаразд».
        finding(c, Level::Unknown, "health.uac_unknown_t", "health.uac_unknown_x")
    } else {
        finding(c, Level::Ok, "health.uac_title", "health.uac_ok_x")
    }
}

fn secure_boot(state: Option<bool>) -> Finding {
    let c = Card::Security;
    match state {
        Some(true) => finding(c, Level::Ok, "health.sb_title", "health.sb_on_x"),
        Some(false) => chip(finding(c, Level::Warn, "health.sb_title", "health.sb_off_x"), "health.sb_off_c"),
        // Ключа немає — ПК завантажується в старому режимі BIOS: це відомість, а не невдала перевірка.
        None => finding(c, Level::Info, "health.sb_title", "health.sb_legacy_x"),
    }
}

fn tpm(tpm: Tpm) -> Finding {
    let c = Card::Security;
    match tpm {
        Tpm::Found(version) => {
            let name = if version == 1 { "TPM 1.2" } else { "TPM 2.0" };
            with(finding(c, Level::Ok, "health.tpm_title", "health.tpm_ok_x"), "name", name.to_string())
        }
        Tpm::Missing => finding(c, Level::Warn, "health.tpm_missing_t", "health.tpm_missing_x"),
        Tpm::Unknown => finding(c, Level::Unknown, "health.tpm_unknown_t", "health.tpm_unknown_x"),
    }
}

/// Знос диска у відсотках, з якого вважаємо, що ресурс майже вичерпано.
const WORN_FROM: u8 = 90;

fn disks(disks: Option<&[Disk]>, details: Option<&Details>, out: &mut Vec<Finding>) {
    let c = Card::Disks;
    let disks = match disks {
        None => return out.push(finding(c, Level::Unknown, "health.disk_unknown_t", "health.disk_unknown_x")),
        // Жодного диска не буває: порожній список — не «усе гаразд».
        Some([]) => return out.push(finding(c, Level::Unknown, "health.disk_unknown_t", "health.disk_none_x")),
        Some(disks) => disks,
    };
    for disk in disks {
        let worn =
            details.and_then(|d| d.reliability_of(disk)).and_then(|r| r.wear).is_some_and(|wear| wear >= WORN_FROM);
        let (level, text, short) = match disk.health {
            DiskHealth::Unhealthy => (Level::Bad, "health.disk_bad_x", "health.disk_bad_c"),
            _ if worn => (Level::Warn, "health.disk_worn_x", "health.disk_worn_c"),
            DiskHealth::Warning => (Level::Warn, "health.disk_warn_x", "health.disk_warn_c"),
            DiskHealth::Unknown => (Level::Unknown, "health.disk_state_unknown_x", ""),
            DiskHealth::Healthy => (Level::Ok, "health.disk_ok_x", ""),
        };
        out.push(chip(with(finding(c, level, "health.disk_t", text), "name", disk.name.clone()), short));
    }
}

/// Усі пристрої з помилкою — одна знахідка з числом і переліком.
fn devices(problems: Option<&[Problem]>, out: &mut Vec<Finding>) {
    let c = Card::Devices;
    out.push(match problems {
        None => finding(c, Level::Unknown, "health.devices_unknown_t", "health.devices_unknown_x"),
        Some([]) => finding(c, Level::Ok, "health.devices_ok_t", ""),
        Some(list) => {
            let names = list.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ");
            let f = with(finding(c, Level::Bad, "health.devices_bad_t", ""), "n", list.len().to_string());
            with(f, "list", names)
        }
    });
}

/// За скільки днів до кінця підтримки Windows попереджати.
const SUPPORT_SOON: i64 = 60;

fn system(snapshot: &Snapshot, out: &mut Vec<Finding>) {
    let c = Card::System;
    out.push(match snapshot.activated {
        Some(true) => finding(c, Level::Ok, "health.activated_t", ""),
        Some(false) => finding(c, Level::Warn, "health.not_activated_t", ""),
        None => finding(c, Level::Unknown, "health.activation_unknown_t", ""),
    });
    if let Some(support) = snapshot.support {
        let f = match support.days_left {
            ..0 => chip(finding(c, Level::Warn, "health.support_over_t", "health.support_x"), "health.support_over_c"),
            0..=SUPPORT_SOON => {
                chip(finding(c, Level::Warn, "health.support_soon_t", "health.support_x"), "health.support_soon_c")
            }
            _ => finding(c, Level::Ok, "health.support_t", ""),
        };
        out.push(with(f, "date", date_text(support.end)));
    }
    if snapshot.reboot {
        out.push(finding(c, Level::Warn, "health.reboot_t", ""));
    }
    if let Some(battery) = &snapshot.battery {
        out.push(if battery.designed == 0 {
            finding(c, Level::Unknown, "health.battery_unknown_t", "")
        } else {
            let percent = u64::from(battery.full) * 100 / u64::from(battery.designed);
            let (level, text) = if percent < 60 { (Level::Warn, "health.battery_weak_x") } else { (Level::Ok, "") };
            with(finding(c, level, "health.battery_t", text), "percent", percent.to_string())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn product(state: u32) -> Product {
        Product { name: "AV".into(), state }
    }

    fn healthy() -> Snapshot {
        Snapshot {
            security: Security {
                antivirus: Some(vec![product(0x1000)]),
                firewall_products: vec![],
                firewall_profiles: vec![(Profile::Domain, true), (Profile::Private, true), (Profile::Public, true)],
                lua: Some(1),
                consent: Some(5),
                secure_boot: Some(true),
                tpm: Tpm::Found(2),
            },
            disks: Some(vec![disk(DiskHealth::Healthy)]),
            problems: Some(vec![]),
            gpus: vec![],
            activated: Some(true),
            reboot: false,
            battery: None,
            support: None,
        }
    }

    fn disk(health: DiskHealth) -> Disk {
        Disk {
            device_id: "0".into(),
            unique_id: "A".into(),
            name: "Disk".into(),
            media: Media::Ssd,
            bus: Bus::Nvme,
            size: 1,
            health,
        }
    }

    fn details(wear: Option<u8>) -> Details {
        Details {
            version: DETAILS_VERSION,
            reliability: vec![Reliability {
                device_id: "0".into(),
                unique_id: "A".into(),
                wear,
                temperature: None,
                hours: None,
                read_errors: None,
                write_errors: None,
            }],
            points: None,
            boots: None,
            created: None,
        }
    }

    fn find<'a>(findings: &'a [Finding], title: &str) -> &'a Finding {
        findings.iter().find(|f| f.title == title).unwrap_or_else(|| panic!("немає знахідки {title}: {findings:?}"))
    }

    fn level_of(snapshot: &Snapshot, title: &str) -> Level {
        find(&evaluate(snapshot, None), title).level
    }

    #[test]
    fn healthy_snapshot_has_nothing_to_fix() {
        assert!(to_fix(&evaluate(&healthy(), None)).is_empty());
    }

    #[test]
    fn failed_queries_are_unknown_not_ok() {
        let mut s = healthy();
        s.security.antivirus = None;
        s.security.firewall_profiles = vec![];
        s.security.lua = None;
        s.security.consent = None;
        s.disks = None;
        s.problems = None;
        s.activated = None;
        let findings = evaluate(&s, None);
        for title in [
            "health.av_unknown_t",
            "health.fw_unknown_t",
            "health.uac_unknown_t",
            "health.disk_unknown_t",
            "health.devices_unknown_t",
            "health.activation_unknown_t",
        ] {
            assert_eq!(find(&findings, title).level, Level::Unknown, "{title}");
        }
        assert!(to_fix(&findings).is_empty());
    }

    #[test]
    fn disabled_antivirus_is_bad() {
        let mut s = healthy();
        s.security.antivirus = Some(vec![product(0)]);
        assert_eq!(level_of(&s, "health.av_off_t"), Level::Bad);
    }

    #[test]
    fn stale_antivirus_is_warn() {
        let mut s = healthy();
        s.security.antivirus = Some(vec![product(0x1000 | 0x10)]);
        assert_eq!(level_of(&s, "health.av_title"), Level::Warn);
    }

    #[test]
    fn expired_or_snoozed_protection_is_not_on() {
        let mut s = healthy();
        for state in [0x2000, 0x3000, 0x43000] {
            s.security.antivirus = Some(vec![product(state)]);
            assert_eq!(level_of(&s, "health.av_off_t"), Level::Bad, "{state:#x}");
        }
        s.security.firewall_products = vec![product(0x3000)];
        s.security.firewall_profiles = vec![(Profile::Public, false)];
        assert_eq!(level_of(&s, "health.fw_win_t"), Level::Bad);
    }

    #[test]
    fn end_of_windows_support_warns_from_sixty_days_before() {
        let mut s = healthy();
        let title = |s: &Snapshot| {
            let findings = evaluate(s, None);
            findings.iter().find(|f| f.title.starts_with("health.support")).map(|f| (f.title, f.level))
        };
        assert_eq!(title(&s), None);
        for (today, expected) in [
            ((2026, 8, 13), ("health.support_t", Level::Ok)), // 61 день
            ((2026, 8, 14), ("health.support_soon_t", Level::Warn)),
            ((2026, 10, 13), ("health.support_soon_t", Level::Warn)), // останній день
            ((2026, 10, 14), ("health.support_over_t", Level::Warn)),
        ] {
            s.support = support(26100, "Professional", today);
            assert_eq!(title(&s), Some(expected), "{today:?}");
        }
    }

    #[test]
    fn support_depends_on_the_edition_and_unknown_builds_are_silent() {
        let today = (2026, 12, 22);
        let days = |build, edition| support(build, edition, today).map(|s| s.days_left);
        assert_eq!(days(26100, "Core"), Some(-70));
        assert_eq!(days(26100, "Enterprise"), Some(294));
        assert_eq!(support(26300, "Professional", today).map(|s| s.end), Some((2028, 10, 10)));
        for (build, edition) in
            [(99999, "Core"), (26100, "EnterpriseS"), (26100, "ServerStandard"), (19044, "Enterprise")]
        {
            assert_eq!(days(build, edition), None, "{build} {edition}");
        }
        assert_eq!(day_number((2028, 3, 1)) - day_number((2028, 2, 28)), 2);
        assert_eq!(day_number((2027, 1, 1)) - day_number((2026, 12, 31)), 1);
    }

    #[test]
    fn third_party_antivirus_covers_disabled_defender() {
        let mut s = healthy();
        s.security.antivirus = Some(vec![product(0), Product { name: "Other".into(), state: 0x1000 }]);
        let findings = evaluate(&s, None);
        let av = find(&findings, "health.av_title");
        assert_eq!(av.level, Level::Ok);
        assert!(av.vars.contains(&("names", "Other".to_string())));
    }

    #[test]
    fn partial_firewall_data_cannot_confirm_protection() {
        let mut s = healthy().security;
        s.firewall_profiles = vec![(Profile::Private, true)];
        assert_eq!(firewall(&s).level, Level::Unknown);
    }

    #[test]
    fn incomplete_uac_settings_preserve_known_warnings() {
        assert_eq!(uac(Some(1), None).level, Level::Unknown);
        assert_eq!(uac(None, Some(5)).level, Level::Unknown);
        assert_eq!(uac(None, Some(0)).level, Level::Warn);
        assert_eq!(uac(Some(0), None).level, Level::Bad);
    }

    #[test]
    fn firewall_off_without_third_party_is_bad() {
        let mut s = healthy();
        s.security.firewall_profiles = vec![(Profile::Domain, true), (Profile::Public, false)];
        let findings = evaluate(&s, None);
        let fw = find(&findings, "health.fw_win_t");
        assert_eq!(fw.level, Level::Bad);
        assert!(fw.vars.contains(&("profiles", "health.p_public".to_string())));
    }

    #[test]
    fn third_party_firewall_is_ok() {
        let mut s = healthy();
        s.security.firewall_profiles = vec![(Profile::Public, false)];
        s.security.firewall_products = vec![product(0x1000)];
        assert_eq!(level_of(&s, "health.fw_title"), Level::Ok);
    }

    #[test]
    fn uac_off_is_bad_and_silent_is_warn() {
        let mut s = healthy();
        s.security.lua = Some(0);
        assert_eq!(level_of(&s, "health.uac_off_t"), Level::Bad);
        s.security.lua = Some(1);
        s.security.consent = Some(0);
        assert_eq!(level_of(&s, "health.uac_silent_t"), Level::Warn);
    }

    #[test]
    fn secure_boot_missing_key_is_info_not_a_failed_check() {
        let mut s = healthy();
        s.security.secure_boot = None;
        let findings = evaluate(&s, None);
        let sb = find(&findings, "health.sb_title");
        assert_eq!((sb.level, sb.text), (Level::Info, "health.sb_legacy_x"));
        // Старий BIOS — не «не все вдалося перевірити».
        assert_eq!(verdict(&findings), Verdict::AllOk);
        s.security.secure_boot = Some(false);
        assert_eq!(level_of(&s, "health.sb_title"), Level::Warn);
    }

    #[test]
    fn zero_disks_are_unknown_not_ok() {
        let mut s = healthy();
        s.disks = Some(vec![]);
        let findings = evaluate(&s, None);
        let disk = find(&findings, "health.disk_unknown_t");
        assert_eq!((disk.level, disk.text), (Level::Unknown, "health.disk_none_x"));
        assert_eq!(findings.iter().filter(|f| f.card == Card::Disks).count(), 1);
        assert_eq!(verdict(&findings), Verdict::Unchecked(1));
    }

    #[test]
    fn unknown_disk_state_but_worn_is_warn() {
        let mut s = healthy();
        s.disks = Some(vec![disk(DiskHealth::Unknown)]);
        let worn = details(Some(90));
        let findings = evaluate(&s, Some(&worn));
        let disk = find(&findings, "health.disk_t");
        assert_eq!((disk.level, disk.text), (Level::Warn, "health.disk_worn_x"));
        assert_eq!(find(&evaluate(&s, Some(&details(Some(10)))), "health.disk_t").level, Level::Unknown);
    }

    #[test]
    fn summary_chips_name_the_problem() {
        let chip_of = |s: &Snapshot, d: Option<&Details>, title: &str| find(&evaluate(s, d), title).chip;
        let mut s = healthy();
        s.security.antivirus = Some(vec![product(0x1000 | 0x10)]);
        assert_eq!(chip_of(&s, None, "health.av_title"), "health.av_stale_c");
        s.security.secure_boot = Some(false);
        assert_eq!(chip_of(&s, None, "health.sb_title"), "health.sb_off_c");
        s.security.firewall_profiles = vec![(Profile::Public, false)];
        assert_eq!(chip_of(&s, None, "health.fw_win_t"), "health.fw_off_c");
        s.disks = Some(vec![disk(DiskHealth::Unhealthy)]);
        assert_eq!(chip_of(&s, None, "health.disk_t"), "health.disk_bad_c");
        s.disks = Some(vec![disk(DiskHealth::Warning)]);
        assert_eq!(chip_of(&s, None, "health.disk_t"), "health.disk_warn_c");
        s.disks = Some(vec![disk(DiskHealth::Healthy)]);
        assert_eq!(chip_of(&s, Some(&details(Some(95))), "health.disk_t"), "health.disk_worn_c");
        // Заголовки, які вже називають проблему, свого короткого тексту не потребують.
        s.security.tpm = Tpm::Missing;
        assert_eq!(chip_of(&s, None, "health.tpm_missing_t"), "");
    }

    #[test]
    fn tpm_errors_other_than_not_found_are_unknown() {
        let mut s = healthy();
        s.security.tpm = Tpm::Unknown;
        assert_eq!(level_of(&s, "health.tpm_unknown_t"), Level::Unknown);
        s.security.tpm = Tpm::Missing;
        assert_eq!(level_of(&s, "health.tpm_missing_t"), Level::Warn);
        s.security.tpm = Tpm::Found(1);
        let findings = evaluate(&s, None);
        let tpm = find(&findings, "health.tpm_title");
        assert_eq!(tpm.level, Level::Ok);
        assert!(tpm.vars.contains(&("name", "TPM 1.2".to_string())));
    }

    #[test]
    fn unhealthy_disk_is_bad_and_warning_is_warn() {
        let mut s = healthy();
        s.disks = Some(vec![disk(DiskHealth::Unhealthy)]);
        assert_eq!(level_of(&s, "health.disk_t"), Level::Bad);
        s.disks = Some(vec![disk(DiskHealth::Warning)]);
        assert_eq!(level_of(&s, "health.disk_t"), Level::Warn);
        s.disks = Some(vec![disk(DiskHealth::Unknown)]);
        assert_eq!(level_of(&s, "health.disk_t"), Level::Unknown);
    }

    #[test]
    fn worn_disk_is_warn_only_with_details() {
        let s = healthy();
        let worn = details(Some(95));
        assert_eq!(find(&evaluate(&s, Some(&worn)), "health.disk_t").level, Level::Warn);
        assert_eq!(find(&evaluate(&s, None), "health.disk_t").level, Level::Ok);
        assert_eq!(find(&evaluate(&s, Some(&details(Some(89)))), "health.disk_t").level, Level::Ok);
    }

    /// Диск замінили, а детальне лишилося від старого: знос новому не приписуємо.
    #[test]
    fn a_new_disk_with_the_old_number_is_not_worn() {
        let (mut s, mut worn) = (healthy(), details(Some(95)));
        s.disks.as_mut().expect("диски")[0].unique_id = "B".into();
        assert_eq!(find(&evaluate(&s, Some(&worn)), "health.disk_t").level, Level::Ok);
        // Ідентифікатора немає — лишається номер.
        worn.reliability[0].unique_id.clear();
        assert_eq!(find(&evaluate(&s, Some(&worn)), "health.disk_t").level, Level::Warn);
    }

    #[test]
    fn problem_devices_are_one_finding() {
        let mut s = healthy();
        s.problems = Some((0..3).map(|i| Problem { name: format!("D{i}"), code: 28 }).collect());
        let findings = evaluate(&s, None);
        let devices: Vec<_> = findings.iter().filter(|f| f.card == Card::Devices).collect();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].level, Level::Bad);
        assert!(devices[0].vars.contains(&("n", "3".to_string())));
        assert!(devices[0].vars.contains(&("list", "D0, D1, D2".to_string())));
    }

    #[test]
    fn missing_battery_has_no_row() {
        let findings = evaluate(&healthy(), None);
        assert!(findings.iter().all(|f| !f.title.starts_with("health.battery")));
    }

    #[test]
    fn weak_battery_is_warn() {
        let mut s = healthy();
        s.battery = Some(Battery { designed: 100, full: 59 });
        assert_eq!(level_of(&s, "health.battery_t"), Level::Warn);
        s.battery = Some(Battery { designed: 100, full: 60 });
        assert_eq!(level_of(&s, "health.battery_t"), Level::Ok);
        s.battery = Some(Battery { designed: 0, full: 0 });
        assert_eq!(level_of(&s, "health.battery_unknown_t"), Level::Unknown);
    }

    #[test]
    fn reboot_finding_only_when_needed() {
        let mut s = healthy();
        assert!(evaluate(&s, None).iter().all(|f| f.title != "health.reboot_t"));
        s.reboot = true;
        assert_eq!(level_of(&s, "health.reboot_t"), Level::Warn);
    }

    #[test]
    fn summary_is_grey_when_checks_failed() {
        assert_eq!(verdict(&evaluate(&healthy(), None)), Verdict::AllOk);
        let mut s = healthy();
        s.security.tpm = Tpm::Unknown;
        s.disks = None;
        assert_eq!(verdict(&evaluate(&s, None)), Verdict::Unchecked(2));
        // Те, що варто виправити, важливіше за невдалі перевірки.
        s.security.secure_boot = Some(false);
        assert_eq!(verdict(&evaluate(&s, None)), Verdict::Fix(1, Level::Warn));
        s.security.lua = Some(0);
        assert_eq!(verdict(&evaluate(&s, None)), Verdict::Fix(2, Level::Bad));
    }

    #[test]
    fn bad_comes_before_warn_in_to_fix() {
        let mut s = healthy();
        s.security.secure_boot = Some(false); // Warn, раніше за диск
        s.disks = Some(vec![disk(DiskHealth::Unhealthy)]); // Bad
        let findings = evaluate(&s, None);
        let levels: Vec<_> = to_fix(&findings).iter().map(|f| f.level).collect();
        assert_eq!(levels, [Level::Bad, Level::Warn]);
    }

    #[test]
    fn details_round_trip() {
        let mut d = details(Some(3));
        d.created = Some(Created::Failed(5));
        d.boots = Some(vec![Boot { when: "17.11.2026 15:30".into(), ms: 1234 }]);
        let text = serde_json::to_string(&d).expect("серіалізація");
        assert_eq!(parse_details(&text), Some(d));
    }

    #[test]
    fn details_with_another_version_are_rejected() {
        let mut d = details(None);
        d.version = 2;
        let text = serde_json::to_string(&d).expect("серіалізація");
        assert_eq!(parse_details(&text), None);
    }

    #[test]
    fn broken_details_are_rejected() {
        assert_eq!(parse_details(""), None);
        assert_eq!(parse_details("{"), None);
    }

    #[test]
    fn same_newest_point_means_skipped() {
        assert_eq!(created(Ok(Some(7)), Ok(Some(7)), Ok(())), Created::Skipped);
        assert_eq!(created(Ok(Some(7)), Ok(Some(8)), Ok(())), Created::Done);
        assert_eq!(created(Ok(None), Ok(Some(1)), Ok(())), Created::Done);
        assert_eq!(created(Ok(Some(7)), Ok(Some(7)), Err(5)), Created::Failed(5));
        assert_eq!(created(Ok(None), Ok(None), Err(5)), Created::Failed(5));
    }

    #[test]
    fn unread_point_list_is_unconfirmed_not_done() {
        assert_eq!(created(Err(Unread), Ok(Some(1)), Ok(())), Created::Unconfirmed);
        assert_eq!(created(Err(Unread), Err(Unread), Ok(())), Created::Unconfirmed);
        assert_eq!(created(Ok(Some(7)), Err(Unread), Ok(())), Created::Unconfirmed);
        assert_eq!(created(Ok(None), Err(Unread), Ok(())), Created::Unconfirmed);
        // Список прочитався, але точки після створення немає — теж не «створено».
        assert_eq!(created(Ok(None), Ok(None), Ok(())), Created::Unconfirmed);
        assert_eq!(created(Err(Unread), Err(Unread), Err(5)), Created::Failed(5));
    }

    #[test]
    fn unconfirmed_round_trips() {
        let mut d = details(None);
        d.created = Some(Created::Unconfirmed);
        let text = serde_json::to_string(&d).expect("серіалізація");
        assert_eq!(parse_details(&text), Some(d));
    }

    #[test]
    fn date_text_pads() {
        assert_eq!(date_text((2025, 3, 5)), "05.03.2025");
    }

    #[test]
    fn media_bus_and_health_codes() {
        assert_eq!([media_of(4), media_of(3), media_of(0)], [Media::Ssd, Media::Hdd, Media::Unknown]);
        assert_eq!([bus_of(17), bus_of(11), bus_of(7), bus_of(99)], [Bus::Nvme, Bus::Sata, Bus::Usb, Bus::Other]);
        assert_eq!(
            [health_of(0), health_of(1), health_of(2), health_of(5)],
            [DiskHealth::Healthy, DiskHealth::Warning, DiskHealth::Unhealthy, DiskHealth::Unknown]
        );
    }

    #[test]
    fn known_problem_codes_have_texts() {
        assert_eq!(problem_key(28), "health.code.no_driver");
        assert_eq!(problem_key(999), "health.code_other");
    }
}
