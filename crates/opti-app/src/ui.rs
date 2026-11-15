//! Вікно програми. Живе лише в потоці інтерфейсу; інші потоки просять його
//! показати чи оновити через `request_*`.
//!
//! Коли вікно закривають, воно вивантажується повністю — у треї лишаються тільки
//! фонові служби. Наступне відкриття будує вікно заново.

use crate::models::bind;
use crate::state::{self, Action, Outcome};
use crate::{cleanpage, editor, home, playpage, procpage, startpage, tweakpage};
use crate::{curve, Clean, Home, HotkeyRow, MainWindow, PresetRow, Shell, Sound, Startup, Theme, Tr, Tweaks};
use opti_core::audio::{apo as apo_format, switch, Filter, Preset, FLAT};
use opti_core::{hotkey, i18n, nav};
use opti_win::{apo, system};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

thread_local! {
    static WINDOW: RefCell<Option<MainWindow>> = const { RefCell::new(None) };
    /// Пресет, який користувач розглядає (може відрізнятися від активного).
    static VIEWED: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Відкритий розділ — переживає вивантаження вікна.
    static PAGE: RefCell<String> = RefCell::new("home".into());
    /// Список пресетів і обрані — живуть між оновленнями (див. `models`).
    static PRESET_ROWS: Rc<VecModel<PresetRow>> = Rc::new(VecModel::default());
    static FAVORITE_ROWS: Rc<VecModel<PresetRow>> = Rc::new(VecModel::default());
    /// Усі обрані — для вікна «Порядок обраних».
    static ALL_FAVORITE_ROWS: Rc<VecModel<PresetRow>> = Rc::new(VecModel::default());
    static ORDER_OPEN: RefCell<bool> = const { RefCell::new(false) };
    /// Повідомлення під кривою: (текст, чи це успіх). Порожній текст — нічого не показувати.
    static STATUS: RefCell<(String, bool)> = const { RefCell::new((String::new(), false)) };
}

/// Показати вікно — з будь-якого потоку.
pub fn request_show() {
    let _ = slint::invoke_from_event_loop(show);
}

/// Оновити вікно, якщо воно відкрите, — з будь-якого потоку.
pub fn request_refresh() {
    let _ = slint::invoke_from_event_loop(|| {
        VIEWED.with(|v| v.borrow_mut().take());
        STATUS.with(|s| s.borrow_mut().0.clear());
        refresh();
    });
}

/// Оновити вікно, нічого не скидаючи (вибраний пресет, повідомлення), — з будь-якого потоку.
pub fn request_fill() {
    let _ = slint::invoke_from_event_loop(refresh);
}

/// Значення `page` у пораді, що веде не на розділ, а на сторінку завантаження рушія.
pub const DOWNLOAD_APO: &str = "download-apo";

/// Розділ, з якого почати (`--page`). Без рушія «sound» дає Головну.
pub fn set_start_page(page: &str) {
    if let Some(page) = nav::resolve(page, state::app().sound_available()) {
        PAGE.with(|p| *p.borrow_mut() = page.to_string());
    }
}

fn page() -> String {
    PAGE.with(|p| p.borrow().clone())
}

/// Відкриває розділ. Живі виміри Головної й «Процесів» працюють, лише поки їх видно.
pub fn open_page(page: &str) {
    let Some(page) = nav::resolve(page, state::app().sound_available()) else {
        return;
    };
    PAGE.with(|p| *p.borrow_mut() = page.to_string());
    enter(page);
    home::watch(page == "home" && window().is_some());
    procpage::watch(page == "procs" && window().is_some());
    if let Some(ui) = window() {
        ui.global::<Shell>().set_page(page.into());
        fill(&ui);
    }
}

/// Підготувати дані розділу, який відкривається.
fn enter(page: &str) {
    match page {
        "clean" => cleanpage::open(),
        "startup" => startpage::open(),
        "tweaks" => tweakpage::open(),
        "procs" => procpage::open(window().as_ref()),
        _ => {}
    }
}

/// Оновити Головну, якщо її видно (викликається потоком вимірів раз на секунду).
pub fn refresh_home() {
    if page() == "home" {
        if let Some(ui) = window() {
            home::fill(&ui);
        }
    }
}

