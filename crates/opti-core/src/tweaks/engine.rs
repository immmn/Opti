//! Стан, доступність, застосування й відкат оптимізацій.

use super::catalog::{Kind, Needs, Rec, StartMode, Tweak, V, WIN11};
use super::{Hive, Journal, RegValue, Sys, SysError, Want};
use serde_json::{json, Value};

/// Умови цього комп'ютера.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Env {
    pub admin: bool,
    pub battery: bool,
    pub build: u32,
    /// `None` — обладнання не вдалося визначити: служби, що від нього залежать, не пропонуються.
    pub hardware: Option<Hardware>,
    /// Чи можна запускати `powercfg`, `sc`, `secedit` (у режимі перевірки — ні).
    pub commands: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Hardware {
    pub printer: bool,
    pub bluetooth: bool,
    pub biometric: bool,
}

/// Чому зміна зараз недоступна.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Win11Only,
    NewerWindows,
    NotFound,
    HardwareUnknown,
    HasPrinter,
    HasBluetooth,
    HasBiometric,
    TestMode,
    /// У цій Windows зміна вже нічого не дає (Copilot став окремою програмою).
    Obsolete,
}

impl Reason {
    pub fn key(self) -> &'static str {
        match self {
            Reason::Win11Only => "reason.win11_only",
            Reason::NewerWindows => "reason.newer_windows",
            Reason::NotFound => "reason.not_found",
            Reason::HardwareUnknown => "reason.hw_unknown",
            Reason::HasPrinter => "reason.has_printer",
            Reason::HasBluetooth => "reason.has_bluetooth",
            Reason::HasBiometric => "reason.has_biometric",
            Reason::TestMode => "reason.test_mode",
            Reason::Obsolete => "reason.obsolete",
        }
    }
}

pub type Result<T> = std::result::Result<T, String>;

fn err(e: SysError) -> String {
    e.to_string()
}

pub fn is_recommended(t: &Tweak, env: &Env) -> bool {
    match t.rec {
        Rec::Yes => true,
        Rec::No => false,
        Rec::NotOnBattery => !env.battery,
    }
}

fn needs_commands(t: &Tweak) -> bool {
    matches!(t.kind, Kind::PowerPlan | Kind::Services(..) | Kind::Hibernate)
}

/// `Ok(())` — можна змінювати. Права адміністратора тут не перевіряються: без них зміну
/// виконає окремий процес із запитом UAC.
pub fn available(t: &Tweak, sys: &dyn Sys, env: &Env) -> std::result::Result<(), Reason> {
    if env.build < t.min_build {
        // На Windows 10 — «лише для Windows 11»; на старішій Windows 11 — «потрібна новіша версія».
        return Err(if t.min_build >= WIN11 && env.build < WIN11 { Reason::Win11Only } else { Reason::NewerWindows });
    }
    // Застосоване раніше можна повернути й тут.
    if env.build >= t.obsolete_from && !is_applied(t, sys, env) {
        return Err(Reason::Obsolete);
    }
    if needs_commands(t) && !env.commands {
        return Err(Reason::TestMode);
    }
    if let Kind::Services(list, needs) = t.kind {
        if present_services(list, sys).is_empty() {
            return Err(Reason::NotFound);
        }
        // Уже вимкнене завжди можна повернути — навіть якщо обладнання з'явилося.
        if let Some(needs) = needs {
            if !is_applied(t, sys, env) {
                match (env.hardware, needs) {
                    (None, _) => return Err(Reason::HardwareUnknown),
                    (Some(hw), Needs::Printer) if hw.printer => return Err(Reason::HasPrinter),
                    (Some(hw), Needs::Bluetooth) if hw.bluetooth => return Err(Reason::HasBluetooth),
                    (Some(hw), Needs::Biometric) if hw.biometric => return Err(Reason::HasBiometric),
                    _ => {}
                }
            }
        }
    }
    Ok(())
}

/// Чи стоїть у реєстрі значення оптимізації.
fn value_is_on(v: &V, sys: &dyn Sys) -> bool {
    sys.read(v.hive, v.key, v.name).map_or(v.on_when_missing, |cur| cur.matches(&v.on))
}

