//! Редактор пресетів, імпорт/експорт і зміна гарячих клавіш. Живе в потоці інтерфейсу.
//!
//! Під час редагування чернетка звучить одразу (після кожного відпускання точки чи
//! натискання кнопки), а «Скасувати» повертає те, що грало до редагування.

use crate::state::{self, Action};
use crate::{curve, HandleRow, MainWindow, Sound};
use opti_core::audio::library::{self, Category};
use opti_core::audio::{apo as apo_format, edit, Filter, Preset, FLAT};
use opti_core::{hotkey, i18n};
use opti_win::{dialogs, keys};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::cell::RefCell;
use std::rc::Rc;

struct Draft {
    preset: Preset,
    selected: usize,
    /// Пресета ще немає в бібліотеці (новий, копія чи імпорт).
    is_new: bool,
    /// Що грало до редагування; `None` — Opti конфігом не керував.
    restore: Option<String>,
    /// Чернетку вже вмикали — при скасуванні треба повернути звук.
    previewed: bool,
}

thread_local! {
    static DRAFT: RefCell<Option<Draft>> = const { RefCell::new(None) };
    static HANDLES: Rc<VecModel<HandleRow>> = Rc::new(VecModel::default());
    /// Яку комбінацію зараз вводять (0–2) або `None`.
    static CAPTURING: RefCell<Option<usize>> = const { RefCell::new(None) };
    static KEYS_STATUS: RefCell<String> = const { RefCell::new(String::new()) };
}

pub fn active() -> bool {
    DRAFT.with(|d| d.borrow().is_some())
}

fn with_draft<R>(f: impl FnOnce(&mut Draft) -> R) -> Option<R> {
    DRAFT.with(|d| d.borrow_mut().as_mut().map(f))
}

fn current_active() -> Option<String> {
    // Що грає на цілі (закріплений пристрій чи загальний пресет): його й повертаємо після редагування.
    state::app().sound_view().preset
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
            builtin: false,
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
        builtin: false,
        filters: edit::graphic_eq(),
    };
    begin(draft, true);
}

fn begin(preset: Preset, is_new: bool) {
    let restore = current_active();
    DRAFT.with(|d| *d.borrow_mut() = Some(Draft { preset, selected: 0, is_new, restore, previewed: false }));
    crate::ui::refresh();
}

/// Повертає звук, який грав до редагування.
fn restore_sound(restore: Option<String>, skip: Option<&str>) {
    let app = state::app();
    match restore {
        Some(id) if Some(id.as_str()) != skip && app.preset(&id).is_some() => {
            let outcome = app.perform(Action::Apply(id));
            app.announce(&outcome, false);
        }
        Some(_) => {}
        None => {
            let outcome = app.perform(Action::Detach);
            app.announce(&outcome, false);
        }
    }
}

pub fn cancel() {
    let Some(draft) = DRAFT.with(|d| d.borrow_mut().take()) else { return };
    if draft.previewed {
        restore_sound(draft.restore, None);
    }
    crate::ui::refresh();
}

pub fn save(name: &str) {
    let app = state::app();
    let Some(mut preset) = with_draft(|d| d.preset.clone()) else { return };
    let name = name.trim();
    preset.name = Some(if name.is_empty() { app.preset_name(&preset) } else { name.to_string() });
    if let Err(failure) = app.save_preset(preset.clone()) {
        crate::ui::set_status(&i18n::t(failure.message_key()), false);
        return;
    }
    DRAFT.with(|d| d.borrow_mut().take());
    // Збережений пресет одразу грає: заради цього його й редагували.
    let outcome = app.perform(Action::Apply(preset.id.clone()));
    app.announce(&outcome, false);
    crate::ui::view(&preset.id);
    crate::ui::set_status(&i18n::t("edit.saved"), true);
}

pub fn delete() {
    let Some(draft) = DRAFT.with(|d| d.borrow_mut().take()) else { return };
    if !draft.is_new {
        if let Err(failure) = state::app().delete_preset(&draft.preset.id) {
            crate::ui::set_status(&i18n::t(failure.message_key()), false);
        }
    }
    if draft.previewed {
        restore_sound(draft.restore, Some(&draft.preset.id));
    }
    crate::ui::refresh();
}

// ---------------------------------------------------------------- зміни чернетки

