//! Вікно «Пристрої» сторінки «Звук»: на яких пристроях стоїть Equalizer APO.
//!
//! Перемикачі лише позначають зміни; «Застосувати» виконує їх у фоновому потоці через
//! помічника з правами (`fxdevices`), а потім стан пристроїв перечитується з реєстру.

use crate::fxdevices::{self, Change, Outcome, Task, ERR_LEGACY, ERR_WRITE};
use crate::models::bind;
use crate::{state, FxDeviceRow, FxPinRow, Sound};
use opti_core::audio::fx::Flow;
use opti_core::i18n;
use opti_core::settings::DeviceSound;
use opti_win::devices::{self, FlowDevice};
use opti_win::{apo, system};
use slint::VecModel;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

#[derive(Default)]
struct Dialog {
    /// Напрямок пристроїв відкритого вікна; `None` — вікно закрите.
    open: Option<Flow>,
    devices: Vec<FlowDevice>,
    /// Позначені пристрої (`guid`): «Застосувати» перемкне їх на протилежний стан.
    marked: BTreeSet<String>,
    busy: bool,
    /// The line under the list.
    status: Option<Note>,
}

/// What the dialog says under the list: kept as data and translated when the window is filled,
/// so it follows a language switch.
enum Note {
    Working,
    /// DeviceSelector is not in the Equalizer APO folder.
    NoSelector,
    /// Unpinning a device failed; the key of the reason.
    Failed(&'static str),
    /// How the last "Apply" went.
    Applied(Outcome),
    /// The same right after Equalizer APO got installed.
    Installed(Outcome),
}

impl Note {
    /// (the text, whether all went well)
    fn text_in(&self, lang: &str, devices: &[FlowDevice]) -> (String, bool) {
        match self {
            Note::Working => (i18n::tl(lang, "fx.working"), true),
            Note::NoSelector => (i18n::tl(lang, "fx.err.selector"), false),
            Note::Failed(key) => (i18n::tl(lang, key), false),
            Note::Applied(outcome) => summary_in(lang, outcome, devices),
            Note::Installed(outcome) => {
                let (text, ok) = summary_in(lang, outcome, devices);
                let done = i18n::tl(lang, "apo.done");
                (if ok { done } else { format!("{done}\n{text}") }, ok)
            }
        }
    }
}

thread_local! {
    static DIALOG: RefCell<Dialog> = RefCell::new(Dialog::default());
    static ROWS: Rc<VecModel<FxDeviceRow>> = Rc::new(VecModel::default());
    static PINS: Rc<VecModel<FxPinRow>> = Rc::new(VecModel::default());
}

fn with<R>(f: impl FnOnce(&mut Dialog) -> R) -> R {
    DIALOG.with(|d| f(&mut d.borrow_mut()))
}

/// Відкриває вікно для пристроїв `flow`; стан пристроїв читається заново.
pub fn open(flow: Flow) {
    with(|d| {
        // Поки зміни виконуються, вікно лише показується знову: список перечитає завершення.
        if !d.busy {
            d.devices = devices::list_flow(flow);
            d.marked.clear();
            d.status = None;
        }
        d.open = Some(flow);
    });
    crate::ui::refresh();
}

/// Opens the output-device window after Equalizer APO got installed: the status says how turning
/// it on for the default device went, and the user can add other devices right there.
pub fn open_installed(outcome: Outcome) {
    open(Flow::Render);
    with(|d| {
        if !d.busy {
            d.status = Some(Note::Installed(outcome));
        }
    });
    crate::ui::refresh();
}

/// Відкриває вікно з уже позначеними пристроями, на яких Windows обходить Equalizer APO:
/// лишається натиснути «Застосувати» (запит UAC — як і для решти змін).
pub fn open_to_fix(flow: Flow) {
    open(flow);
    with(|d| {
        if !d.busy {
            d.marked = bypassed(&d.devices);
        }
    });
    crate::ui::refresh();
}

/// Пристрої (`guid`), на яких Equalizer APO стоїть, але Windows його обходить.
fn bypassed(devices: &[FlowDevice]) -> BTreeSet<String> {
    devices.iter().filter(|device| device.apo && device.effects_off).map(|device| device.guid.clone()).collect()
}

/// Закриває вікно. Поки зміни виконуються, вікно лишається: інакше їхній підсумок нікому показати.
pub fn close() {
    forget();
    crate::ui::refresh();
}

/// Те саме без оновлення сторінки — коли сторінка «Звук» зникає посеред `fill`.
pub fn forget() {
    with(|d| {
        if !d.busy {
            d.open = None;
        }
    });
}

/// Закріплення не знялося: у відкритому вікні про це каже рядок під списком.
pub fn note_failure(outcome: &state::Outcome) {
    if let Err(failure) = outcome {
        with(|d| d.status = Some(Note::Failed(failure.message_key())));
    }
}

/// Позначає пристрій або знімає позначку.
pub fn toggle(guid: &str) {
    with(|d| {
        if d.busy || !d.devices.iter().any(|device| device.guid == guid) {
            return;
        }
        if !d.marked.remove(guid) {
            d.marked.insert(guid.to_string());
        }
        d.status = None;
    });
    crate::ui::refresh();
}

/// Виконує позначені зміни у фоновому потоці (запит UAC, перезапуск аудіослужби — секунди).
pub fn apply() {
    let Some((flow, task)) = with(|d| {
        let flow = d.open?;
        let list = changes(flow, &d.devices, &d.marked);
        if d.busy || list.is_empty() {
            return None;
        }
        d.busy = true;
        d.status = Some(Note::Working);
        Some((flow, Task::Devices(list)))
    }) else {
        return;
    };
    crate::ui::refresh();
    std::thread::spawn(move || {
        let outcome = fxdevices::run(task);
        let devices = devices::list_flow(flow);
        let _ = slint::invoke_from_event_loop(move || {
            let changed = !outcome.done.is_empty();
            with(|d| {
                d.busy = false;
                d.status = Some(Note::Applied(outcome));
                // Стан — заново з реєстру, позначки знято: вікно показує, як є насправді.
                d.devices = devices;
                d.marked.clear();
            });
            // Поки редагують пресет, у конфігу — чернетка: її не затираємо. Конфіг і так
            // перепишеться з новим станом пристроїв, щойно редактор щось увімкне чи закриється.
            if changed && !crate::editor::active() {
                state::app().rewrite_config();
            }
            crate::ui::refresh();
        });
    });
}

/// Відкриває DeviceSelector з теки Equalizer APO (сам попросить права). Немає файлу — про це
/// каже вікно; відмову в запиті UAC — ні: користувач і так знає, що відмовився.
pub fn open_selector() {
    let dir = apo::install_dir().filter(|dir| dir.join("DeviceSelector.exe").is_file());
    match dir {
        Some(dir) => {
            system::open_in(&dir.join("DeviceSelector.exe").to_string_lossy(), &dir.to_string_lossy());
        }
        None => {
            with(|d| d.status = Some(Note::NoSelector));
            crate::ui::refresh();
        }
    }
}

/// Лише для знімків (`OPTI_SCREENSHOT_FX=marked|fix|ok|error`): `marked` — перший пристрій позначено,
/// `fix` — як після «Виправити» на картці мікрофона;
/// `ok`/`error` — підсумок під списком, ніби «Застосувати» вже натиснули (`error` — помилки
/// на перших двох пристроях).
pub fn screenshot_state(kind: &str) {
    with(|d| {
        let Some(first) = d.devices.first() else { return };
        if kind == "marked" {
            d.marked.insert(first.guid.clone());
            return;
        }
        if kind == "fix" {
            d.marked = bypassed(&d.devices);
            return;
        }
        let mut outcome = Outcome::default();
        if kind == "error" {
            outcome.errors = d
                .devices
                .iter()
                .zip([ERR_WRITE, ERR_LEGACY])
                .map(|(dev, key)| (dev.guid.clone(), key.into()))
                .collect();
        }
        d.status = Some(Note::Applied(outcome));
    });
    crate::ui::refresh();
}

/// Ключ заголовка вікна — за напрямком відкритого вікна, а не за вкладкою.
fn title_key(flow: Flow) -> &'static str {
    match flow {
        Flow::Capture => "fx.title.input",
        Flow::Render => "fx.title.output",
    }
}