/// Оновити «Процеси», якщо їх видно (викликається потоком вимірів і діями вкладки).
pub fn refresh_procs() {
    if page() == "procs" {
        if let Some(ui) = window() {
            procpage::fill(&ui);
        }
    }
}

/// Показати повідомлення під кривою (у потоці інтерфейсу).
pub fn set_status(text: &str, ok: bool) {
    STATUS.with(|s| *s.borrow_mut() = (text.to_string(), ok));
    refresh();
}

/// Показати пресет у великій картці (у потоці інтерфейсу).
pub fn view(id: &str) {
    VIEWED.with(|v| *v.borrow_mut() = Some(id.to_string()));
    refresh();
}

/// Оновити лише редактор — швидко, під час перетягування точки.
pub fn refresh_editor() {
    if let Some(ui) = window() {
        editor::sync(&ui);
    }
}

fn window() -> Option<MainWindow> {
    WINDOW.with(|w| w.borrow().as_ref().map(|ui| ui.clone_strong()))
}

/// Показує вікно; якщо його вивантажено — будує заново.
pub fn show() {
    let ui = match window() {
        Some(ui) => ui,
        None => {
            let Ok(ui) = build() else {
                state::log("window: could not be created");
                return;
            };
            state::log("window: built");
            WINDOW.with(|w| *w.borrow_mut() = Some(ui.clone_strong()));
            ui
        }
    };
    ui.global::<Shell>().set_page(page().into());
    enter(&page());
    fill(&ui);
    let _ = ui.show();
    ui.window().set_minimized(false);
    home::watch(page() == "home");
    procpage::watch(page() == "procs");
}

pub fn refresh() {
    if let Some(ui) = window() {
        fill(&ui);
    }
}

/// Виконує дію з вікна: результат видно у вікні, тому підказка на екрані не потрібна.
fn act(action: Action) {
    let viewed = match &action {
        Action::Apply(id) => Some(id.clone()),
        _ => None,
    };
    finish_with(state::app().perform(action), viewed);
}

/// Показує результат дії, що вже виконана (закріплення пристрою).
fn finish(outcome: Outcome) {
    finish_with(outcome, None);
}

fn finish_with(outcome: Outcome, viewed: Option<String>) {
    let app = state::app();
    VIEWED.with(|v| *v.borrow_mut() = viewed);
    STATUS.with(|s| {
        *s.borrow_mut() = match &outcome {
            Ok(_) => (String::new(), false),
            Err(failure) => (i18n::t(failure.message_key()), false),
        }
    });
    app.announce(&outcome, false);
    refresh();
}

