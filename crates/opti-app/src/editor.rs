//! Редактор пресетів, імпорт/експорт і зміна гарячих клавіш. Живе в потоці інтерфейсу.
//!
//! Під час редагування чернетка звучить одразу (після кожного відпускання точки чи
//! натискання кнопки), а «Скасувати» повертає те, що грало до редагування.

use crate::state::{self, Action, Outcome, Preview};
use crate::{curve, HandleRow, MainWindow, Sound};
use opti_core::audio::control::{MicMove, Target};
use opti_core::audio::fx::Flow;
use opti_core::audio::library::{self, Category};
use opti_core::audio::{apo as apo_format, edit, Filter, Preset, FLAT};
use opti_core::i18n;
use opti_win::dialogs;
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

struct Draft {
    preset: Preset,
    selected: usize,
    /// Пресета ще немає в бібліотеці (новий, копія чи імпорт).
    is_new: bool,
    /// Що грало до редагування на вкладці чернетки; `None` — Opti конфігом не керував.
    restore: Option<String>,
    target: Target,
    /// Чернетку вже вмикали — при скасуванні треба повернути звук. Ставить потік проб, тож читати
    /// після `App::stop_previews`: доти проба ще може писатися.
    previewed: Arc<AtomicBool>,
    /// Вкладка, де почали редагування: туди чернетка звучить, туди повертається звук і там
    /// вмикається збережений пресет (`Flow::Capture` — мікрофон).
    flow: Flow,
}

thread_local! {
    static DRAFT: RefCell<Option<Draft>> = const { RefCell::new(None) };
    /// Точка під коліщатком і прокрутка, якої ще не вистачило на крок.
    static WHEEL: Cell<(i32, f32)> = const { Cell::new((0, 0.0)) };
    static HANDLES: Rc<VecModel<HandleRow>> = Rc::new(VecModel::default());
}

pub fn active() -> bool {
    DRAFT.with(|d| d.borrow().is_some())
}

/// Що грало на мікрофоні до редагування — поки редагують чернетку, почату на «Ввід»
/// (`Some(None)` — Opti тоді конфігом не керувала). `None` — такої чернетки немає.
/// У конфігу на цей час може бути чернетка, якої ще немає в бібліотеці.
pub fn mic_before() -> Option<Option<String>> {
    DRAFT.with(|d| d.borrow().as_ref().filter(|d| d.flow == Flow::Capture).map(|d| d.restore.clone()))
}

fn with_draft<R>(f: impl FnOnce(&mut Draft) -> R) -> Option<R> {
    DRAFT.with(|d| d.borrow_mut().as_mut().map(f))
}

/// Що повертати після редагування на вкладці `flow`.
fn current_active(flow: Flow) -> (Target, Option<String>) {
    let app = state::app();
    match flow {
        // Що грає на цілі (закріплений пристрій чи загальний пресет).
        Flow::Render => {
            let view = app.sound_view();
            (view.target, view.preset)
        }
        // Пресет мікрофона. Поки Opti не керувала конфігом, повертати треба конфіг користувача.
        Flow::Capture => {
            (Target::General, app.engine().and_then(|e| e.current()).map(|_| app.settings().sound.mic.preset.clone()))
        }
    }
}

// ---------------------------------------------------------------- початок і кінець

/// Починає редагування: власний пресет — як є, вбудований — як копію, «Рівний» — як новий.
pub fn start(id: &str) {
    let app = state::app();
    let Some(source) = app.preset(id) else { return };
    if source.id == FLAT {
        return start_new();
    }
    let draft = if source.builtin {
        Preset {
            id: app.new_custom_id(),
            category: Category::Custom,
            name: Some(format!("{} — {}", app.preset_name(&source), i18n::t("edit.copy"))),
            desc: None,
            gain: source.gain,
            builtin: false,
            file: None,
            filters: source.filters.clone(),
        }
    } else {
        source.clone()
    };
    begin(draft, source.builtin);
}