/// Чи діє зміна — за реєстром. Схему живлення так не прочитати (потрібен запуск
/// `powercfg`), тому для неї тут завжди `false`; повний стан дає [`state`].
pub fn is_applied(t: &Tweak, sys: &dyn Sys, _env: &Env) -> bool {
    match t.kind {
        Kind::Reg(vals) | Kind::Ucpd(vals) => vals.iter().all(|v| value_is_on(v, sys)),
        Kind::PowerPlan => false,
        Kind::Services(list, _) => {
            let present = present_services(list, sys);
            !present.is_empty() && present.iter().all(|s| service_start(sys, s) == Some(4))
        }
        Kind::Hibernate => sys
            .read(Hive::LocalMachine, POWER_KEY, "HibernateEnabled")
            .and_then(|v| v.as_dword())
            .is_some_and(|v| v == 0),
        Kind::DxSetting(setting) => dx_read(sys).unwrap_or_default().iter().any(|(k, v)| k == setting && v == "1"),
        Kind::ClassicMenu => sys.key_exists(Hive::CurrentUser, CLASSIC_KEY),
    }
}

/// Стан схеми живлення (потребує запуску `powercfg`).
pub fn power_state(sys: &mut dyn Sys, journal: &Journal) -> bool {
    active_scheme(sys).is_ok_and(|g| high_plans(journal).contains(&g))
}

/// Чи діє частина оптимізації: журнал охоплює не всі значення каталогу, і всі записані досі стоять.
/// Так буває, коли її ввімкнула стара версія Opti або відкат зупинився посередині. Повний журнал
/// сюди не підходить — там вирішує [`is_applied`].
fn older_values_are_on(t: &Tweak, vals: &[V], sys: &dyn Sys, journal: &Journal) -> bool {
    let Some(saved) = journal.get(t.id).and_then(Value::as_array) else { return false };
    saved.len() < vals.len()
        && validate_backup(t, journal).is_ok()
        && vals.iter().filter(|v| saved.iter().any(|e| own_entry(v, e))).all(|v| value_is_on(v, sys))
}

/// Позначка в журналі: застосування почалося й не закінчилося (див. [`stopped_halfway`]).
fn unfinished(t: &Tweak) -> String {
    format!("{}:unfinished", t.id)
}

/// Чи зупинилося застосування посередині: запис відмовив, а повернути зроблене не вдалося, або Opti
/// тоді впала. Частина значень уже наша, тож зміну треба дати вимкнути.
fn stopped_halfway(t: &Tweak, vals: &[V], sys: &dyn Sys, journal: &Journal) -> bool {
    journal.has(t.id) && journal.has(&unfinished(t)) && vals.iter().any(|v| value_is_on(v, sys))
}

/// Чи лишилася сама копія схеми живлення: схему вже повернуто, а видалити копію не вдалося.
fn plan_left_over(t: &Tweak, journal: &Journal) -> bool {
    matches!(t.kind, Kind::PowerPlan) && !journal.has(t.id) && !created_plans(journal).is_empty()
}

/// Стан будь-якої оптимізації, включно зі схемою живлення.
pub fn state(t: &Tweak, sys: &mut dyn Sys, env: &Env, journal: &Journal) -> bool {
    match t.kind {
        Kind::PowerPlan => env.commands && (power_state(sys, journal) || plan_left_over(t, journal)),
        Kind::Services(list, _) if journal.has(t.id) => list.iter().any(|(s, _)| service_start(sys, s) == Some(4)),
        Kind::Reg(vals) | Kind::Ucpd(vals) => {
            is_applied(t, sys, env)
                || older_values_are_on(t, vals, sys, journal)
                || stopped_halfway(t, vals, sys, journal)
        }
        _ => is_applied(t, sys, env),
    }
}

/// Чи діє оптимізація лише частково: частину служб не вдалося вимкнути, частину значень — повернути,
/// або її ввімкнула стара версія Opti, що знала менше значень, або лишилася копія схеми живлення.
/// `applied` — відповідь [`state`].
pub fn is_partial(t: &Tweak, sys: &dyn Sys, env: &Env, journal: &Journal, applied: bool) -> bool {
    let whole = match t.kind {
        Kind::Services(..) | Kind::Reg(_) | Kind::Ucpd(_) => is_applied(t, sys, env),
        _ => !plan_left_over(t, journal),
    };
    applied && !whole
}

