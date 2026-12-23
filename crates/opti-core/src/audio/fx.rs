//! Увімкнення й вимкнення Equalizer APO на пристрої: план змін у реєстрі.
//!
//! Повторює `DeviceAPOInfo::install` / `uninstall` з `DeviceSelector` (Equalizer APO 1.4.2)
//! з прапорцями, які там стоять за замовчуванням: Pre-Mix завжди, Post-Mix лише для виводу,
//! оригінальні APO драйвера лишаються «дітьми» Equalizer APO. Тут лише чисті функції:
//! знімок реєстру → список операцій. Читає реєстр і виконує операції `opti-win`.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// CLSID «EqualizerAPO Pre-Mix Class».
pub const PRE_MIX: &str = "{EACD2258-FCAC-4FF4-B36D-419E924A6D79}";
/// CLSID «EqualizerAPO Post-Mix Class».
pub const POST_MIX: &str = "{EC1CC9CE-FAED-4822-828A-82A81A6F018F}";

/// Місця для APO у `FxProperties`: LFX і GFX (старі), SFX, MFX і EFX (Windows 8.1+).
pub const LFX: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},1";
pub const GFX: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},2";
pub const SFX: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},5";
pub const MFX: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},6";
pub const EFX: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},7";
/// Усі п'ять місць у порядку `DeviceSelector` (від нього залежить порядок операцій).
pub const APO_NAMES: [&str; 5] = [LFX, GFX, SFX, MFX, EFX];
/// Багатопотокові SFX / MFX / EFX: лише ознака, що драйвер не обмежився LFX/GFX.
pub const MULTI: [&str; 3] = [
    "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},13",
    "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},14",
    "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},15",
];
/// Режими обробки для SFX / MFX / EFX: без них Windows не завантажує APO в це місце.
pub const MODES: [&str; 3] = [
    "{d3993a3f-99c2-4402-b5ec-a92a0367664b},5",
    "{d3993a3f-99c2-4402-b5ec-a92a0367664b},6",
    "{d3993a3f-99c2-4402-b5ec-a92a0367664b},7",
];
/// Режим «за замовчуванням» — єдиний рядок у `MODES`, коли їх пише Equalizer APO.
pub const DEFAULT_MODE: &str = "{C18E2F7E-933D-4965-B7D1-1EEF228D2AF3}";
/// Прапорець «Вимкнути всі звукові ефекти»: з ним жоден APO не працює.
pub const DISABLE_ENHANCEMENTS: &str = "{1da5d803-d492-4edd-8c23-e0c0ffee7f0e},5";
/// Назва набору ефектів; пишеться лише тоді, коли `FxProperties` створює сам Equalizer APO.
pub const TITLE: &str = "{b725f130-47ef-101a-a5f1-02608c9eebac},10";
/// Значення в `Properties`: Windows 11 об'єднала Bluetooth-пристрій, і EFX на ньому не працює.
pub const COMBINED: &str = "{b3f8fa53-0004-438e-9003-51a46e139bfc},41";
/// Оригінал у `Child APOs`: ключа `FxProperties` не було зовсім.
pub const NO_KEY: &str = "!KEY";
/// Оригінал у `Child APOs`: значення не було (або там уже стояв Equalizer APO).
pub const NO_VALUE: &str = "!VALUE";
/// Формат запису в `Child APOs\{guid}`, який розуміє ця копія алгоритму.
pub const VERSION: &str = "2";

const PRE_MIX_CHILD: &str = "PreMixChild";
const POST_MIX_CHILD: &str = "PostMixChild";
const ALLOW_SILENT: &str = "AllowSilentBufferModification";
const DISABLE_AUTO_ADJUST: &str = "DisableAutomaticAdjustment";
const VERSION_NAME: &str = "Version";

/// Пристрій виводу чи вводу: на вводі є лише Pre-Mix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Flow {
    Render,
    Capture,
}

/// Що зараз у реєстрі пристрою (читає opti-win).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    /// Чи існує ключ `FxProperties`.
    pub fx_exists: bool,
    /// Рядкові значення `FxProperties`; імена в нижньому регістрі.
    pub fx: BTreeMap<String, String>,
    /// Імена всіх значень `FxProperties` будь-якого типу (для «є / немає»); нижній регістр.
    pub fx_names: BTreeSet<String>,
    /// `Properties` має [`COMBINED`].
    pub combined: bool,
    /// `HKLM\SOFTWARE\EqualizerAPO\Child APOs\{guid}`; імена — як у реєстрі.
    pub child: Option<BTreeMap<String, String>>,
    /// Є значення `{guid}` просто в `Child APOs` (старий формат запису).
    pub legacy_child: bool,
    /// [`DISABLE_ENHANCEMENTS`] — ненульове число: у Windows вимкнули «Покращення звуку»
    /// пристрою, і вона обходить усі APO, зокрема Equalizer APO, — пресети не діють.
    pub effects_off: bool,
}