/// Новий пресет із 10 смуг на нулі.
pub fn start_new() {
    let app = state::app();
    let id = app.new_custom_id();
    let number = id.trim_start_matches("custom_").to_string();
    let draft = Preset {
        id,
        category: Category::Custom,
        name: Some(format!("{} {number}", i18n::t("edit.new_name"))),
        desc: None,
        gain: 0.0,
        builtin: false,
        file: None,
        filters: edit::graphic_eq(),
    };
    begin(draft, true);
}

fn begin(preset: Preset, is_new: bool) {
    let flow = if crate::ui::input_tab() { Flow::Capture } else { Flow::Render };
    // На «Ввід» чернетка звучить на мікрофоні — лише в конфігу Opti (див. `ui::mic_allowed`).
    if flow == Flow::Capture && !crate::ui::mic_allowed() {
        return;
    }
    crate::ui::clear_status();
    let (target, restore) = current_active(flow);
    DRAFT.with(|d| {
        *d.borrow_mut() = Some(Draft { preset, selected: 0, is_new, restore, target, previewed: Arc::default(), flow })
    });
    crate::ui::refresh();
}

/// Як повернути звук після редагування.
#[derive(Debug, PartialEq)]
enum Back {
    Output(Action),
    Mic(MicMove),
    Nothing,
}

/// Що зробити, щоб повернути звук на вкладці `flow`: `restore` — що грало до редагування
/// (`None` — Opti конфігом не керувала), `skip` — пресет, який уже прибрали.
fn back_move(
    flow: Flow,
    target: &Target,
    restore: Option<String>,
    skip: Option<&str>,
    exists: impl Fn(&str) -> bool,
) -> Back {
    match restore {
        Some(id) if Some(id.as_str()) != skip && exists(&id) => match flow {
            Flow::Capture => Back::Mic(MicMove::Apply(id)),
            Flow::Render => Back::Output(Action::ApplyTo(target.clone(), id)),
        },
        Some(_) => Back::Nothing,
        None => Back::Output(Action::Detach),
    }
}

/// Вмикає пресет (чи повертає конфіг користувача) на вкладці кроку. Підказка в треї — лише про вивід.
fn play(back: Back) -> Outcome {
    let app = state::app();
    match back {
        Back::Output(action) => {
            let outcome = app.perform(action);
            app.announce(&outcome, false);
            outcome
        }
        Back::Mic(action) => app.perform_mic(action),
        Back::Nothing => Ok(None),
    }
}

/// Показує під кривою, чому звук не ввімкнено.
fn report(outcome: &Outcome) {
    if let Err(failure) = outcome {
        crate::ui::set_status(failure.message_key(), false);
    }
}

/// Повертає звук, який грав до чернетки, якщо вона ще грає. Коли прочитати конфіг не вдалося й цього
/// не видно, повертає те, що грало до редагування, на вкладці чернетки.
fn restore_sound(draft: &Draft, skip: Option<&str>) {
    let app = state::app();
    if !app.engine().is_some_and(|engine| engine.draft().is_err()) {
        let undone = app.undo_draft().map(|_| app.sound_view().preset);
        app.announce(&undone, false);
        return report(&undone);
    }
    report(&play(back_move(draft.flow, &draft.target, draft.restore.clone(), skip, |id| app.preset(id).is_some())));
}

pub fn cancel() {
    let Some(draft) = DRAFT.with(|d| d.borrow_mut().take()) else { return };
    crate::ui::clear_status();
    std::mem::drop(state::app().stop_previews());
    if draft.previewed.load(Ordering::SeqCst) {
        restore_sound(&draft, None);
    }
    crate::ui::refresh();
}