fn validate_backup(t: &Tweak, journal: &Journal) -> Result<()> {
    let guid = |value: &Value| value.as_str().is_some_and(|g| find_guid(g).as_deref() == Some(g));
    let invalid = || format!("invalid journal entry: {}", t.id);
    if matches!(t.kind, Kind::PowerPlan) {
        if let Some(created) = journal.get(CREATED_PLANS) {
            if !created
                .as_array()
                .is_some_and(|a| a.iter().all(|v| guid(v) && v != BALANCED && v != HIGH && v != ULTIMATE))
            {
                return Err(invalid());
            }
        }
    }
    let Some(saved) = journal.get(t.id) else { return Ok(()) };
    let valid = match t.kind {
        // Записів може бути менше, ніж значень: оптимізація доросла в новій версії Opti.
        Kind::Reg(vals) | Kind::Ucpd(vals) => saved.as_array().is_some_and(|entries| {
            let readable = |e: &Value| {
                e.get("value")
                    .is_some_and(|value| value.is_null() || serde_json::from_value::<RegValue>(value.clone()).is_ok())
            };
            !entries.is_empty()
                && entries.iter().all(|e| readable(e) && vals.iter().any(|v| own_entry(v, e)))
                && vals.iter().all(|v| entries.iter().filter(|e| own_entry(v, e)).count() <= 1)
        }),
        Kind::Services(list, _) => saved.as_object().is_some_and(|map| {
            !map.is_empty()
                && map.iter().all(|(name, v)| {
                    list.iter().any(|(s, _)| s == name)
                        && matches!(v["start"].as_u64(), Some(2..=4))
                        && v["delayed"].is_boolean()
                })
        }),
        // `null` писали старі версії, коли `powercfg` не назвав активної схеми: відкат ставить «Збалансовану».
        Kind::PowerPlan => saved.get("previous").is_some_and(|v| v.is_null() || guid(v)),
        Kind::Hibernate => saved.get("was").is_some_and(|v| v.is_null() || matches!(v.as_u64(), Some(0 | 1))),
        Kind::DxSetting(_) => match saved["had"].as_bool() {
            Some(true) => saved["value"].is_string(),
            Some(false) => saved.get("value").is_some_and(Value::is_null),
            None => false,
        },
        Kind::ClassicMenu => saved["clsid"] == CLASSIC_CLSID,
    };
    if valid {
        Ok(())
    } else {
        Err(invalid())
    }
}

pub fn apply(t: &Tweak, sys: &mut dyn Sys, env: &Env, journal: &mut Journal) -> Result<()> {
    validate_backup(t, journal)?;
    available(t, sys, env).map_err(|reason| reason.key().to_string())?;
    match t.kind {
        Kind::Reg(vals) => reg_apply(t, vals, sys, journal, false),
        Kind::Ucpd(vals) => reg_apply(t, vals, sys, journal, env.commands),
        Kind::PowerPlan => power_apply(t, sys, journal),
        Kind::Services(list, _) => services_apply(t, list, sys, journal),
        Kind::Hibernate => hibernate_apply(t, sys, journal),
        Kind::DxSetting(setting) => dx_apply(t, setting, sys, journal),
        Kind::ClassicMenu => {
            if !journal.has(t.id) {
                journal.backup(t.id, json!({ "clsid": CLASSIC_CLSID }))?;
            }
            // Порожнє значення за замовчуванням у ключі — у цьому весь трюк.
            sys.write(Hive::CurrentUser, CLASSIC_KEY, "", &RegValue::sz("")).map_err(err)
        }
    }
}

pub fn revert(t: &Tweak, sys: &mut dyn Sys, env: &Env, journal: &mut Journal) -> Result<()> {
    validate_backup(t, journal)?;
    match t.kind {
        Kind::Reg(vals) => reg_revert(t, vals, sys, env, journal, false),
        Kind::Ucpd(vals) => reg_revert(t, vals, sys, env, journal, env.commands),
        Kind::PowerPlan => power_revert(t, sys, journal),
        Kind::Services(list, _) => services_revert(t, list, sys, journal),
        Kind::Hibernate => {
            // Вимкнену ще до Opti гібернацію лишаємо вимкненою.
            let was_off = journal.get(t.id).and_then(|v| v.get("was")).and_then(Value::as_u64) == Some(0);
            run_ok(sys, "powercfg", &["/hibernate", if was_off { "off" } else { "on" }])?;
            journal.remove(t.id);
            Ok(())
        }
        Kind::DxSetting(setting) => dx_revert(t, setting, sys, journal),
        Kind::ClassicMenu => {
            sys.delete_tree(Hive::CurrentUser, CLASSIC_CLSID).map_err(err)?;
            journal.remove(t.id);
            Ok(())
        }
    }
}

fn run_ok(sys: &mut dyn Sys, program: &str, args: &[&str]) -> Result<String> {
    let (code, out) = sys.run(program, args);
    if code == 0 {
        Ok(out)
    } else {
        Err(failure(program, code, &out))
    }
}

fn failure(program: &str, code: i32, out: &str) -> String {
    format!("{program}: {}", if out.trim().is_empty() { format!("код {code}") } else { out.trim().to_string() })
}