/// Ключ, з яким працює операція.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Key {
    /// `…\MMDevices\Audio\<Render|Capture>\{guid}\FxProperties`.
    Fx,
    /// `HKLM\SOFTWARE\EqualizerAPO\Child APOs\{guid}`.
    Child,
    /// `HKLM\SOFTWARE\EqualizerAPO\Child APOs`.
    ChildRoot,
}

/// Одна зміна в реєстрі.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Op {
    CreateKey(Key),
    SetString {
        key: Key,
        name: String,
        value: String,
    },
    SetMulti {
        key: Key,
        name: String,
        values: Vec<String>,
    },
    /// Лише для значення, яке є: план уже це перевірив.
    DeleteValue {
        key: Key,
        name: String,
    },
    DeleteKey(Key),
    DeleteKeyIfEmpty(Key),
}

/// Чому план не складено.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    AlreadyInstalled,
    Incomplete,
    NotInstalled,
    /// Встановлено старим форматом — це робить лише `DeviceSelector`.
    LegacyInstall,
    /// Запис новішої версії Equalizer APO — не чіпаємо, щоб не зламати.
    NewerVersion,
}

/// Хоч один ефект Equalizer APO є: `DeviceSelector` уміє ставити лише Pre-Mix або лише Post-Mix,
/// і пресети на такому пристрої діють.
pub fn has_apo(s: &Snapshot) -> bool {
    APO_NAMES.iter().any(|name| fx_value(s, name).is_some_and(is_eapo))
}

/// Для виводу потрібна пара. Один Pre-Mix достатній лише для мікрофона.
pub fn installed(flow: Flow, s: &Snapshot) -> bool {
    let has = |name, clsid| fx_value(s, name).is_some_and(|v| v.eq_ignore_ascii_case(clsid));
    let capture = flow == Flow::Capture;
    (has(LFX, PRE_MIX) && (capture || has(GFX, POST_MIX)))
        || (has(SFX, PRE_MIX)
            && fx_has(s, MODES[0])
            && (capture || (has(MFX, POST_MIX) && fx_has(s, MODES[1])) || (has(EFX, POST_MIX) && fx_has(s, MODES[2]))))
}

/// План увімкнення Equalizer APO на пристрої, який його ще не має. Якщо вже має, але Windows
/// його обходить ([`Snapshot::effects_off`]), — лише зняти прапорець.
///
/// Оригінальні APO драйвера записуються в `Child APOs\{guid}`: Equalizer APO викликає їх
/// усередині себе, а вимкнення повертає їх на місце.
pub fn install(flow: Flow, s: &Snapshot) -> Result<Vec<Op>, Refusal> {
    if has_apo(s) {
        // Стоїть, але Windows його обходить: досить зняти прапорець — як і наприкінці плану.
        if s.effects_off {
            return Ok(vec![delete(Key::Fx, DISABLE_ENHANCEMENTS)]);
        }
        if !installed(flow, s) {
            return Err(Refusal::Incomplete);
        }
        return Err(Refusal::AlreadyInstalled);
    }
    if s.legacy_child {
        return Err(Refusal::LegacyInstall);
    }
    if let Some(child) = &s.child {
        format(child)?;
    }
    let mode = mode(s);
    let originals = originals_in_fx(s);
    let render = flow == Flow::Render;

    let mut ops = Vec::new();
    if !s.fx_exists {
        // Права на ключ Opti не змінює: якщо створити не вдасться, виконавець скаже про це.
        // Тому, на відміну від `DeviceSelector`, ключ створюється до запису в `Child APOs`:
        // невдача тут не лишає запису без Equalizer APO. Кінцевий стан той самий.
        ops.push(Op::CreateKey(Key::Fx));
        ops.push(set(Key::Fx, TITLE, "Equalizer APO"));
    }
    ops.push(Op::CreateKey(Key::ChildRoot));
    ops.push(Op::CreateKey(Key::Child));
    for (name, original) in APO_NAMES.iter().zip(originals) {
        ops.push(set(Key::Child, name, original));
    }
    let (pre, post) = wrapped(mode, &originals);
    ops.push(set(Key::Child, PRE_MIX_CHILD, pre));
    ops.push(set(Key::Child, POST_MIX_CHILD, if render { post } else { "" }));
    ops.push(set(Key::Child, ALLOW_SILENT, "false"));
    // Автопідлаштування увімкнене: прапорець «вимкнути» прибираємо, якщо лишився.
    if s.child.as_ref().is_some_and(|child| child_value(child, DISABLE_AUTO_ADJUST).is_some()) {
        ops.push(delete(Key::Child, DISABLE_AUTO_ADJUST));
    }
    ops.push(set(Key::Child, VERSION_NAME, VERSION));

    let delete_present = |ops: &mut Vec<Op>, names: &[&str]| {
        for name in names {
            if fx_has(s, name) {
                ops.push(delete(Key::Fx, name));
            }
        }
    };
    // У SFX / MFX / EFX Windows завантажує APO лише тоді, коли для місця є режим обробки.
    let put = |ops: &mut Vec<Op>, name: &str, clsid: &str, modes: &str| {
        ops.push(set(Key::Fx, name, clsid));
        if !fx_has(s, modes) {
            ops.push(Op::SetMulti { key: Key::Fx, name: modes.to_string(), values: vec![DEFAULT_MODE.to_string()] });
        }
    };
    match mode {
        Mode::LfxGfx => {
            ops.push(set(Key::Fx, LFX, PRE_MIX));
            if render {
                ops.push(set(Key::Fx, GFX, POST_MIX));
            }
            delete_present(&mut ops, &[SFX, MFX, EFX]);
        }
        Mode::SfxMfx | Mode::SfxEfx => {
            delete_present(&mut ops, &[LFX, GFX]);
            put(&mut ops, SFX, PRE_MIX, MODES[0]);
            // Третє місце (EFX чи MFX) лишається драйверу.
            if render && mode == Mode::SfxMfx {
                put(&mut ops, MFX, POST_MIX, MODES[1]);
            } else if render {
                put(&mut ops, EFX, POST_MIX, MODES[2]);
            }
        }
    }
    // Інакше «Вимкнути всі звукові ефекти» вимкнув би й Equalizer APO.
    delete_present(&mut ops, &[DISABLE_ENHANCEMENTS]);
    Ok(ops)
}