pub fn save(name: &str) {
    let app = state::app();
    let Some((mut preset, flow, target, is_new)) =
        with_draft(|d| (d.preset.clone(), d.flow, d.target.clone(), d.is_new))
    else {
        return;
    };
    let name = name.trim();
    preset.name = Some(if name.is_empty() { app.preset_name(&preset) } else { name.to_string() });
    if let Err(failure) = app.save_preset(preset.clone(), flow == Flow::Render, is_new) {
        crate::ui::set_status(failure.message_key(), false);
        return;
    }
    DRAFT.with(|d| d.borrow_mut().take());
    // Збережений пресет одразу грає там, де його редагували: заради цього його й редагували.
    let outcome = play(back_move(flow, &target, Some(preset.id.clone()), None, |_| true));
    crate::ui::view(&preset.id);
    // Збережено, але не ввімкнено — кажемо чому, а не «Збережено».
    match &outcome {
        Ok(_) => crate::ui::set_status("edit.saved", true),
        Err(_) => report(&outcome),
    }
}

pub fn delete() {
    let Some((id, is_new)) = with_draft(|d| (d.preset.id.clone(), d.is_new)) else { return };
    std::mem::drop(state::app().stop_previews());
    if !is_new {
        // Файл лишився — редактор теж: чернетка ще грає, і звук поверне «Скасувати».
        if let Err(failure) = state::app().delete_preset(&id) {
            crate::ui::set_status(failure.message_key(), false);
            return;
        }
    }
    let Some(draft) = DRAFT.with(|d| d.borrow_mut().take()) else { return };
    if draft.previewed.load(Ordering::SeqCst) {
        restore_sound(&draft, Some(&draft.preset.id));
    }
    crate::ui::refresh();
}

// ---------------------------------------------------------------- зміни чернетки

/// Вмикає чернетку, щоб її було чути. Без Equalizer APO просто нічого не звучить.
fn preview() {
    with_draft(|d| {
        let (preset, target) = (d.preset.clone(), d.target.clone());
        state::app().preview(Preview { preset, flow: d.flow, target, heard: d.previewed.clone() });
    });
}

/// Змінює вибраний фільтр і оновлює вікно. `audible` — одразу ввімкнути чернетку.
fn change_selected(audible: bool, f: impl FnOnce(Filter) -> Filter) {
    with_draft(|d| {
        if let Some(filter) = d.preset.filters.get_mut(d.selected) {
            *filter = edit::clamp(f(*filter));
        }
    });
    if audible {
        preview();
    }
    crate::ui::refresh_editor();
}

pub fn select(index: i32) {
    with_draft(|d| d.selected = (index.max(0) as usize).min(d.preset.filters.len().saturating_sub(1)));
    crate::ui::refresh_editor();
}

/// Перетягування точки: нова позиція центру точки в пікселях області графіка.
pub fn drag(sound: &Sound, index: i32, x: f32, y: f32) {
    let (w, h) = (f64::from(sound.get_chart_width()), f64::from(sound.get_chart_height()));
    with_draft(|d| d.selected = index.max(0) as usize);
    change_selected(false, |f| {
        let fc = curve::fc_at(f64::from(x), w);
        let gain = if f.has_gain() { curve::gain_at(f64::from(y), h) } else { f.gain };
        Filter { fc, gain, ..f }
    });
}

pub fn drop() {
    preview();
}

/// Прокрутка на одну поділку коліщатка (стільки дає Slint).
const NOTCH: f32 = 60.0;

/// Кроки за прокрутку `delta`. Тачпад шле багато дрібних подій: залишок чекає в `rest`, доки
/// набереться поділка; зміна напрямку починає відлік заново.
fn wheel_steps(rest: &mut f32, delta: f32) -> i32 {
    if *rest * delta < 0.0 {
        *rest = 0.0;
    }
    *rest += delta;
    let steps = (*rest / NOTCH).trunc();
    *rest -= steps * NOTCH;
    steps as i32
}

pub fn wheel(index: i32, delta: f32) {
    let (last, rest) = WHEEL.get();
    let mut rest = if last == index { rest } else { 0.0 };
    let steps = wheel_steps(&mut rest, delta);
    WHEEL.set((index, rest));
    if steps == 0 {
        return;
    }
    with_draft(|d| d.selected = index.max(0) as usize);
    change_selected(true, |f| Filter { q: edit::step_q(f.q, steps), ..f });
}