/// ERROR_SERVICE_ALREADY_RUNNING від `sc start`: служба вже працює — саме цього й треба.
const ALREADY_RUNNING: i32 = 1056;

// ---------------------------------------------------------------- реєстр

fn saved_entry(v: &V, value: &Option<RegValue>) -> Value {
    json!({ "hive": v.hive, "key": v.key, "name": v.name, "value": value })
}

/// Чи це запис самої оптимізації: той самий вулик, ключ і значення, що в каталозі. Журнал лежить
/// у теці користувача, а відкат іде й з правами адміністратора — чужий ключ із підміненого
/// журналу не записуємо.
fn own_entry(v: &V, e: &Value) -> bool {
    let hive = serde_json::from_value::<Hive>(e["hive"].clone()).ok();
    hive == Some(v.hive) && e["key"] == v.key && e["name"] == v.name
}

fn restore_entry(sys: &mut dyn Sys, e: &Value, via_secedit: bool) -> std::result::Result<(), SysError> {
    let hive: Hive = serde_json::from_value(e["hive"].clone()).map_err(|x| SysError::Other(x.to_string()))?;
    let key = e["key"].as_str().unwrap_or_default();
    let name = e["name"].as_str().unwrap_or_default();
    match serde_json::from_value::<Option<RegValue>>(e["value"].clone()) {
        Ok(Some(value)) => match sys.write(hive, key, name, &value) {
            Err(SysError::Denied) if via_secedit => secedit_write(sys, hive, key, name, &value),
            other => other,
        },
        // Значення не було: прибираємо його, а якщо драйвер UCPD не дає — ставимо стандартне (віджети дозволено).
        Ok(None) => match sys.delete(hive, key, name) {
            Err(SysError::Denied) if via_secedit => secedit_write(sys, hive, key, name, &RegValue::dword(1)),
            other => other,
        },
        Err(x) => Err(SysError::Other(x.to_string())),
    }
}

fn reg_write(sys: &mut dyn Sys, v: &V, value: &RegValue, via_secedit: bool) -> std::result::Result<(), SysError> {
    match sys.write(v.hive, v.key, v.name, value) {
        Err(SysError::Denied) if via_secedit => secedit_write(sys, v.hive, v.key, v.name, value),
        other => other,
    }
}

/// Що записати, коли оптимізація знімала лише біти, а число відтоді змінив користувач: його число
/// з цими бітами від `old` (без нього — від стандарту). `None` — повертати `old` цілком: у реєстрі
/// досі рівно те, що записав Opti, або котресь із чисел не читається.
fn bits_back(v: &V, sys: &dyn Sys, old: Option<&RegValue>) -> Option<RegValue> {
    let Want::ClearBits(bits, _) = v.on else { return None };
    let current = sys.read(v.hive, v.key, v.name).filter(|cur| *cur != v.on.value(old))?;
    let flags = |value: &RegValue| value.as_string().and_then(|t| t.trim().parse::<u32>().ok());
    let old = old.cloned().or_else(|| v.default.map(|d| d.value(None)))?;
    Some(RegValue::sz(&((flags(&current)? & !bits) | (flags(&old)? & bits)).to_string()))
}

fn reg_apply(t: &Tweak, vals: &[V], sys: &mut dyn Sys, journal: &mut Journal, via_secedit: bool) -> Result<()> {
    let current: Vec<Option<RegValue>> =
        vals.iter().map(|v| sys.read_checked(v.hive, v.key, v.name).map_err(err)).collect::<Result<_>>()?;
    // Повторна спроба має власний знімок для відкату.
    let saved: Vec<Value> = vals.iter().zip(&current).map(|(v, cur)| saved_entry(v, cur)).collect();
    // У журналі перший запис лишається, поки значення — наше. Змінене відтоді користувачем
    // зберігаємо наново: повертати треба до нього.
    let previous = journal.get(t.id).cloned();
    let backup = vals.iter().zip(&current).zip(&saved).map(|((v, cur), now)| {
        let ours = cur.as_ref().is_some_and(|c| c.matches(&v.on));
        let old = previous.as_ref().and_then(Value::as_array).and_then(|a| a.iter().find(|e| own_entry(v, e)));
        old.filter(|_| ours).unwrap_or(now).clone()
    });
    // Невдала повторна спроба вертає журнал, яким він був, разом із позначкою попередньої.
    let was_unfinished = journal.has(&unfinished(t));
    journal.set(&unfinished(t), json!(true));
    if let Err(e) = journal.backup(t.id, backup.collect()) {
        if !was_unfinished {
            journal.remove(&unfinished(t));
        }
        return Err(e);
    }
    for (done, v) in vals.iter().enumerate() {
        if let Err(e) = reg_write(sys, v, &v.on.value(current[done].as_ref()), via_secedit) {
            let mut failures = Vec::new();
            for entry in saved[..done].iter().rev() {
                if let Err(error) = restore_entry(sys, entry, via_secedit) {
                    failures.push(err(error));
                }
            }
            if !failures.is_empty() {
                return Err(format!("{e}; rollback: {}", failures.join(", ")));
            }
            match previous {
                Some(old) => journal.set(t.id, old),
                None => journal.remove(t.id),
            }
            if !was_unfinished {
                journal.remove(&unfinished(t));
            }
            return Err(err(e));
        }
    }
    journal.remove(&unfinished(t));
    Ok(())
}