/// План вимкнення: повернути драйверу його APO й прибрати запис у `Child APOs`.
///
/// Напрям не потрібен (як і в `DeviceSelector`): усе потрібне записано в `Child APOs`.
///
/// Equalizer APO на пристрої немає, а запис у `Child APOs` лишився (увімкнення зупинилося
/// посередині) — план лише прибирає цей запис, `FxProperties` не чіпає.
pub fn uninstall(_flow: Flow, s: &Snapshot) -> Result<Vec<Op>, Refusal> {
    if !has_apo(s) {
        return match &s.child {
            Some(child) if !s.legacy_child && format(child).is_ok() => {
                Ok(vec![Op::DeleteKey(Key::Child), Op::DeleteKeyIfEmpty(Key::ChildRoot)])
            }
            _ => Err(Refusal::NotInstalled),
        };
    }
    let child = match &s.child {
        Some(child) if !s.legacy_child => child,
        _ => return Err(Refusal::LegacyInstall),
    };
    format(child)?;
    // Оригінал — із запису в `Child APOs`; якщо там його немає — з того, що зараз у ключі.
    let in_fx = originals_in_fx(s);
    let originals: Vec<&str> =
        APO_NAMES.iter().zip(in_fx).map(|(name, fx)| child_value(child, name).unwrap_or(fx)).collect();

    let mut ops = Vec::new();
    if originals[0].eq_ignore_ascii_case(NO_KEY) {
        // Ключа `FxProperties` до Equalizer APO не було.
        ops.push(Op::DeleteKey(Key::Fx));
    } else {
        for (name, original) in APO_NAMES.iter().zip(originals) {
            if is_marker(original) {
                if fx_has(s, name) {
                    ops.push(delete(Key::Fx, name));
                }
            } else if !original.is_empty() || fx_has(s, name) {
                // Порожній рядок теж повертаємо, але зайвого місця з ним не створюємо.
                ops.push(set(Key::Fx, name, original));
            }
        }
    }
    ops.push(Op::DeleteKey(Key::Child));
    ops.push(Op::DeleteKeyIfEmpty(Key::ChildRoot));
    Ok(ops)
}

/// Чи розуміє ця копія алгоритму запис у `Child APOs\{guid}`: `Ok` — лише версія [`VERSION`].
/// Без `Version` це запис версії 1 — старий формат, як і без підключа; номер, менший за 2, — теж.
/// Будь-що інше — новіша версія Equalizer APO.
fn format(child: &BTreeMap<String, String>) -> Result<(), Refusal> {
    match child_value(child, VERSION_NAME) {
        Some(VERSION) => Ok(()),
        None => Err(Refusal::LegacyInstall),
        Some(version) if version.trim().parse::<u32>().is_ok_and(|n| n < 2) => Err(Refusal::LegacyInstall),
        Some(_) => Err(Refusal::NewerVersion),
    }
}

/// Які місця займає Equalizer APO.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    LfxGfx,
    SfxMfx,
    SfxEfx,
}