pub fn next_kind() {
    change_selected(true, |f| edit::with_kind(f, edit::next_kind(f.kind)));
}

/// Гучність (підсилення) пресета — лише для чернетки мікрофона: −20…+20 дБ, крок 1 дБ.
pub fn step_volume(steps: i32) {
    let changed = with_draft(|d| {
        if d.flow != Flow::Capture {
            return false;
        }
        d.preset.gain = edit::step_volume(d.preset.gain, steps);
        true
    });
    if changed == Some(true) {
        preview();
        crate::ui::refresh_editor();
    }
}

pub fn step(what: &str, steps: i32) {
    match what {
        "fc" => change_selected(true, |f| Filter { fc: edit::step_fc(f.fc, steps), ..f }),
        "gain" => change_selected(true, |f| Filter { gain: edit::step_gain(f.gain, steps), ..f }),
        _ => change_selected(true, |f| Filter { q: edit::step_q(f.q, steps), ..f }),
    }
}

/// Додає фільтр; `at` — точка на графіку (подвійний клік), інакше — у найбільший проміжок.
pub fn add(sound: &Sound, at: Option<(f32, f32)>) {
    let (w, h) = (f64::from(sound.get_chart_width()), f64::from(sound.get_chart_height()));
    let full = with_draft(|d| {
        if d.preset.filters.len() >= edit::MAX_FILTERS {
            return true;
        }
        let filter = match at {
            Some((x, y)) => edit::clamp(Filter::new(
                opti_core::audio::FilterKind::Peak,
                curve::fc_at(f64::from(x), w),
                curve::gain_at(f64::from(y), h),
                1.0,
            )),
            None => edit::new_filter(&d.preset.filters),
        };
        d.preset.filters.push(filter);
        d.selected = d.preset.filters.len() - 1;
        false
    });
    if full == Some(true) {
        crate::ui::set_status("edit.max", false);
        return;
    }
    preview();
    crate::ui::refresh_editor();
}

pub fn remove() {
    with_draft(|d| {
        if d.selected < d.preset.filters.len() {
            d.preset.filters.remove(d.selected);
            d.selected = d.selected.min(d.preset.filters.len().saturating_sub(1));
        }
    });
    preview();
    crate::ui::refresh_editor();
}

// ---------------------------------------------------------------- показ

fn kind_label(filter: &Filter) -> String {
    i18n::t(edit::kind_key(filter.kind))
}

fn signed(value: f64) -> String {
    let text = edit::shown_number(value, i18n::language());
    if value > 0.0 {
        format!("+{text}")
    } else {
        text.replace('-', "−")
    }
}

/// Переносить чернетку у вікно: криву, точки, панель вибраного фільтра.
pub fn sync(ui: &MainWindow) {
    let sound = ui.global::<Sound>();
    let Some((preset, selected, is_new, flow)) = with_draft(|d| (d.preset.clone(), d.selected, d.is_new, d.flow))
    else {
        sound.set_editing(false);
        sound.set_sel_volume(Default::default());
        return;
    };
    let (w, h) = (f64::from(sound.get_chart_width()), f64::from(sound.get_chart_height()));
    sound.set_editing(true);
    sound.set_edit_can_delete(!is_new);
    crate::ui::set_curve(&sound, &preset.filters);
    sound.set_preamp(format!("{}  {} {}", i18n::t("sound.preamp"), signed(preset.preamp()), i18n::t("unit.db")).into());
    sound.set_filters_label(format!("{}  {}", i18n::t("sound.filters"), preset.filters.len()).into());
    // Гучність — лише у чернетки мікрофона (порожньо — регулятора немає).
    let volume = match flow {
        Flow::Capture => format!("{} {}", signed(preset.gain), i18n::t("unit.db")),
        Flow::Render => String::new(),
    };
    sound.set_sel_volume(volume.into());

    // Точки оновлюються на місці: перестворення рядків обірвало б перетягування.
    let rows: Vec<HandleRow> = preset
        .filters
        .iter()
        .enumerate()
        .map(|(i, f)| HandleRow {
            x: curve::x_of(f.fc, w) as f32,
            y: curve::y_of(if f.has_gain() { f.gain } else { 0.0 }, h) as f32,
            index: i as i32,
            selected: i == selected,
        })
        .collect();
    HANDLES.with(|model| {
        if model.row_count() == rows.len() {
            for (i, row) in rows.into_iter().enumerate() {
                if model.row_data(i).as_ref() != Some(&row) {
                    model.set_row_data(i, row);
                }
            }
        } else {
            model.set_vec(rows);
        }
        sound.set_handles(ModelRc::from(model.clone()));
    });

    match preset.filters.get(selected) {
        Some(f) => {
            sound.set_sel_exists(true);
            sound.set_sel_kind(kind_label(f).into());
            sound.set_sel_fc(edit::format_fc(f.fc, &i18n::t("unit.hz"), &i18n::t("unit.khz"), i18n::language()).into());
            sound.set_sel_gain(format!("{} {}", signed(f.gain), i18n::t("unit.db")).into());
            sound.set_sel_q(edit::shown_number(f.q, i18n::language()).into());
            sound.set_sel_has_gain(f.has_gain());
        }
        None => sound.set_sel_exists(false),
    }
}