fn reg_revert(
    t: &Tweak,
    vals: &[V],
    sys: &mut dyn Sys,
    env: &Env,
    journal: &mut Journal,
    via_secedit: bool,
) -> Result<()> {
    let saved = journal.get(t.id).and_then(Value::as_array).cloned().unwrap_or_default();
    restore_entries(t, vals, saved.clone(), sys, journal, via_secedit)?;
    // Журналу немає, або він уже містив «оптимізовані» значення — ставимо стандарт Windows.
    // Значень, яких немає в журналі старої версії, Opti не змінював — їх не чіпаємо.
    if saved.is_empty() || is_applied(t, sys, env) {
        let ours = vals.iter().filter(|v| saved.is_empty() || saved.iter().any(|e| own_entry(v, e)));
        let defaults = ours.map(|v| saved_entry(v, &v.default.map(|d| d.value(None)))).collect();
        restore_entries(t, vals, defaults, sys, journal, via_secedit)?;
    }
    journal.remove(t.id);
    journal.remove(&unfinished(t));
    // Збій запису журналу посеред відкату не зупиняв його; тут він стане помилкою, якщо не минув.
    journal.flush()
}

/// Повертає значення із записів. Щойно значення перестає бути «оптимізованим», його запис зникає з
/// журналу: після збою там лишається тільки неповернуте, зміна видна як часткова
/// ([`older_values_are_on`]), і повторний відкат доводить справу до кінця.
fn restore_entries(
    t: &Tweak,
    vals: &[V],
    mut entries: Vec<Value>,
    sys: &mut dyn Sys,
    journal: &mut Journal,
    via_secedit: bool,
) -> Result<()> {
    for entry in entries.clone() {
        let Some(v) = vals.iter().find(|v| own_entry(v, &entry)) else { continue };
        let old = serde_json::from_value::<Option<RegValue>>(entry["value"].clone()).ok().flatten();
        match bits_back(v, sys, old.as_ref()) {
            Some(value) => reg_write(sys, v, &value, via_secedit),
            None => restore_entry(sys, &entry, via_secedit),
        }
        .map_err(err)?;
        if !value_is_on(v, sys) {
            entries.retain(|e| *e != entry);
            if !entries.is_empty() {
                journal.set(t.id, Value::Array(entries.clone()));
                let _ = journal.flush();
            }
        }
    }
    Ok(())
}

/// Власна тека на кожен виклик: паралельні виклики не чіпають файлів один одного.
fn secedit_dir() -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir().join(format!("opti-secedit-{}-{n}", std::process::id()))
}

/// Запис значення HKLM через шаблон безпеки (secedit.exe). Драйвер UCPD у Windows 11 24H2+
/// блокує прямий запис деяких значень (наприклад, віджетів) навіть адміністратору, а
/// підписаний Microsoft secedit у його списку заборонених процесів немає.
/// Шаблон `.inf` пишеться в %TEMP% з підвищеного процесу — той самий прийнятий ризик, що й файл завдання DNS.
fn secedit_write(
    sys: &mut dyn Sys,
    hive: Hive,
    key: &str,
    name: &str,
    value: &RegValue,
) -> std::result::Result<(), SysError> {
    if hive != Hive::LocalMachine {
        return Err(SysError::Denied);
    }
    let line = match (value.as_dword(), value.as_string()) {
        (Some(n), _) => format!(r"MACHINE\{key}\{name}=4,{n}"),
        (None, Some(s)) => format!("MACHINE\\{key}\\{name}=1,\"{}\"", s.replace('"', "\\\"")),
        _ => return Err(SysError::Denied),
    };
    let dir = secedit_dir();
    let _ = std::fs::create_dir_all(&dir);
    let inf = dir.join("opti.inf");
    let text = format!("[Version]\r\nsignature=\"$CHICAGO$\"\r\n\r\n[Registry Values]\r\n{line}\r\n");
    std::fs::write(&inf, text).map_err(|e| SysError::Other(e.to_string()))?;
    let (inf_s, db_s) = (inf.to_string_lossy().into_owned(), dir.join("opti.sdb").to_string_lossy().into_owned());
    let (code, out) = sys.run("secedit", &["/configure", "/db", &db_s, "/cfg", &inf_s, "/quiet"]);
    let _ = std::fs::remove_dir_all(&dir);
    if code == 0 {
        Ok(())
    } else {
        Err(SysError::Other(format!("secedit: {code} {}", out.trim())))
    }
}