pub fn fill(sound: &Sound) {
    DIALOG.with(|d| {
        let d = d.borrow();
        sound.set_fx_open(d.open.is_some());
        let Some(flow) = d.open else { return };
        sound.set_fx_title(i18n::t(title_key(flow)).into());
        let rows = rows(&d.devices, &d.marked);
        ROWS.with(|m| bind(m, rows, || sound.get_fx_devices(), |v| sound.set_fx_devices(v)));
        let pins = if flow == Flow::Render { pins() } else { Vec::new() };
        PINS.with(|m| bind(m, pins, || sound.get_fx_pins(), |v| sound.set_fx_pins(v)));
        sound.set_fx_busy(d.busy);
        sound.set_fx_changed(!d.marked.is_empty());
        sound.set_fx_mic_effects(warns_mic_effects(flow, &d.devices, &d.marked));
        let (text, ok) = d.status.as_ref().map(|n| n.text_in(i18n::language(), &d.devices)).unwrap_or_default();
        sound.set_fx_status(text.into());
        sound.set_fx_status_ok(ok);
    });
}

/// Усі закріплені пристрої, зокрема від'єднані: на сторінці видно лише той, що грає.
fn pins() -> Vec<FxPinRow> {
    let app = state::app();
    let devices = app.settings().sound.devices.clone();
    let row = |d: &DeviceSound| FxPinRow {
        id: d.id.as_str().into(),
        name: d.name.as_str().into(),
        preset: app.name_of(&d.preset).into(),
    };
    devices.iter().map(row).collect()
}