/// Вмикає чернетку, щоб її було чути. Без Equalizer APO просто нічого не звучить.
fn preview() {
    let Some(preset) = with_draft(|d| d.preset.clone()) else { return };
    if state::app().preview(&preset).is_ok() {
        with_draft(|d| d.previewed = true);
    }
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

pub fn wheel(index: i32, delta: f32) {
    with_draft(|d| d.selected = index.max(0) as usize);
    let steps = if delta > 0.0 { 1 } else { -1 };
    change_selected(true, |f| Filter { q: edit::step_q(f.q, steps), ..f });
}

pub fn next_kind() {
    change_selected(true, |f| edit::with_kind(f, edit::next_kind(f.kind)));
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
        crate::ui::set_status(&i18n::t("edit.max"), false);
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
    let text = apo_format::number(value);
    if value > 0.0 {
        format!("+{text}")
    } else {
        text.replace('-', "−")
    }
}

/// Переносить чернетку у вікно: криву, точки, панель вибраного фільтра.
pub fn sync(ui: &MainWindow) {
    let sound = ui.global::<Sound>();
    let Some((preset, selected, is_new)) = with_draft(|d| (d.preset.clone(), d.selected, d.is_new)) else {
        sound.set_editing(false);
        return;
    };
    let (w, h) = (f64::from(sound.get_chart_width()), f64::from(sound.get_chart_height()));
    sound.set_editing(true);
    sound.set_edit_can_delete(!is_new);
    crate::ui::set_curve(&sound, &preset.filters);
    sound.set_preamp(format!("{}  {} {}", i18n::t("sound.preamp"), signed(preset.preamp()), i18n::t("unit.db")).into());
    sound.set_filters_label(format!("{}  {}", i18n::t("sound.filters"), preset.filters.len()).into());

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
            sound.set_sel_fc(edit::format_fc(f.fc, &i18n::t("unit.hz"), &i18n::t("unit.khz")).into());
            sound.set_sel_gain(format!("{} {}", signed(f.gain), i18n::t("unit.db")).into());
            sound.set_sel_q(apo_format::number(f.q).into());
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
        crate::ui::set_status(&i18n::t("edit.import_failed"), false);
        return;
    };
    let Some(preset) = library::import(&app.new_custom_id(), name, &text) else {
        crate::ui::set_status(&i18n::t("edit.import_empty"), false);
        return;
    };
    let id = preset.id.clone();
    match app.save_preset(preset) {
        Ok(()) => {
            state::log(&format!("preset imported: {id} from {name}"));
            crate::ui::view(&id);
            crate::ui::set_status(&i18n::t("edit.imported"), true);
        }
        Err(failure) => crate::ui::set_status(&i18n::t(failure.message_key()), false),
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
            crate::ui::set_status(&i18n::t(key), ok);
        });
    });
}

// ---------------------------------------------------------------- гарячі клавіші

pub fn capturing() -> i32 {
    CAPTURING.with(|c| c.borrow().map_or(-1, |slot| slot as i32))
}

pub fn keys_status() -> String {
    KEYS_STATUS.with(|s| s.borrow().clone())
}

/// Чекає нову комбінацію для дії `slot`. Поки чекаємо, наявні комбінації зняті —
/// інакше натискання поточної перемкнуло б пресет замість того, щоб записатися.
pub fn capture_hotkey(slot: i32) {
    if CAPTURING.with(|c| c.borrow().is_some()) {
        return;
    }
    let slot = slot.clamp(0, state::HOTKEYS as i32 - 1) as usize;
    state::log(&format!("hotkey capture: slot {slot}"));
    CAPTURING.with(|c| *c.borrow_mut() = Some(slot));
    KEYS_STATUS.with(|s| s.borrow_mut().clear());
    state::app().unregister_hotkeys();
    crate::ui::refresh();
    std::thread::spawn(move || {
        let captured = keys::capture(10_000);
        let _ = slint::invoke_from_event_loop(move || finish_capture(slot, captured));
    });
}

fn finish_capture(slot: usize, captured: keys::Captured) {
    let app = state::app();
    state::log(&format!("hotkey capture: slot {slot} -> {captured:?}"));
    let error = match captured {
        keys::Captured::Cancelled => None,
        keys::Captured::Combo { modifiers, vk } => match hotkey::from_vk(modifiers, vk) {
            Ok(combo) => app.set_hotkey(slot, &combo).err(),
            Err(hotkey::ComboError::NoModifier) => Some("keys.err.invalid"),
            Err(_) => Some("keys.err.unknown"),
        },
    };
    KEYS_STATUS.with(|s| *s.borrow_mut() = error.map(i18n::t).unwrap_or_default());
    CAPTURING.with(|c| c.borrow_mut().take());
    app.register_hotkeys();
    crate::ui::refresh();
}