// ---------------------------------------------------------------- схема живлення

pub const HIGH: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";
pub const ULTIMATE: &str = "e9a42b02-d5df-448d-aa00-03f14749eb61";
pub const BALANCED: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";
/// Схеми «Висока продуктивність», які Opti створив сам (ключ журналу).
const CREATED_PLANS: &str = "_created_power_plans";

/// Перший GUID у тексті (вивід `powercfg` локалізований, але GUID — завжди латиницею).
pub fn find_guid(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let groups = [8, 4, 4, 4, 12];
    'start: for start in 0..bytes.len() {
        let mut i = start;
        for (g, &len) in groups.iter().enumerate() {
            for _ in 0..len {
                if i >= bytes.len() || !bytes[i].is_ascii_hexdigit() {
                    continue 'start;
                }
                i += 1;
            }
            if g < groups.len() - 1 {
                if bytes.get(i) != Some(&b'-') {
                    continue 'start;
                }
                i += 1;
            }
        }
        return Some(lower[start..i].to_string());
    }
    None
}

fn guids(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(g) = find_guid(rest) {
        let pos = rest.to_ascii_lowercase().find(&g).unwrap_or(0) + g.len();
        found.push(g);
        rest = &rest[pos.min(rest.len())..];
    }
    found
}

fn created_plans(journal: &Journal) -> Vec<String> {
    journal
        .get(CREATED_PLANS)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|g| g.as_str().map(String::from)).collect())
        .unwrap_or_default()
}

fn high_plans(journal: &Journal) -> Vec<String> {
    let mut plans = vec![HIGH.to_string(), ULTIMATE.to_string()];
    plans.extend(created_plans(journal));
    plans
}

fn active_scheme(sys: &mut dyn Sys) -> Result<String> {
    find_guid(&run_ok(sys, "powercfg", &["/getactivescheme"])?)
        .ok_or_else(|| "powercfg /getactivescheme: немає GUID".into())
}

fn power_list(sys: &mut dyn Sys) -> Result<Vec<String>> {
    let list = guids(&run_ok(sys, "powercfg", &["/list"])?);
    if list.is_empty() {
        return Err("powercfg /list: немає GUID".into());
    }
    Ok(list)
}

fn power_apply(t: &Tweak, sys: &mut dyn Sys, journal: &mut Journal) -> Result<()> {
    let previous = active_scheme(sys)?;
    let listing = power_list(sys)?;
    // Схему, яку користувач вибрав уже після Opti, теж треба пам'ятати.
    if !journal.has(t.id) || !high_plans(journal).contains(&previous) {
        journal.backup(t.id, json!({ "previous": previous }))?;
    }
    let created = created_plans(journal);
    let target = if listing.iter().any(|g| g == HIGH) {
        HIGH.to_string()
    } else if let Some(g) = created.iter().find(|g| listing.contains(g)) {
        g.clone()
    } else {
        // На ноутбуках із Modern Standby схема прихована — створюємо її копію.
        let out = run_ok(sys, "powercfg", &["-duplicatescheme", HIGH])?;
        let g = find_guid(&out).ok_or_else(|| "powercfg -duplicatescheme: немає GUID".to_string())?;
        let mut all = created;
        all.push(g.clone());
        journal.backup(CREATED_PLANS, json!(all))?;
        g
    };
    run_ok(sys, "powercfg", &["/setactive", &target]).map(|_| ())
}