/// Рядки списку. Перемикач показує, чи пресети на пристрої діють ([`FlowDevice::works`]):
/// де Windows обходить Equalizer APO, він вимкнений, а під назвою — чому.
fn rows(devices: &[FlowDevice], marked: &BTreeSet<String>) -> Vec<FxDeviceRow> {
    devices
        .iter()
        .map(|device| {
            let changed = marked.contains(&device.guid);
            FxDeviceRow {
                guid: device.guid.as_str().into(),
                name: device.name.as_str().into(),
                on: device.works() != changed,
                changed,
                effects_off: device.apo && device.effects_off,
                partial: device.partial,
            }
        })
        .collect()
}

/// Що змінити: кожен позначений пристрій — на протилежний стан. Увімкнення там, де Windows
/// обходить Equalizer APO, лише знімає її прапорець (див. `fx::install`).
fn changes(flow: Flow, devices: &[FlowDevice], marked: &BTreeSet<String>) -> Vec<Change> {
    devices
        .iter()
        .filter(|device| marked.contains(&device.guid))
        .map(|device| Change { flow, guid: device.guid.clone(), enable: !device.works() })
        .collect()
}

/// Попереджати, що власні ефекти Windows для мікрофона (зокрема шумодав) можуть перестати діяти:
/// у вікні мікрофонів позначено хоч один, на якому Equalizer APO буде ввімкнено. Жива перевірка
/// 17.11.2026: з Equalizer APO шум мікрофона на 10–14 дБ голосніший.
/// Мікрофон, де Equalizer APO вже стоїть і позначений лише щоб зняти прапорець Windows, — не рахується.
fn warns_mic_effects(flow: Flow, devices: &[FlowDevice], marked: &BTreeSet<String>) -> bool {
    flow == Flow::Capture && devices.iter().any(|device| !device.apo && marked.contains(&device.guid))
}