/// Режим для пристрою без Equalizer APO. LFX + GFX — лише коли драйвер сам обмежився ними
/// (або ключа `FxProperties` немає зовсім: тоді `DeviceSelector` лишає початковий режим).
fn mode(s: &Snapshot) -> Mode {
    if !s.fx_exists {
        return Mode::LfxGfx;
    }
    let has = |name: &&str| fx_has(s, name);
    let old = [LFX, GFX].iter().any(has);
    let newer = [SFX, MFX, EFX].iter().chain(MULTI.iter()).any(has);
    if old && !newer {
        Mode::LfxGfx
    } else if s.combined {
        Mode::SfxMfx
    } else {
        Mode::SfxEfx
    }
}

/// Оригінали п'яти місць за тим, що зараз у `FxProperties`: ключа немає — [`NO_KEY`];
/// значення немає або там Equalizer APO — [`NO_VALUE`].
fn originals_in_fx(s: &Snapshot) -> [&str; 5] {
    APO_NAMES.map(|name| {
        if !s.fx_exists {
            return NO_KEY;
        }
        match fx_value(s, name) {
            Some(value) if !is_eapo(value) => value,
            _ => NO_VALUE,
        }
    })
}

/// Які APO драйвера Equalizer APO викликає всередині себе: (Pre-Mix, Post-Mix).
/// Якщо обидва «свої» місця режиму порожні — береться пара сусідніх місць.
fn wrapped<'a>(mode: Mode, originals: &[&'a str; 5]) -> (&'a str, &'a str) {
    let [l, g, s, m, e] = [0, 1, 2, 3, 4];
    let (own, other) = match mode {
        Mode::LfxGfx => ((l, g), (s, m)),
        Mode::SfxMfx => ((s, m), (l, g)),
        Mode::SfxEfx => ((s, e), (l, g)),
    };
    let no_value = |i: usize| originals[i].eq_ignore_ascii_case(NO_VALUE);
    let (pre, post) = if no_value(own.0) && no_value(own.1) { other } else { own };
    let real = |i: usize| {
        if is_marker(originals[i]) {
            ""
        } else {
            originals[i]
        }
    };
    (real(pre), real(post))
}

fn is_eapo(value: &str) -> bool {
    value.eq_ignore_ascii_case(PRE_MIX) || value.eq_ignore_ascii_case(POST_MIX)
}

/// `!KEY` чи `!VALUE`: «тут нічого не було».
fn is_marker(value: &str) -> bool {
    value.eq_ignore_ascii_case(NO_KEY) || value.eq_ignore_ascii_case(NO_VALUE)
}

fn fx_value<'a>(s: &'a Snapshot, name: &str) -> Option<&'a str> {
    s.fx.get(&name.to_ascii_lowercase()).map(String::as_str)
}

fn fx_has(s: &Snapshot, name: &str) -> bool {
    s.fx_names.contains(&name.to_ascii_lowercase())
}

/// Значення з `Child APOs\{guid}`: імена там у тому регістрі, як їх записали.
fn child_value<'a>(child: &'a BTreeMap<String, String>, name: &str) -> Option<&'a str> {
    child.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
}

fn set(key: Key, name: &str, value: &str) -> Op {
    Op::SetString { key, name: name.to_string(), value: value.to_string() }
}