fn build() -> Result<MainWindow, slint::PlatformError> {
    let ui = MainWindow::new()?;
    let app = state::app();

    ui.global::<Tr>().on_lookup(|key, lang| i18n::tl(&lang, &key).into());

    let sound = ui.global::<Sound>();
    sound.on_apply(|id| act(Action::Apply(id.to_string())));
    // Поки пресет редагується, дії зі вікна не змінюють звук (клавіші й трей поза цим правилом).
    sound.on_apply_index(|index| match index {
        _ if editor::active() => {}
        0 => act(Action::Bypass),
        n => {
            if let Some(id) = state::app().favorites().get(n as usize - 1) {
                act(Action::Apply(id.clone()));
            }
        }
    });
    sound.on_step(|delta| {
        if !editor::active() {
            act(Action::Step(delta));
        }
    });
    sound.on_bypass(|| {
        if !editor::active() {
            act(Action::Bypass);
        }
    });
    sound.on_compare(|| {
        if !editor::active() {
            act(Action::Compare);
        }
    });
    sound.on_detach(|| act(Action::Detach));
    sound.on_pin_device(|| finish(state::app().pin_playing_device()));
    sound.on_unpin_device(|| finish(state::app().unpin_playing_device()));
    sound.on_filter_changed(refresh);
    // Розмір вікна змінився: перебудовуємо лише криву й точки, не весь стан.
    let weak = ui.as_weak();
    sound.on_chart_resized(move || {
        let Some(ui) = weak.upgrade() else { return };
        if editor::active() {
            editor::sync(&ui);
            return;
        }
        let sound = ui.global::<Sound>();
        if let Some(preset) = app.preset(&sound.get_view_id()) {
            set_curve(&sound, &preset.filters);
        }
    });

    let weak = ui.as_weak();
    sound.on_edit_start(move |id| {
        editor::start(&id);
        set_draft_name(&weak);
    });
    let weak = ui.as_weak();
    sound.on_edit_new(move || {
        editor::start_new();
        set_draft_name(&weak);
    });
    let weak = ui.as_weak();
    sound.on_edit_save(move || {
        if let Some(ui) = weak.upgrade() {
            editor::save(&ui.global::<Sound>().get_draft_name());
        }
    });
    sound.on_edit_cancel(editor::cancel);
    sound.on_edit_delete(editor::delete);
    sound.on_handle_select(editor::select);
    let weak = ui.as_weak();
    sound.on_handle_drag(move |index, x, y| {
        if let Some(ui) = weak.upgrade() {
            editor::drag(&ui.global::<Sound>(), index, x, y);
        }
    });
    sound.on_handle_drop(editor::drop);
    sound.on_handle_wheel(editor::wheel);
    sound.on_sel_kind_next(editor::next_kind);
    sound.on_sel_step(|what, steps| editor::step(&what, steps));
    let weak = ui.as_weak();
    sound.on_add_filter(move || {
        if let Some(ui) = weak.upgrade() {
            editor::add(&ui.global::<Sound>(), None);
        }
    });
    let weak = ui.as_weak();
    sound.on_add_filter_at(move |x, y| {
        if let Some(ui) = weak.upgrade() {
            editor::add(&ui.global::<Sound>(), Some((x, y)));
        }
    });
    sound.on_remove_filter(editor::remove);
    sound.on_import(editor::import);
    sound.on_export(|id| editor::export(&id));
    sound.on_capture_hotkey(editor::capture_hotkey);
    sound.on_toggle_favorite(move |id| {
        app.update_settings(|s| {
            s.sound.toggle_favorite(&id);
        });
        refresh();
    });
    sound.on_open_order(|| {
        ORDER_OPEN.with(|o| *o.borrow_mut() = true);
        refresh();
    });
    sound.on_close_order(|| {
        ORDER_OPEN.with(|o| *o.borrow_mut() = false);
        refresh();
    });
    sound.on_move_favorite(move |id, to| {
        app.update_settings(|s| {
            let favorites = &mut s.sound.favorites;
            if let Some(from) = favorites.iter().position(|f| f.as_str() == id.as_str()) {
                let moved = favorites.remove(from);
                favorites.insert((to.max(0) as usize).min(favorites.len()), moved);
            }
        });
        refresh();
    });
    sound.on_install_engine(|| {
        system::open(apo::DOWNLOAD_URL);
    });
    sound.on_grant_access(move || {
        // Запит UAC і зміна прав тривають секунди — не в потоці інтерфейсу.
        if let Some(engine) = app.engine() {
            std::thread::spawn(move || {
                system::grant_modify(engine.dir());
                request_refresh();
            });
        }
    });
    sound.on_set_hotkeys_enabled(move |enabled| {
        app.update_settings(|s| s.sound.hotkeys_enabled = enabled);
        app.register_hotkeys();
        refresh();
    });

    let home_global = ui.global::<Home>();
    let weak = ui.as_weak();
    home_global.on_select_metric(move |metric| {
        if let Some(ui) = weak.upgrade() {
            let home = ui.global::<Home>();
            home.set_metric(metric);
            home::fill_chart(&home);
        }
    });
    let weak = ui.as_weak();
    home_global.on_chart_resized(move || {
        if let Some(ui) = weak.upgrade() {
            home::fill_chart(&ui.global::<Home>());
        }
    });
    home_global.on_open_page(|page| {
        if page == DOWNLOAD_APO {
            system::open(apo::DOWNLOAD_URL);
        } else {
            open_page(&page);
        }
    });

    let clean = ui.global::<Clean>();
    clean.on_toggle(|key| cleanpage::toggle(&key));
    clean.on_select_all(cleanpage::select_all);
    clean.on_clean(cleanpage::start_clean);
    clean.on_rescan(cleanpage::rescan);
    ui.global::<Startup>().on_toggle(startpage::toggle);
    let tweaks = ui.global::<Tweaks>();
    tweaks.on_toggle(|id, on| tweakpage::toggle(&id, on));
    tweaks.on_profile(|id| tweakpage::use_profile(&id));
    tweaks.on_apply(tweakpage::apply);
    tweaks.on_reset(tweakpage::reset);
    tweaks.on_set_restore_point(tweakpage::set_restore_point);
    tweaks.on_set_only_recommended(tweakpage::set_only_recommended);
    playpage::connect(&ui);
    procpage::connect(&ui);

    let shell = ui.global::<Shell>();
    shell.on_open_page(|page| open_page(&page));
    shell.on_toggle_theme(move || {
        app.update_settings(|s| s.theme = if s.theme == "light" { "dark".into() } else { "light".into() });
        refresh();
    });
    shell.on_toggle_language(move || {
        let next = if i18n::language() == "uk" { "en" } else { "uk" };
        i18n::set_language(next);
        app.update_settings(|s| s.language = next.into());
        let current = app.sound_view().preset;
        app.announce(&Ok(current), false);
        refresh();
    });

    ui.window().on_close_requested(|| {
        // Незбережену чернетку відкидаємо й повертаємо звук, що грав до редагування.
        editor::cancel();
        home::watch(false);
        procpage::watch(false);
        // Вивантажуємо вікно трохи згодом: просто зараз воно ще обробляє власну подію.
        slint::Timer::single_shot(Duration::from_millis(50), || {
            WINDOW.with(|w| w.borrow_mut().take());
            state::log("window: unloaded");
            system::trim_memory();
        });
        slint::CloseRequestResponse::HideWindow
    });
    Ok(ui)
}