/// Назва чернетки для поля вводу — лише коли редагування починається.
pub fn draft_name() -> Option<String> {
    with_draft(|d| d.preset.name.clone().unwrap_or_default())
}

// ---------------------------------------------------------------- імпорт і експорт

const IMPORT_FILTERS: &[(&str, &str)] =
    &[("Equalizer APO, AutoEQ, Peace (*.txt)", "*.txt"), ("Opti (*.json)", "*.json"), ("*.*", "*.*")];
const EXPORT_FILTERS: &[(&str, &str)] = &[("Equalizer APO (*.txt)", "*.txt"), ("Opti (*.json)", "*.json")];
/// Пресет — це кілька рядків тексту; великий файл — точно не пресет.
const MAX_IMPORT_BYTES: u64 = 1 << 20;

pub fn import() {
    // Діалог модальний — у власному потоці, щоб вікно не застрягало.
    std::thread::spawn(|| {
        let Some(path) = dialogs::open_file(IMPORT_FILTERS) else {
            state::log("import: dialog cancelled");
            return;
        };
        let text = std::fs::metadata(&path)
            .ok()
            .filter(|m| m.len() <= MAX_IMPORT_BYTES)
            .and_then(|_| std::fs::read(&path).ok())
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let _ = slint::invoke_from_event_loop(move || finish_import(&name, text));
    });
}

fn finish_import(name: &str, text: Option<String>) {
    let app = state::app();
    let Some(text) = text else {
        crate::ui::set_status("edit.import_failed", false);
        return;
    };
    let (preset, skipped) = match library::import_counted(&app.new_custom_id(), name, &text) {
        Ok(imported) => imported,
        Err(key) => return crate::ui::set_status(key, false),
    };
    let id = preset.id.clone();
    // Імпорт на вкладці «Ввід» — пресет для мікрофона: в обрані виводу його не додаємо.
    match app.save_preset(preset, !crate::ui::input_tab(), true) {
        Ok(()) => {
            state::log(&format!("preset imported: {id} from {name}"));
            crate::ui::view(&id);
            if skipped > 0 {
                crate::ui::set_status_count("edit.imported_skipped", true, skipped);
            } else {
                crate::ui::set_status("edit.imported", true);
            }
        }
        Err(failure) => crate::ui::set_status(failure.message_key(), false),
    }
}