fn delete(key: Key, name: &str) -> Op {
    Op::DeleteValue { key, name: name.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NV_SFX: &str = "{C9453E73-8C5C-4463-9984-AF8BAB2F5447}";
    const NV_MFX: &str = "{13AB3EBD-137E-4903-9D89-60BE8277FD17}";
    const OLD_LFX: &str = "{62DC1A93-AE24-464C-A43E-452F824C4250}";
    const OLD_GFX: &str = "{637C490D-EEE3-4C0A-973F-371958802DA2}";

    /// Знімок з наявним `FxProperties`: рядкові значення плюс імена значень інших типів.
    fn snap(values: &[(&str, &str)], other_names: &[&str]) -> Snapshot {
        let mut s = Snapshot { fx_exists: true, ..Snapshot::default() };
        for (name, value) in values {
            s.fx.insert(name.to_ascii_lowercase(), value.to_string());
            s.fx_names.insert(name.to_ascii_lowercase());
        }
        for name in other_names {
            s.fx_names.insert(name.to_ascii_lowercase());
        }
        s
    }

    fn child(pairs: &[(&str, &str)]) -> Option<BTreeMap<String, String>> {
        Some(pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect())
    }

    /// Динаміки цього ПК `{2671aa9f-…}`, увімкнені через `DeviceSelector`.
    fn this_pc_speakers() -> Snapshot {
        let mut s = snap(
            &[
                (SFX, PRE_MIX),
                (EFX, POST_MIX),
                ("{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},3", "{5860E1C5-F95C-4a7a-8EC8-8AEF24F379A1}"),
                ("{e4870e26-3cc5-4cd2-ba46-ca0a9a70ed04},0", "Speakers"),
            ],
            &[MODES[0], MODES[1], MODES[2], "{1b5c2483-0839-4523-ba87-95f89d27bd8c},3"],
        );
        s.child = child(&[
            (LFX, NO_VALUE),
            (GFX, NO_VALUE),
            (SFX, NO_VALUE),
            (MFX, NO_VALUE),
            (EFX, NO_VALUE),
            ("PreMixChild", ""),
            ("PostMixChild", ""),
            ("AllowSilentBufferModification", "false"),
            ("Version", "2"),
        ]);
        s
    }

    /// Мікрофон цього ПК: ключ є, жодного APO й режимів.
    fn this_pc_microphone() -> Snapshot {
        snap(&[("{e4870e26-3cc5-4cd2-ba46-ca0a9a70ed04},0", "Microphone")], &[])
    }

    /// Вивід NVIDIA як у `backup_NVIDIA…reg`: SFX і MFX драйвера, EFX немає.
    fn nvidia_output() -> Snapshot {
        snap(&[(SFX, NV_SFX), (MFX, NV_MFX)], &[])
    }

    fn lfx_gfx_driver() -> Snapshot {
        snap(&[(LFX, OLD_LFX), (GFX, OLD_GFX)], &[])
    }

    fn combined_bluetooth() -> Snapshot {
        let mut s = snap(&[], &[]);
        s.combined = true;
        s
    }

    fn multi(name: &str) -> Op {
        Op::SetMulti { key: Key::Fx, name: name.to_string(), values: vec![DEFAULT_MODE.to_string()] }
    }

    /// Чи пише план у `FxProperties` значення `name` (будь-яке).
    fn touches_fx(ops: &[Op], name: &str) -> bool {
        ops.iter().any(|op| match op {
            Op::SetString { key: Key::Fx, name: n, .. }
            | Op::SetMulti { key: Key::Fx, name: n, .. }
            | Op::DeleteValue { key: Key::Fx, name: n } => n == name,
            _ => false,
        })
    }

    /// Модель реєстру: виконати операції над знімком.
    fn apply(s: &mut Snapshot, ops: &[Op]) {
        for op in ops {
            match op {
                Op::CreateKey(Key::Fx) => s.fx_exists = true,
                Op::CreateKey(Key::Child) => {
                    s.child.get_or_insert_with(BTreeMap::new);
                }
                Op::SetString { key: Key::Fx, name, value } => {
                    assert!(s.fx_exists, "запис у ключ, якого немає");
                    s.fx.insert(name.to_ascii_lowercase(), value.clone());
                    s.fx_names.insert(name.to_ascii_lowercase());
                }
                Op::SetMulti { key: Key::Fx, name, .. } => {
                    assert!(s.fx_exists, "запис у ключ, якого немає");
                    s.fx.remove(&name.to_ascii_lowercase());
                    s.fx_names.insert(name.to_ascii_lowercase());
                }
                Op::SetString { key: Key::Child, name, value } => {
                    let child = s.child.as_mut().expect("Child APOs\\{guid} не створено");
                    child.retain(|k, _| !k.eq_ignore_ascii_case(name));
                    child.insert(name.clone(), value.clone());
                }
                Op::DeleteValue { key: Key::Fx, name } => {
                    let lower = name.to_ascii_lowercase();
                    assert!(s.fx_names.remove(&lower), "видалення значення, якого немає");
                    s.fx.remove(&lower);
                }
                Op::DeleteValue { key: Key::Child, name } => {
                    let child = s.child.as_mut().expect("запис у Child APOs");
                    let before = child.len();
                    child.retain(|k, _| !k.eq_ignore_ascii_case(name));
                    assert_ne!(before, child.len(), "видалення значення, якого немає");
                }
                Op::DeleteKey(Key::Fx) => {
                    s.fx_exists = false;
                    s.fx.clear();
                    s.fx_names.clear();
                }
                Op::DeleteKey(Key::Child) => s.child = None,
                Op::CreateKey(Key::ChildRoot) | Op::DeleteKeyIfEmpty(Key::ChildRoot) => {}
                other => panic!("неочікувана операція {other:?}"),
            }
        }
    }

    #[test]
    fn this_pc_speakers_are_installed_as_sfx_efx() {
        let s = this_pc_speakers();
        assert!(installed(Flow::Render, &s));
        assert_eq!(install(Flow::Render, &s), Err(Refusal::AlreadyInstalled));
    }

    #[test]
    fn uninstalling_this_pc_speakers_removes_only_eapo_values() {
        let ops = uninstall(Flow::Render, &this_pc_speakers()).expect("план вимкнення");
        assert_eq!(
            ops,
            vec![
                delete(Key::Fx, SFX),
                delete(Key::Fx, EFX),
                Op::DeleteKey(Key::Child),
                Op::DeleteKeyIfEmpty(Key::ChildRoot),
            ]
        );
    }

    #[test]
    fn microphone_without_values_installs_sfx_only() {
        let s = this_pc_microphone();
        assert!(!installed(Flow::Capture, &s));
        let ops = install(Flow::Capture, &s).expect("план увімкнення");
        assert_eq!(
            ops,
            vec![
                Op::CreateKey(Key::ChildRoot),
                Op::CreateKey(Key::Child),
                set(Key::Child, LFX, NO_VALUE),
                set(Key::Child, GFX, NO_VALUE),
                set(Key::Child, SFX, NO_VALUE),
                set(Key::Child, MFX, NO_VALUE),
                set(Key::Child, EFX, NO_VALUE),
                set(Key::Child, "PreMixChild", ""),
                set(Key::Child, "PostMixChild", ""),
                set(Key::Child, "AllowSilentBufferModification", "false"),
                set(Key::Child, "Version", "2"),
                set(Key::Fx, SFX, PRE_MIX),
                multi(MODES[0]),
            ]
        );
        for name in [LFX, GFX, MFX, EFX, MODES[1], MODES[2]] {
            assert!(!touches_fx(&ops, name), "{name}");
        }
    }

    #[test]
    fn driver_apos_are_kept_as_children() {
        let ops = install(Flow::Render, &nvidia_output()).expect("план увімкнення");
        assert!(ops.contains(&set(Key::Child, SFX, NV_SFX)));
        assert!(ops.contains(&set(Key::Child, MFX, NV_MFX)));
        assert!(ops.contains(&set(Key::Child, EFX, NO_VALUE)));
        assert!(ops.contains(&set(Key::Child, "PreMixChild", NV_SFX)));
        assert!(ops.contains(&set(Key::Child, "PostMixChild", "")));
        // Режим SFX + EFX: MFX драйвера лишається на своєму місці.
        assert!(ops.contains(&set(Key::Fx, SFX, PRE_MIX)));
        assert!(ops.contains(&set(Key::Fx, EFX, POST_MIX)));
        assert!(ops.contains(&multi(MODES[0])));
        assert!(ops.contains(&multi(MODES[2])));
        for name in [MFX, MODES[1], LFX, GFX] {
            assert!(!touches_fx(&ops, name), "{name}");
        }
    }

    #[test]
    fn lfx_gfx_only_driver_stays_lfx_gfx() {
        let ops = install(Flow::Render, &lfx_gfx_driver()).expect("план увімкнення");
        assert!(ops.contains(&set(Key::Fx, LFX, PRE_MIX)));
        assert!(ops.contains(&set(Key::Fx, GFX, POST_MIX)));
        assert!(ops.contains(&set(Key::Child, "PreMixChild", OLD_LFX)));
        assert!(ops.contains(&set(Key::Child, "PostMixChild", OLD_GFX)));
        for name in [SFX, MFX, EFX, MODES[0], MODES[1], MODES[2]] {
            assert!(!touches_fx(&ops, name), "{name}");
        }
    }

    #[test]
    fn combined_bluetooth_device_uses_mfx() {
        let ops = install(Flow::Render, &combined_bluetooth()).expect("план увімкнення");
        assert!(ops.contains(&set(Key::Fx, SFX, PRE_MIX)));
        assert!(ops.contains(&set(Key::Fx, MFX, POST_MIX)));
        assert!(ops.contains(&multi(MODES[0])));
        assert!(ops.contains(&multi(MODES[1])));
        for name in [EFX, MODES[2], LFX, GFX] {
            assert!(!touches_fx(&ops, name), "{name}");
        }
    }

    #[test]
    fn missing_fx_key_is_created_and_removed_on_uninstall() {
        // Без `FxProperties` `DeviceSelector` лишає початковий режим LFX + GFX.
        let mut s = Snapshot::default();
        let ops = install(Flow::Render, &s).expect("план увімкнення");
        assert_eq!(
            ops,
            vec![
                // Спершу ключ `FxProperties`: не вдалося створити — `Child APOs` ще не зачеплено.
                Op::CreateKey(Key::Fx),
                set(Key::Fx, TITLE, "Equalizer APO"),
                Op::CreateKey(Key::ChildRoot),
                Op::CreateKey(Key::Child),
                set(Key::Child, LFX, NO_KEY),
                set(Key::Child, GFX, NO_KEY),
                set(Key::Child, SFX, NO_KEY),
                set(Key::Child, MFX, NO_KEY),
                set(Key::Child, EFX, NO_KEY),
                set(Key::Child, "PreMixChild", ""),
                set(Key::Child, "PostMixChild", ""),
                set(Key::Child, "AllowSilentBufferModification", "false"),
                set(Key::Child, "Version", "2"),
                set(Key::Fx, LFX, PRE_MIX),
                set(Key::Fx, GFX, POST_MIX),
            ]
        );
        apply(&mut s, &ops);
        assert!(installed(Flow::Render, &s));
        assert_eq!(
            uninstall(Flow::Render, &s).expect("план увімкнення"),
            vec![Op::DeleteKey(Key::Fx), Op::DeleteKey(Key::Child), Op::DeleteKeyIfEmpty(Key::ChildRoot),]
        );
    }

    #[test]
    fn old_install_format_is_refused() {
        let mut legacy = this_pc_speakers();
        legacy.child = None;
        legacy.legacy_child = true;
        assert_eq!(uninstall(Flow::Render, &legacy), Err(Refusal::LegacyInstall));

        let mut newer = this_pc_speakers();
        newer.child.as_mut().expect("запис у Child APOs").insert("Version".to_string(), "3".to_string());
        assert_eq!(uninstall(Flow::Render, &newer), Err(Refusal::NewerVersion));

        // Без `Version` це запис версії 1 — теж старий формат.
        let mut v1 = this_pc_speakers();
        v1.child.as_mut().expect("запис у Child APOs").remove("Version");
        assert_eq!(uninstall(Flow::Render, &v1), Err(Refusal::LegacyInstall));

        // Номер версії, менший за 2, — теж старий формат, а не новіший.
        for old in ["0", "1"] {
            let mut s = this_pc_speakers();
            s.child.as_mut().expect("запис у Child APOs").insert("Version".to_string(), old.to_string());
            assert_eq!(uninstall(Flow::Render, &s), Err(Refusal::LegacyInstall), "{old}");
        }
        let mut garbage = this_pc_speakers();
        garbage.child.as_mut().expect("запис у Child APOs").insert("Version".to_string(), "x".to_string());
        assert_eq!(uninstall(Flow::Render, &garbage), Err(Refusal::NewerVersion));

        assert_eq!(uninstall(Flow::Render, &this_pc_microphone()), Err(Refusal::NotInstalled));
    }

    #[test]
    fn only_v2_orphans_can_be_reused_or_removed() {
        let mut s = this_pc_microphone();
        s.legacy_child = true;
        assert_eq!(install(Flow::Capture, &s), Err(Refusal::LegacyInstall));
        s.legacy_child = false;
        for version in ["", "1", "2", "3"] {
            s.child = if version.is_empty() { child(&[]) } else { child(&[("Version", version)]) };
            assert_eq!(install(Flow::Capture, &s).is_ok(), version == "2", "{version}");
            assert_eq!(uninstall(Flow::Capture, &s).is_ok(), version == "2", "{version}");
        }
    }

    #[test]
    fn pre_mix_alone_is_only_complete_for_capture() {
        let s = snap(&[(SFX, PRE_MIX)], &[MODES[0]]);
        assert_eq!(install(Flow::Render, &s), Err(Refusal::Incomplete));
        assert_eq!(install(Flow::Capture, &s), Err(Refusal::AlreadyInstalled));
        // Але Equalizer APO там є, і обхід Windows знімається, як і на повному.
        assert!(has_apo(&s) && !installed(Flow::Render, &s));
        let bypassed = Snapshot { effects_off: true, ..s };
        assert_eq!(install(Flow::Render, &bypassed), Ok(vec![delete(Key::Fx, DISABLE_ENHANCEMENTS)]));
    }

    #[test]
    fn orphan_child_record_is_removed_without_touching_fx() {
        // Увімкнення зупинилося після запису в `Child APOs`: Equalizer APO в `FxProperties` немає.
        let mut orphan = this_pc_microphone();
        let mut ops = install(Flow::Capture, &orphan).expect("план увімкнення");
        ops.retain(|op| !matches!(op, Op::SetString { key: Key::Fx, .. } | Op::SetMulti { key: Key::Fx, .. }));
        apply(&mut orphan, &ops);
        assert!(!installed(Flow::Capture, &orphan));
        assert!(orphan.child.is_some());

        let ops = uninstall(Flow::Capture, &orphan).expect("план прибирання");
        assert_eq!(ops, vec![Op::DeleteKey(Key::Child), Op::DeleteKeyIfEmpty(Key::ChildRoot)]);
        let before = orphan.clone();
        apply(&mut orphan, &ops);
        assert_eq!(orphan.child, None);
        assert_eq!((&orphan.fx, &orphan.fx_names), (&before.fx, &before.fx_names), "FxProperties не зачеплено");

        // Запис старого формату чи новішої версії не прибираємо; без запису — нічого робити.
        let mut legacy = before.clone();
        legacy.legacy_child = true;
        let mut newer = before.clone();
        newer.child.as_mut().expect("запис").insert("Version".to_string(), "3".to_string());
        for s in [legacy, newer, this_pc_microphone()] {
            assert_eq!(uninstall(Flow::Capture, &s), Err(Refusal::NotInstalled), "{s:?}");
        }
    }

    #[test]
    fn guids_and_names_compare_case_insensitively() {
        let mut s = snap(&[(SFX, &PRE_MIX.to_ascii_lowercase()), (EFX, POST_MIX)], &[MODES[0], MODES[2]]);
        s.child = child(&[
            ("{D04E05A6-594B-4FB6-A80D-01AF5EED7D1D},5", "{AAAAAAAA-0000-0000-0000-000000000000}"),
            ("version", "2"),
            ("disableautomaticadjustment", "true"),
        ]);
        assert!(installed(Flow::Render, &s));
        assert_eq!(install(Flow::Render, &s), Err(Refusal::AlreadyInstalled));
        // Оригінал SFX береться з запису, хоч ім'я там великими літерами.
        let ops = uninstall(Flow::Render, &s).expect("план увімкнення");
        assert_eq!(ops[0], set(Key::Fx, SFX, "{AAAAAAAA-0000-0000-0000-000000000000}"));

        let mut fresh = this_pc_microphone();
        fresh.child = child(&[("disableautomaticadjustment", "true"), ("version", "2")]);
        let ops = install(Flow::Capture, &fresh).expect("план увімкнення");
        assert!(ops.contains(&delete(Key::Child, "DisableAutomaticAdjustment")));
    }

    #[test]
    fn install_removes_disable_enhancements_and_foreign_lfx_gfx() {
        let s = snap(&[(LFX, OLD_LFX), (SFX, NV_SFX)], &[DISABLE_ENHANCEMENTS]);
        let ops = install(Flow::Render, &s).expect("план увімкнення");
        assert!(ops.contains(&delete(Key::Fx, LFX)));
        assert_eq!(ops.last(), Some(&delete(Key::Fx, DISABLE_ENHANCEMENTS)));
    }

    #[test]
    fn install_where_windows_bypasses_effects_only_clears_the_flag() {
        // Equalizer APO стоїть, але в Windows вимкнули «Покращення звуку» — пресети не діють.
        let mut s = this_pc_speakers();
        s.fx_names.insert(DISABLE_ENHANCEMENTS.to_ascii_lowercase());
        s.effects_off = true;
        assert_eq!(install(Flow::Render, &s), Ok(vec![delete(Key::Fx, DISABLE_ENHANCEMENTS)]));
        // Прапорець є, але нульовий — Windows нічого не обходить: уже ввімкнено.
        s.effects_off = false;
        assert_eq!(install(Flow::Render, &s), Err(Refusal::AlreadyInstalled));
    }

    #[test]
    fn an_empty_driver_slot_is_put_back() {
        let before = snap(&[(LFX, "")], &[]);
        let mut s = before.clone();
        let ops = install(Flow::Render, &s).expect("план увімкнення");
        apply(&mut s, &ops);
        assert!(installed(Flow::Render, &s));
        let ops = uninstall(Flow::Render, &s).expect("план вимкнення");
        apply(&mut s, &ops);
        assert_eq!(s, before);
        // Місця, якого зараз немає, не створюємо.
        let mut s = this_pc_speakers();
        s.child.as_mut().expect("запис").insert(LFX.to_string(), String::new());
        assert!(!touches_fx(&uninstall(Flow::Render, &s).expect("план вимкнення"), LFX));
    }

    #[test]
    fn install_then_uninstall_round_trip() {
        let cases = [
            (Flow::Capture, this_pc_microphone(), vec![MODES[0]]),
            (Flow::Render, nvidia_output(), vec![MODES[0], MODES[2]]),
            (Flow::Render, lfx_gfx_driver(), vec![]),
            (Flow::Render, combined_bluetooth(), vec![MODES[0], MODES[1]]),
            (Flow::Render, Snapshot::default(), vec![]),
        ];
        for (flow, before, modes_left) in cases {
            let mut s = before.clone();
            let ops = install(flow, &s).expect("план увімкнення");
            apply(&mut s, &ops);
            assert!(installed(flow, &s), "{before:?}");
            assert_eq!(s.child.as_ref().expect("запис у Child APOs")["Version"], VERSION);

            let ops = uninstall(flow, &s).expect("план увімкнення");
            apply(&mut s, &ops);
            assert!(!installed(flow, &s));
            assert_eq!(s.child, before.child);
            assert_eq!(s.fx_exists, before.fx_exists);
            assert_eq!(s.fx, before.fx);
            // Як і `DeviceSelector`, вимкнення лишає додані режими обробки. `TITLE` пишеться
            // лише в новий ключ `FxProperties`, а той вимкнення видаляє цілком — тож не лишається.
            let mut expected = before.fx_names.clone();
            expected.extend(modes_left.iter().map(|m| m.to_ascii_lowercase()));
            assert_eq!(s.fx_names, expected, "{before:?}");
            assert!(!s.fx_names.contains(&TITLE.to_ascii_lowercase()));
        }
    }
}