/// Вписує назву чернетки в поле вводу — один раз, на початку редагування.
fn set_draft_name(weak: &slint::Weak<MainWindow>) {
    if let (Some(ui), Some(name)) = (weak.upgrade(), editor::draft_name()) {
        ui.global::<Sound>().set_draft_name(name.into());
    }
}

fn row(preset: &Preset, favorite: bool, active: bool, viewed: bool) -> PresetRow {
    let app = state::app();
    let name = app.preset_name(preset);
    PresetRow {
        id: preset.id.as_str().into(),
        letter: name.chars().next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default().into(),
        name: name.into(),
        desc: app.preset_desc(preset).into(),
        favorite,
        active,
        viewed,
    }
}

/// Будує криву під поточний розмір її області у вікні.
pub(crate) fn set_curve(sound: &Sound, filters: &[Filter]) {
    let (line, area) = curve::paths(filters, f64::from(sound.get_chart_width()), f64::from(sound.get_chart_height()));
    sound.set_curve_line(line.into());
    sound.set_curve_area(area.into());
}

/// Число зі знаком «мінус» замість дефіса: «−5».
fn signed(value: f64) -> String {
    apo_format::number(value).replace('-', "−")
}

fn fill(ui: &MainWindow) {
    let app = state::app();
    let sound_on = app.sound_available();
    ui.global::<Shell>().set_sound_available(sound_on);
    // Рушій зник, а відкрито «Звук» — переходимо на Головну. Чернетку редактора й вікно
    // «Порядок обраних» закриваємо, як при закритті вікна: інакше вони з'явилися б знову,
    // щойно рушій повернеться.
    if !sound_on && page() == "sound" {
        PAGE.with(|p| *p.borrow_mut() = "home".into());
        ui.global::<Shell>().set_page("home".into());
        home::watch(true);
        procpage::watch(false);
        ORDER_OPEN.with(|o| *o.borrow_mut() = false);
        editor::cancel();
    }
    let settings = app.settings().clone();
    let engine = app.engine();
    let current = app.sound_view().preset;
    let current = current.as_deref();
    let favorites = app.favorites();
    let is_favorite = |id: &str| favorites.iter().any(|f| f == id);

    ui.global::<Theme>().set_dark(settings.theme != "light");
    ui.global::<Tr>().set_lang(i18n::language().into());
    let sound = ui.global::<Sound>();

    // Що показує велика картка: розглянутий пресет, інакше активний, інакше останній.
    let viewed_id = VIEWED
        .with(|v| v.borrow().clone())
        .or_else(|| current.map(String::from))
        .or_else(|| settings.sound.last_preset.clone())
        .unwrap_or_else(|| FLAT.to_string());
    let Some(viewed) = app.preset(&viewed_id).or_else(|| app.preset(FLAT)) else {
        return;
    };
    let viewed = &viewed;
    set_curve(&sound, &viewed.filters);
    sound.set_view_custom(!viewed.builtin);
    sound.set_view_id(viewed.id.as_str().into());
    sound.set_view_name(app.preset_name(viewed).into());
    sound.set_view_desc(app.preset_desc(viewed).into());
    sound.set_view_category(i18n::t(&format!("cat.{}", viewed.category.id())).into());
    sound.set_view_active(current == Some(viewed.id.as_str()));
    sound.set_preamp(format!("{}  {} {}", i18n::t("sound.preamp"), signed(viewed.preamp()), i18n::t("unit.db")).into());
    sound.set_filters_label(format!("{}  {}", i18n::t("sound.filters"), viewed.filters.len()).into());
    let (status, status_ok) = STATUS.with(|s| s.borrow().clone());
    sound.set_status(status.into());
    sound.set_status_ok(status_ok);

    // Список із фільтром за категорією та пошуком.
    let category = sound.get_category().to_string();
    let query = sound.get_query().trim().to_lowercase();
    let library = app.library();
    let rows: Vec<PresetRow> = library
        .all()
        .iter()
        .filter(|p| category == "all" || p.category.id() == category)
        .filter(|p| {
            query.is_empty()
                || app.preset_name(p).to_lowercase().contains(&query)
                || app.preset_desc(p).to_lowercase().contains(&query)
        })
        .map(|p| row(p, is_favorite(&p.id), current == Some(p.id.as_str()), p.id == viewed.id))
        .collect();
    drop(library);
    sound.set_active_row(rows.iter().position(|r| r.active).map_or(-1, |i| i as i32));
    PRESET_ROWS.with(|m| bind(m, rows, || sound.get_presets(), |v| sound.set_presets(v)));

    let quick: Vec<PresetRow> = favorites
        .iter()
        .take(5)
        .filter_map(|id| app.preset(id))
        .map(|p| row(&p, true, current == Some(p.id.as_str()), false))
        .collect();
    FAVORITE_ROWS.with(|m| bind(m, quick, || sound.get_favorites(), |v| sound.set_favorites(v)));
    let open = ORDER_OPEN.with(|o| *o.borrow());
    if open {
        let all: Vec<PresetRow> = favorites
            .iter()
            .filter_map(|id| app.preset(id))
            .map(|p| row(&p, true, current == Some(p.id.as_str()), false))
            .collect();
        ALL_FAVORITE_ROWS.with(|m| bind(m, all, || sound.get_all_favorites(), |v| sound.set_all_favorites(v)));
    }
    sound.set_order_open(open);

    // Швидке перемикання: що буде попереднім і наступним.
    let base = app.cycle_base(current, &favorites);
    let neighbour = |delta: i32| -> SharedString {
        switch::step(&favorites, base.as_deref(), delta).map(|id| app.name_of(id)).unwrap_or_default().into()
    };
    let position = switch::position(&favorites, base.as_deref()).unwrap_or(0);
    sound.set_prev_name(neighbour(-1));
    sound.set_next_name(neighbour(1));
    sound.set_current_name(current.map(|id| app.name_of(id)).unwrap_or_else(|| "—".into()).into());
    sound.set_compare_name(app.compare_with().map(|id| app.name_of(&id)).unwrap_or_default().into());
    sound.set_fav_index(position as i32);
    sound.set_fav_count(favorites.len() as i32);
    sound.set_fav_label(
        match (position, favorites.len()) {
            (_, 0) => String::new(),
            (0, count) => format!("— {} {count}", i18n::t("quick.of")),
            (pos, count) => format!("{pos} {} {count}", i18n::t("quick.of")),
        }
        .into(),
    );

    sound.set_engine_found(engine.is_some());
    sound.set_engine_writable(engine.as_ref().is_some_and(|e| e.writable()));
    // Систему про пристрої питаємо лише там, де їх показують.
    if page() == "sound" {
        let row = app.device_row();
        sound.set_device_text(row.text.into());
        sound.set_device_pinned(row.pinned);
        sound.set_device_can_pin(row.can_pin);
        sound.set_devices_note(row.any_pinned);
    }
    sound.set_managed(current.is_some());
    sound.set_bypassed(current == Some(FLAT));

    let ok = app.hotkeys_ok();
    let combos = [
        ("keys.next", &settings.sound.hotkey_next, ok[0]),
        ("keys.prev", &settings.sound.hotkey_prev, ok[1]),
        ("keys.bypass", &settings.sound.hotkey_bypass, ok[2]),
        ("keys.compare", &settings.sound.hotkey_compare, ok[3]),
    ];
    let hotkeys: Vec<HotkeyRow> = combos
        .into_iter()
        .map(|(label, combo, ok)| {
            let keys: Vec<SharedString> = match hotkey::parse(combo) {
                Ok(combo) => combo.parts().into_iter().map(SharedString::from).collect(),
                Err(_) => vec!["?".into()],
            };
            HotkeyRow { label: i18n::t(label).into(), keys: ModelRc::new(VecModel::from(keys)), ok }
        })
        .collect();
    sound.set_hotkeys(ModelRc::new(VecModel::from(hotkeys)));
    sound.set_hotkeys_enabled(settings.sound.hotkeys_enabled);
    sound.set_capturing(editor::capturing());
    sound.set_keys_status(editor::keys_status().into());

    // У режимі редагування велика картка показує чернетку, а не вибраний пресет.
    editor::sync(ui);

    match page().as_str() {
        "home" => home::fill(ui),
        "clean" => cleanpage::fill(ui),
        "startup" => startpage::fill(ui),
        "tweaks" => tweakpage::fill(ui),
        "play" => playpage::fill(ui),
        "procs" => procpage::fill(ui),
        _ => {}
    }
}