pub fn export(id: &str) {
    let app = state::app();
    let Some(preset) = app.preset(id) else { return };
    let name = app.preset_name(&preset);
    std::thread::spawn(move || {
        let file_name: String = name.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) { '_' } else { c }).collect();
        let Some(path) = dialogs::save_file(EXPORT_FILTERS, &format!("{file_name}.txt"), "txt") else { return };
        let as_json = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json"));
        let text = if as_json {
            serde_json::to_string_pretty(&Preset { name: Some(name), builtin: false, ..preset }).ok()
        } else {
            Some(apo_format::render_export(&preset, &name))
        };
        let ok = text.is_some_and(|text| std::fs::write(&path, text).is_ok());
        let _ = slint::invoke_from_event_loop(move || {
            let key = if ok { "edit.exported" } else { "edit.export_failed" };
            crate::ui::set_status(key, ok);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tweakstate::tests::TempDir;
    use opti_core::audio::control::Devices;
    use opti_core::audio::{Engine, Library};
    use opti_core::settings::SoundSettings;

    #[test]
    fn wheel_moves_by_whole_notches() {
        let mut rest = 0.0;
        // Горизонтальна прокрутка тачпада: вертикальної немає — нічого не змінюється.
        assert_eq!(wheel_steps(&mut rest, 0.0), 0);
        assert_eq!(wheel_steps(&mut rest, 60.0), 1);
        assert_eq!(wheel_steps(&mut rest, -120.0), -2);
        // Дрібні події складаються в один крок.
        let steps: Vec<i32> = (0..5).map(|_| wheel_steps(&mut rest, 15.0)).collect();
        assert_eq!(steps, [0, 0, 0, 1, 0]);
        // Назад — з нуля, а не від залишку.
        assert_eq!(wheel_steps(&mut rest, -60.0), -1);
    }

    #[test]
    fn draft_started_on_input_previews_the_mic() {
        let temp = TempDir::new("editor-audition");
        let engine = Engine::new(&temp.0);
        let library = Library::builtin();
        engine.apply(library.get("voice").expect("вбудований")).expect("запис");
        let sound = SoundSettings::default();
        let mut draft = library.get("mic_clean").cloned().expect("вбудований");
        draft.id = "custom_1".into();
        draft.category = Category::Custom;
        draft.builtin = false;
        draft.gain = 6.0;
        let devices = Devices { mic_apo: true, ..Default::default() };

        // Чернетку, почату на «Ввід», чути на мікрофоні, а вивід грає своє.
        state::audition(&engine, &library, &sound, &draft, devices, Flow::Capture, &Target::General).expect("запис");
        assert_eq!(engine.mic_current().as_deref(), Some("custom_1"));
        assert_eq!(engine.current().as_deref(), Some("voice"));

        // Почату на «Вивід» — навпаки: мікрофон лишається з пресетом із налаштувань.
        state::audition(&engine, &library, &sound, &draft, devices, Flow::Render, &Target::General).expect("запис");
        assert_eq!(engine.current().as_deref(), Some("custom_1"));
        assert_eq!(engine.mic_current().as_deref(), Some(FLAT));
    }

    #[test]
    fn cancel_restores_the_flow_the_draft_started_on() {
        let exists = |id: &str| id != "custom_9";
        let target = Target::Device("headphones".into());
        // «Ввід» повертає пресет мікрофона й не чіпає вивід; «Вивід» — навпаки.
        assert_eq!(
            back_move(Flow::Capture, &target, Some("mic_clean".into()), None, exists),
            Back::Mic(MicMove::Apply("mic_clean".into()))
        );
        assert_eq!(
            back_move(Flow::Render, &target, Some("voice".into()), None, exists),
            Back::Output(Action::ApplyTo(target.clone(), "voice".into()))
        );
        for flow in [Flow::Capture, Flow::Render] {
            // Opti не керувала конфігом — повертається конфіг користувача.
            assert_eq!(back_move(flow, &target, None, None, exists), Back::Output(Action::Detach));
            // Пресет, якого вже немає, не вмикаємо.
            assert_eq!(back_move(flow, &target, Some("custom_9".into()), None, exists), Back::Nothing);
            assert_eq!(back_move(flow, &target, Some("custom_3".into()), Some("custom_3"), exists), Back::Nothing);
        }
    }

    #[test]
    fn a_draft_stays_open_when_its_file_cannot_be_deleted() {
        use std::os::windows::fs::OpenOptionsExt;
        let _apo = state::test_apo();
        let presets = state::use_test_data_dir().join("presets");
        let preset = Preset::from_apo("custom_406", "test", "Preamp: -2 dB").expect("пресет");
        let path = library::save_custom(&presets, &preset, true).expect("запис");
        let draft = Draft {
            preset: preset.clone(),
            selected: 0,
            is_new: false,
            restore: Some("voice".into()),
            target: Target::General,
            previewed: Arc::new(AtomicBool::new(true)),
            flow: Flow::Render,
        };
        DRAFT.with(|d| *d.borrow_mut() = Some(draft));
        let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).expect("замок");
        delete();
        std::mem::drop(lock);
        let left = DRAFT.with(|d| d.borrow_mut().take());
        let _ = std::fs::remove_file(&path);
        // «Скасувати» ще має що повернути: чернетка грає.
        let left = left.map(|d| (d.preset, d.restore, d.previewed.load(Ordering::SeqCst)));
        assert_eq!(left, Some((preset, Some("voice".into()), true)));
    }

    const HEADPHONES: &str = "{0.0.0.00000000}.{2671aa9f-6aaa-4767-bc2c-a0b124f6a944}";

    /// Відкритий редактор із чернеткою `custom_407`, якої ще немає в бібліотеці.
    struct Editing {
        engine: Engine,
        _apo: std::sync::MutexGuard<'static, ()>,
    }

    impl Editing {
        /// `before` — що грає до редагування; `None` — у конфігу чужі налаштування.
        fn start(before: Option<&str>, pinned: Option<&str>, flow: Flow) -> Self {
            let (apo, engine) = state::test_apo();
            let app = state::app();
            app.update_settings(|s| {
                s.sound = SoundSettings::default();
                if let Some(preset) = pinned {
                    s.sound.pin(HEADPHONES, "Навушники", preset);
                }
            });
            std::fs::write(engine.dir().join("config.txt"), "Include: peace.txt\n").expect("запис");
            if let Some(id) = before {
                app.perform(Action::ApplyGeneral(id.into())).expect("увімкнено");
            }
            let mut preset = app.preset("bass").expect("вбудований");
            (preset.id, preset.builtin, preset.category) = ("custom_407".into(), false, Category::Custom);
            let (target, restore) = match pinned {
                Some(id) => (Target::Device(HEADPHONES.into()), Some(id.to_string())),
                None => (Target::General, before.map(str::to_string)),
            };
            let restore = restore.filter(|_| before.is_some());
            let previewed = Arc::default();
            DRAFT.with(|d| {
                *d.borrow_mut() = Some(Draft { preset, selected: 0, is_new: true, restore, target, previewed, flow })
            });
            Editing { engine, _apo: apo }
        }

        /// Вмикає чернетку й чекає, доки вона зазвучить.
        fn hear(&self) {
            preview();
            for _ in 0..500 {
                let on_device = self.engine.device_presets().iter().any(|(_, id)| id == "custom_407");
                if on_device || self.engine.current().as_deref() == Some("custom_407") {
                    // Запис закінчено, коли звільнилася черга.
                    std::mem::drop(state::app().stop_previews());
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panic!("чернетка не зазвучала");
        }

        /// Загальний пресет і пресет закріплених навушників у конфігу.
        fn playing(&self) -> (Option<String>, Option<String>) {
            (self.engine.current(), self.engine.device_presets().pop().map(|(_, id)| id))
        }

        fn switch(&self, target: Target, id: &str) {
            state::app().perform(Action::ApplyTo(target, id.into())).expect("перемикання");
        }
    }

    impl std::ops::Drop for Editing {
        fn drop(&mut self) {
            DRAFT.with(|d| d.borrow_mut().take());
            state::app().update_settings(|s| s.sound = SoundSettings::default());
        }
    }

    fn general(id: &str) -> (Option<String>, Option<String>) {
        (Some(id.into()), None)
    }

    #[test]
    fn closing_the_editor_returns_the_sound_only_while_the_draft_plays() {
        for close in [cancel, delete] {
            let editing = Editing::start(Some("voice"), None, Flow::Render);
            editing.hear();
            close();
            assert_eq!(editing.playing(), general("voice"));
            std::mem::drop(editing);

            // Пресет, увімкнений клавішею після проби, лишається.
            let editing = Editing::start(Some("voice"), None, Flow::Render);
            editing.hear();
            editing.switch(Target::General, "rock");
            close();
            assert_eq!(editing.playing(), general("rock"));
            std::mem::drop(editing);

            // Після неї ще одна проба: повертається вибір клавіші, а не початок редагування.
            let editing = Editing::start(Some("voice"), None, Flow::Render);
            editing.hear();
            editing.switch(Target::General, FLAT);
            editing.hear();
            close();
            assert_eq!(editing.playing(), general(FLAT));
        }
    }

    #[test]
    fn deleting_a_saved_preset_returns_the_sound_only_while_its_draft_plays() {
        for newer in [None, Some("rock")] {
            let editing = Editing::start(Some("voice"), None, Flow::Render);
            let app = state::app();
            app.save_preset(with_draft(|d| d.preset.clone()).expect("чернетка"), false, true).expect("запис");
            with_draft(|d| d.is_new = false);
            editing.hear();
            if let Some(id) = newer {
                editing.switch(Target::General, id);
            }
            delete();
            assert!(!active() && app.preset("custom_407").is_none());
            assert_eq!(editing.playing(), general(newer.unwrap_or("voice")));
        }
    }

    #[test]
    fn closing_the_editor_keeps_a_newer_choice_on_a_pinned_device() {
        let device = || Target::Device(HEADPHONES.into());
        let both = |general: &str, own: &str| (Some(general.to_string()), Some(own.to_string()));
        for again in [false, true] {
            let editing = Editing::start(Some("voice"), Some("bass"), Flow::Render);
            editing.hear();
            editing.switch(device(), "rock");
            if again {
                editing.hear();
            }
            cancel();
            assert_eq!(editing.playing(), both("voice", "rock"), "{again}");
        }
        // Сцена міняє загальний пресет, поки чернетка грає на навушниках.
        let editing = Editing::start(Some("voice"), Some("bass"), Flow::Render);
        editing.hear();
        state::app().perform(Action::ApplyGeneral("steps".into())).expect("сцена");
        editing.hear();
        cancel();
        assert_eq!(editing.playing(), both("steps", "bass"));
    }

    #[test]
    fn closing_the_editor_brings_back_the_users_config() {
        for pinned in [None, Some("bass")] {
            let editing = Editing::start(None, pinned, Flow::Render);
            editing.hear();
            editing.hear();
            cancel();
            let config = std::fs::read_to_string(editing.engine.dir().join("config.txt")).expect("конфіг");
            assert_eq!(config, "Include: peace.txt\n");
        }
    }

    #[test]
    fn mic_card_shows_what_played_before_a_mic_draft() {
        let preset = Library::builtin().get("mic_clean").cloned().expect("вбудований");
        let draft = |flow, restore: Option<&str>| Draft {
            preset: preset.clone(),
            selected: 0,
            is_new: true,
            restore: restore.map(str::to_string),
            target: Target::General,
            previewed: Arc::default(),
            flow,
        };
        let set = |d: Option<Draft>| DRAFT.with(|cell| *cell.borrow_mut() = d);

        set(None);
        assert_eq!(mic_before(), None);
        set(Some(draft(Flow::Capture, Some("mic_quiet"))));
        assert_eq!(mic_before(), Some(Some("mic_quiet".into())));
        set(Some(draft(Flow::Capture, None)));
        assert_eq!(mic_before(), Some(None));
        // Чернетка виводу картку мікрофона не чіпає.
        set(Some(draft(Flow::Render, Some("voice"))));
        assert_eq!(mic_before(), None);
        set(None);
    }
}