/// Підсумок для вікна: (текст, чи все вдалося). Помилки — кожна окремим рядком, з назвою пристрою;
/// аудіослужбу не перезапущено — окремим рядком наприкінці.
fn summary_in(lang: &str, outcome: &Outcome, devices: &[FlowDevice]) -> (String, bool) {
    if outcome.cancelled {
        return (i18n::tl(lang, "fx.cancelled"), false);
    }
    if outcome.errors.is_empty() && !outcome.restart_failed {
        return (i18n::tl(lang, "fx.done"), true);
    }
    let name = |guid: &str| {
        devices.iter().find(|d| d.guid.eq_ignore_ascii_case(guid)).map_or_else(|| guid.to_string(), |d| d.name.clone())
    };
    let mut lines: Vec<String> =
        outcome.errors.iter().map(|(guid, key)| i18n::tl(lang, key).replace("{name}", &name(guid))).collect();
    if outcome.restart_failed {
        lines.push(i18n::tl(lang, "fx.done.norestart"));
    }
    (lines.join("\n"), false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use opti_core::i18n;

    fn device(guid: &str, name: &str, apo: bool) -> FlowDevice {
        FlowDevice {
            guid: guid.into(),
            name: name.into(),
            flow: Flow::Capture,
            apo,
            partial: false,
            effects_off: false,
            sample_rate: None,
        }
    }

    fn mics() -> Vec<FlowDevice> {
        vec![device("{a}", "Fifine", false), device("{b}", "Гарнітура", true), device("{c}", "Камера", false)]
    }

    #[test]
    fn device_where_windows_bypasses_effects_shows_off_and_is_turned_on() {
        assert_ne!(i18n::t("fx.effects_off"), "fx.effects_off", "немає перекладу");
        // Equalizer APO стоїть, але Windows його обходить: пресети не діють — перемикач вимкнено.
        let bypassed = FlowDevice { effects_off: true, ..device("{d}", "Fifine", true) };
        let list = [bypassed.clone()];
        let unmarked = rows(&list, &BTreeSet::new());
        assert_eq!((unmarked[0].on, unmarked[0].changed, unmarked[0].effects_off), (false, false, true));
        // Позначили — «буде ввімкнено», і «Застосувати» ввімкне (план зніме прапорець).
        let marked: BTreeSet<String> = ["{d}".to_string()].into();
        let marked_rows = rows(&list, &marked);
        assert_eq!((marked_rows[0].on, marked_rows[0].changed), (true, true));
        let got: Vec<(String, bool)> =
            changes(Flow::Capture, &list, &marked).into_iter().map(|c| (c.guid, c.enable)).collect();
        assert_eq!(got, [("{d}".to_string(), true)]);
        // Прапорець на пристрої без Equalizer APO нічого не обходить — підказки немає.
        let plain = FlowDevice { effects_off: true, ..device("{e}", "Камера", false) };
        assert!(!rows(std::slice::from_ref(&plain), &BTreeSet::new())[0].effects_off);
        // «Виправити» з картки мікрофона позначає лише ті, де Windows обходить Equalizer APO.
        let all = [bypassed.clone(), plain, device("{b}", "Гарнітура", true)];
        assert_eq!(super::bypassed(&all), marked);
        // Equalizer APO там уже стоїть: попередження про нове ввімкнення не потрібне.
        assert!(!warns_mic_effects(Flow::Capture, &list, &marked));
    }

    #[test]
    fn title_follows_the_dialog_flow_not_the_tab() {
        // Вікно, відкрите для мікрофонів, лишається вікном мікрофонів і тоді, коли вікно програми
        // перебудували з вкладкою «Вивід».
        assert_eq!(title_key(Flow::Capture), "fx.title.input");
        assert_eq!(title_key(Flow::Render), "fx.title.output");
        for flow in [Flow::Capture, Flow::Render] {
            assert_ne!(i18n::t(title_key(flow)), title_key(flow), "немає перекладу");
        }
    }

    #[test]
    fn marked_devices_flip_their_state() {
        let marked: BTreeSet<String> = ["{b}", "{c}", "{gone}"].into_iter().map(String::from).collect();
        let list = changes(Flow::Capture, &mics(), &marked);
        let got: Vec<(&str, bool, Flow)> = list.iter().map(|c| (c.guid.as_str(), c.enable, c.flow)).collect();
        // Пристрій, якого вже немає в списку, не змінюється.
        assert_eq!(got, [("{b}", false, Flow::Capture), ("{c}", true, Flow::Capture)]);
        assert!(changes(Flow::Capture, &mics(), &BTreeSet::new()).is_empty());
    }

    #[test]
    fn warns_about_windows_effects_only_when_a_mic_is_turned_on() {
        assert_ne!(i18n::t("fx.mic_effects"), "fx.mic_effects", "немає перекладу");
        let set = |guids: &[&str]| -> BTreeSet<String> { guids.iter().map(|g| g.to_string()).collect() };
        // {a} і {c} — без Equalizer APO, {b} — з ним.
        assert!(warns_mic_effects(Flow::Capture, &mics(), &set(&["{a}"])));
        assert!(warns_mic_effects(Flow::Capture, &mics(), &set(&["{b}", "{c}"])));
        // Лише вимкнення, нічого не позначено, зниклий пристрій — не попереджаємо.
        assert!(!warns_mic_effects(Flow::Capture, &mics(), &set(&["{b}"])));
        assert!(!warns_mic_effects(Flow::Capture, &mics(), &set(&[])));
        assert!(!warns_mic_effects(Flow::Capture, &mics(), &set(&["{gone}"])));
        // Пристрої виводу: шумодава Windows там немає.
        assert!(!warns_mic_effects(Flow::Render, &mics(), &set(&["{a}"])));
    }

    /// The dialog stays open (or reopens) after the language was switched: its line follows.
    #[test]
    fn the_note_is_translated_when_shown() {
        let failed = || Outcome { errors: vec![("{b}".into(), ERR_LEGACY.into())], ..Default::default() };
        let error = |lang| i18n::tl(lang, ERR_LEGACY).replace("{name}", "Гарнітура");
        for lang in i18n::LANGUAGES {
            assert_eq!(Note::Working.text_in(lang, &mics()), (i18n::tl(lang, "fx.working"), true));
            assert_eq!(Note::NoSelector.text_in(lang, &mics()), (i18n::tl(lang, "fx.err.selector"), false));
            assert_eq!(Note::Applied(failed()).text_in(lang, &mics()), (error(lang), false));
            // Right after the installation: first that it went well, then what did not.
            let installed = format!("{}\n{}", i18n::tl(lang, "apo.done"), error(lang));
            assert_eq!(Note::Installed(failed()).text_in(lang, &mics()), (installed, false));
            let all_well = Note::Installed(Outcome::default()).text_in(lang, &mics());
            assert_eq!(all_well, (i18n::tl(lang, "apo.done"), true));
        }
        assert_ne!(Note::Working.text_in("uk", &mics()), Note::Working.text_in("en", &mics()));
    }

    #[test]
    fn summary_names_failed_devices_and_says_when_nothing_changed() {
        for key in ["fx.done", "fx.cancelled"] {
            assert_ne!(i18n::t(key), key, "немає перекладу");
        }
        let summary = |outcome: &Outcome, devices: &[FlowDevice]| summary_in("uk", outcome, devices);
        let t = |key| i18n::tl("uk", key);
        let done = Outcome { done: vec!["{a}".into()], restarted: true, ..Default::default() };
        assert_eq!(summary(&done, &mics()), (t("fx.done"), true));

        let cancelled = Outcome { cancelled: true, ..Default::default() };
        assert_eq!(summary(&cancelled, &mics()), (t("fx.cancelled"), false));

        // Помилка називає пристрій; невідомий — його `guid`, щоб було що шукати в DeviceSelector.
        let failed = Outcome {
            done: vec!["{a}".into()],
            errors: vec![("{b}".into(), ERR_LEGACY.into()), ("{x}".into(), ERR_WRITE.into())],
            ..Default::default()
        };
        let (text, ok) = summary(&failed, &mics());
        assert!(!ok);
        assert_eq!(
            text,
            format!("{}\n{}", t(ERR_LEGACY).replace("{name}", "Гарнітура"), t(ERR_WRITE).replace("{name}", "{x}"))
        );
        assert!(!text.contains("fx."), "ключі перекладено: {text}");
    }

    #[test]
    fn summary_says_when_the_audio_service_was_not_restarted() {
        assert_ne!(i18n::t("fx.done.norestart"), "fx.done.norestart", "немає перекладу");
        let summary = |outcome: &Outcome, devices: &[FlowDevice]| summary_in("uk", outcome, devices);
        let t = |key| i18n::tl("uk", key);
        // Справжні пристрої змінено, а Audiosrv не перезапустився — потрібне перезавантаження.
        let stuck = Outcome { done: vec!["{a}".into()], restart_failed: true, ..Default::default() };
        assert_eq!(summary(&stuck, &mics()), (t("fx.done.norestart"), false));
        // Разом з помилками — останнім рядком.
        let both = Outcome { errors: vec![("{b}".into(), ERR_LEGACY.into())], ..stuck };
        let (text, ok) = summary(&both, &mics());
        assert!(!ok && text.ends_with(&format!("\n{}", t("fx.done.norestart"))), "{text}");
        // Пісочниця службу не чіпає — це не збій.
        let sandbox = Outcome { done: vec!["{a}".into()], ..Default::default() };
        assert_eq!(summary(&sandbox, &mics()), (t("fx.done"), true));
    }
}