fn power_revert(t: &Tweak, sys: &mut dyn Sys, journal: &mut Journal) -> Result<()> {
    active_scheme(sys)?;
    let listing = power_list(sys)?;
    // Схему повернув ще попередній відкат: лишилося прибрати копію.
    if plan_left_over(t, journal) {
        return drop_plans(t, sys, journal, &listing);
    }
    let high = high_plans(journal);
    let previous = journal
        .get(t.id)
        .and_then(|v| v.get("previous"))
        .and_then(Value::as_str)
        .filter(|g| !high.iter().any(|h| h == g))
        .unwrap_or(BALANCED)
        .to_string();
    // Попередню схему могли видалити — тоді «Збалансована», вона є завжди.
    if let Err(e) = run_ok(sys, "powercfg", &["/setactive", &previous]) {
        if previous == BALANCED {
            return Err(e);
        }
        run_ok(sys, "powercfg", &["/setactive", BALANCED])?;
    }
    drop_plans(t, sys, journal, &listing)
}

/// Видаляє створені копії схеми. Що не вдалося — лишається в журналі ([`plan_left_over`]).
fn drop_plans(t: &Tweak, sys: &mut dyn Sys, journal: &mut Journal, listing: &[String]) -> Result<()> {
    let mut failed = Vec::new();
    let mut errors = Vec::new();
    for g in created_plans(journal) {
        if listing.contains(&g) {
            if let Err(e) = run_ok(sys, "powercfg", &["/delete", &g]) {
                errors.push(e);
                failed.push(g);
            }
        }
    }
    journal.remove(t.id);
    if !failed.is_empty() {
        journal.set(CREATED_PLANS, json!(failed));
        return Err(errors.join("; "));
    }
    journal.remove(CREATED_PLANS);
    Ok(())
}

// ---------------------------------------------------------------- служби

const SERVICES: &str = r"SYSTEM\CurrentControlSet\Services";

fn read_dword(sys: &dyn Sys, key: &str, name: &str) -> Result<Option<u32>> {
    sys.read_checked(Hive::LocalMachine, key, name)
        .map_err(err)?
        .map(|v| v.as_dword().ok_or_else(|| format!("{key}: {name}")))
        .transpose()
}

fn service_value(sys: &dyn Sys, service: &str, name: &str) -> Option<u32> {
    sys.read(Hive::LocalMachine, &format!(r"{SERVICES}\{service}"), name).and_then(|v| v.as_dword())
}

fn service_start(sys: &dyn Sys, service: &str) -> Option<u32> {
    service_value(sys, service, "Start")
}