/// Службовий режим `--screenshot <файл.png>`: показує вікно, зберігає його знімок і виходить.
/// `OPTI_SCREENSHOT_EDIT=<id>` — перед знімком відкрити редактор для цього пресета
/// (`new` — новий пресет), щоб перевіряти вигляд редактора.
pub fn screenshot(path: &str) -> Result<(), Box<dyn std::error::Error>> {
    show();
    // OPTI_SCREENSHOT_SIZE=<ширина>x<висота> — знімок вікна іншого розміру (логічні пікселі),
    // щоб перевіряти, як сторінки поводяться у вузькому чи низькому вікні.
    if let Some((w, h)) = std::env::var("OPTI_SCREENSHOT_SIZE")
        .ok()
        .and_then(|v| v.split_once('x').and_then(|(w, h)| Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?))))
    {
        if let Some(ui) = window() {
            ui.window().set_size(slint::LogicalSize::new(w, h));
        }
    }
    if let Ok(id) = std::env::var("OPTI_SCREENSHOT_EDIT") {
        let weak = window().map(|ui| ui.as_weak());
        slint::Timer::single_shot(Duration::from_millis(200), move || {
            if id == "new" {
                editor::start_new()
            } else {
                editor::start(&id)
            }
            if let Some(weak) = &weak {
                set_draft_name(weak);
            }
        });
    }
    let path = path.to_string();
    // OPTI_SCREENSHOT_DELAY=<мс> — почекати довше, щоб Головна встигла накопичити графік.
    let delay = std::env::var("OPTI_SCREENSHOT_DELAY").ok().and_then(|v| v.parse().ok()).unwrap_or(700);
    slint::Timer::single_shot(Duration::from_millis(delay), move || {
        if let Some(Ok(buffer)) = window().map(|ui| ui.window().take_snapshot()) {
            if let Err(error) = save_png(&path, &buffer) {
                eprintln!("знімок не збережено: {error}");
            }
        }
        let _ = slint::quit_event_loop();
    });
    slint::run_event_loop_until_quit()?;
    Ok(())
}

fn save_png(
    path: &str,
    buffer: &slint::SharedPixelBuffer<slint::Rgba8Pixel>,
) -> Result<(), Box<dyn std::error::Error>> {
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut encoder = png::Encoder::new(file, buffer.width(), buffer.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(buffer.as_bytes())?;
    Ok(())
}