/// Служби з переліку, що є в цій Windows (у редакціях N, наприклад, немає WMPNetworkSvc).
fn present_services(list: &[(&'static str, StartMode)], sys: &dyn Sys) -> Vec<&'static str> {
    list.iter().map(|(s, _)| *s).filter(|s| service_start(sys, s).is_some()).collect()
}

fn services_apply(
    t: &Tweak,
    list: &[(&'static str, StartMode)],
    sys: &mut dyn Sys,
    journal: &mut Journal,
) -> Result<()> {
    let mut saved = journal.get(t.id).cloned().unwrap_or_else(|| json!({}));
    let mut present = Vec::new();
    for &(s, _) in list {
        let key = format!(r"{SERVICES}\{s}");
        let Some(start) = read_dword(sys, &key, "Start")? else { continue };
        if !(2..=4).contains(&start) {
            return Err(format!("{s}: Start {start}"));
        }
        present.push(s);
        // Перший запис лишається, поки службу вимкнено. Увімкнену відтоді користувачем зберігаємо наново.
        if saved.get(s).is_none() || start != 4 {
            saved[s] = json!({
                "start": start,
                "delayed": read_dword(sys, &key, "DelayedAutostart")? == Some(1),
            });
        }
    }
    if present.is_empty() {
        return Err(Reason::NotFound.key().into());
    }
    journal.backup(t.id, saved)?;
    let mut errors = Vec::new();
    for s in present {
        match run_ok(sys, "sc", &["config", s, "start=", "disabled"]) {
            Ok(_) => {
                sys.run("sc", &["stop", s]);
            }
            Err(e) => errors.push(format!("{s}: {e}")),
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

fn services_revert(
    t: &Tweak,
    list: &[(&'static str, StartMode)],
    sys: &mut dyn Sys,
    journal: &mut Journal,
) -> Result<()> {
    let saved = journal.get(t.id).cloned().unwrap_or_else(|| json!({}));
    let mut errors = Vec::new();
    for (s, default) in list {
        if (journal.has(t.id) && saved.get(*s).is_none())
            || read_dword(sys, &format!(r"{SERVICES}\{s}"), "Start")?.is_none()
        {
            continue;
        }
        let prev = &saved[*s];
        let mode = match prev.get("start").and_then(Value::as_u64) {
            Some(4) => "disabled", // вимкнули ще до Opti — повертаємо вимкненою
            Some(2) if prev.get("delayed").and_then(Value::as_bool) == Some(true) => "delayed-auto",
            Some(2) => "auto",
            Some(3) => "demand",
            _ => match default {
                StartMode::Auto => "auto",
                StartMode::DelayedAuto => "delayed-auto",
                StartMode::Demand => "demand",
            },
        };
        if let Err(e) = run_ok(sys, "sc", &["config", s, "start=", mode]) {
            errors.push(format!("{s}: {e}"));
            continue;
        }
        if mode == "auto" || mode == "delayed-auto" {
            let (code, out) = sys.run("sc", &["start", s]);
            if code != 0 && code != ALREADY_RUNNING {
                errors.push(format!("{s}: {}", failure("sc", code, &out)));
            }
        }
    }
    if errors.is_empty() {
        journal.remove(t.id);
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

// ---------------------------------------------------------------- гібернація

const POWER_KEY: &str = r"SYSTEM\CurrentControlSet\Control\Power";

fn hibernate_apply(t: &Tweak, sys: &mut dyn Sys, journal: &mut Journal) -> Result<()> {
    let was = read_dword(sys, POWER_KEY, "HibernateEnabled")?;
    if was.is_some_and(|v| v > 1) {
        return Err("HibernateEnabled".into());
    }
    if !journal.has(t.id) || was == Some(1) {
        journal.backup(t.id, json!({ "was": was }))?;
    }
    run_ok(sys, "powercfg", &["/hibernate", "off"]).map(|_| ())
}

// ---------------------------------------------------------------- DirectX

const DX_KEY: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";
const DX_VALUE: &str = "DirectXUserGlobalSettings";

/// «SwapEffectUpgradeEnable=1;AutoHDREnable=1;» → пари в тому ж порядку.
pub fn parse_dx(text: &str) -> Vec<(String, String)> {
    text.split(';')
        .filter_map(|part| part.split_once('='))
        .filter(|(k, _)| !k.trim().is_empty())
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect()
}

pub fn format_dx(pairs: &[(String, String)]) -> String {
    pairs.iter().map(|(k, v)| format!("{k}={v};")).collect()
}

fn dx_read(sys: &dyn Sys) -> Result<Vec<(String, String)>> {
    let Some(value) = sys.read_checked(Hive::CurrentUser, DX_KEY, DX_VALUE).map_err(err)? else {
        return Ok(Vec::new());
    };
    let text = value.as_string().ok_or_else(|| DX_VALUE.to_string())?;
    Ok(parse_dx(&text))
}

/// Змінюється лише свій параметр; інші (Auto HDR, VRR) лишаються.
fn dx_apply(t: &Tweak, setting: &str, sys: &mut dyn Sys, journal: &mut Journal) -> Result<()> {
    let mut pairs = dx_read(sys)?;
    let had = pairs.iter().find(|(k, _)| k == setting).map(|(_, v)| v.clone());
    if !journal.has(t.id) || had.as_deref() != Some("1") {
        journal.backup(t.id, json!({ "had": had.is_some(), "value": had }))?;
    }
    match pairs.iter_mut().find(|(k, _)| k == setting) {
        Some(pair) => pair.1 = "1".into(),
        None => pairs.push((setting.to_string(), "1".into())),
    }
    sys.write(Hive::CurrentUser, DX_KEY, DX_VALUE, &RegValue::sz(&format_dx(&pairs))).map_err(err)
}

fn dx_revert(t: &Tweak, setting: &str, sys: &mut dyn Sys, journal: &mut Journal) -> Result<()> {
    let mut pairs = dx_read(sys)?;
    let saved = journal.get(t.id).cloned().unwrap_or_else(|| json!({ "had": false }));
    let old = saved.get("value").and_then(Value::as_str).filter(|v| *v != "1").map(String::from);
    match (saved.get("had").and_then(Value::as_bool) == Some(true), old) {
        (true, Some(value)) => {
            if let Some(pair) = pairs.iter_mut().find(|(k, _)| k == setting) {
                pair.1 = value;
            }
        }
        _ => pairs.retain(|(k, _)| k != setting),
    }
    if pairs.is_empty() {
        sys.delete(Hive::CurrentUser, DX_KEY, DX_VALUE).map_err(err)?;
    } else {
        sys.write(Hive::CurrentUser, DX_KEY, DX_VALUE, &RegValue::sz(&format_dx(&pairs))).map_err(err)?;
    }
    journal.remove(t.id);
    Ok(())
}

// ---------------------------------------------------------------- класичне меню

const CLASSIC_CLSID: &str = r"Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}";
const CLASSIC_KEY: &str = r"Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}\InprocServer32";

#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;
