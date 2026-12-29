//! Сторінка «Ігри та сцени»: сцени, ігровий режим, журнал ігор, редактор сцени.

use crate::keycapture;
use crate::models::bind;
use crate::{play, state};
use crate::{AppRow, Choice, GameRow, MainWindow, Play, RuleRow, SceneTile};
use opti_core::audio::{Preset, FLAT};
use opti_core::play::games::normalize;
use opti_core::play::{rules, scenes, AppRule, GameLog, Power, Scene, When};
use opti_core::{hotkey, i18n, listview, system::format};
use opti_win::{dialogs, procs};
use slint::{ComponentHandle, Model, VecModel};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Default)]
struct Page {
    /// Чернетка сцени в редакторі.
    draft: Option<Scene>,
    /// Для чого відкрито вибір пресета: "game", "scene", "rule:<шлях>" або "" (закрито).
    picker: String,
    rules_open: bool,
    /// Запущені програми для вибору; `None` — список закрито.
    running: Option<Vec<String>>,
}

thread_local! {
    static PAGE: RefCell<Page> = RefCell::new(Page::default());
    static SCENES: Rc<VecModel<SceneTile>> = Rc::new(VecModel::default());
    static GAMES: Rc<VecModel<GameRow>> = Rc::new(VecModel::default());
    static CANDIDATES: Rc<VecModel<GameRow>> = Rc::new(VecModel::default());
    static EXCLUDED: Rc<VecModel<GameRow>> = Rc::new(VecModel::default());
    static CHOICES: Rc<VecModel<Choice>> = Rc::new(VecModel::default());
    static APPS: Rc<VecModel<AppRow>> = Rc::new(VecModel::default());
    static RULES: Rc<VecModel<RuleRow>> = Rc::new(VecModel::default());
    static RULES_PREVIEW: Rc<VecModel<RuleRow>> = Rc::new(VecModel::default());
    static RULES_SHOWN: Rc<VecModel<RuleRow>> = Rc::new(VecModel::default());
    static RUNNING: Rc<VecModel<AppRow>> = Rc::new(VecModel::default());
    /// Назви програм за шляхом: опис файлу читається з диска, тож не на кожне оновлення.
    static NAMES: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
    /// A scene clicked in the window and shown on (`true`) or off at once, while it is still
    /// being switched: the sound and the power plan take a moment (`play::toggle_scene`).
    static CLICKED: RefCell<Option<(String, bool)>> = const { RefCell::new(None) };
    /// Clicks on scenes so far: only the last click's switch clears `CLICKED`.
    static CLICKS: Cell<u64> = const { Cell::new(0) };
}

/// Whether a scene tile shows on and "turned on by a program", given the click being switched.
fn shown_state(id: &str, active: bool, by_app: bool, clicked: &Option<(String, bool)>) -> (bool, bool) {
    match clicked {
        Some((scene, on)) if scene == id => (*on, by_app && *on),
        // One scene at a time: the clicked one being turned on turns the others off.
        Some((_, true)) => (false, false),
        _ => (active, by_app),
    }
}

/// Shows the clicked scene on the tiles at once, without a whole refresh of the window.
fn show_clicked(ui: &MainWindow) {
    let clicked = CLICKED.with(|c| c.borrow().clone());
    let model = ui.global::<Play>().get_scenes();
    for i in 0..model.row_count() {
        let Some(mut tile) = model.row_data(i) else { continue };
        let (active, by_app) = shown_state(&tile.id, tile.active, tile.by_app, &clicked);
        if (active, by_app) != (tile.active, tile.by_app) {
            tile.active = active;
            tile.by_app = by_app;
            model.set_row_data(i, tile);
        }
    }
}

/// Пресети для вибору: як на вкладці «Вивід», без мікрофонних. Уже вибраний лишається в списку,
/// хоч який: видно, що стоїть, і його можна замінити.
fn choosable<'a>(presets: &'a [Preset], selected: Option<&'a str>) -> impl Iterator<Item = &'a Preset> {
    presets.iter().filter(move |p| state::listed(state::TAB_OUTPUT, p) || selected == Some(p.id.as_str()))
}

fn app_name(path: &str) -> String {
    NAMES.with(|n| n.borrow_mut().entry(normalize(path)).or_insert_with(|| play::title_of(path)).clone())
}

/// Змінює правила, зберігає й одразу застосовує.
fn change_rules(f: impl FnOnce(&mut Vec<AppRule>)) {
    state::app().update_settings(|s| f(&mut s.auto.rules));
    play::auto_changed();
    crate::ui::refresh();
}

/// Додає програму й одразу відкриває вибір пресета для неї.
fn add_rule(path: String) {
    // Правило вже є, хоч і зі старою текою версії: вибір відкриваємо саме для нього.
    let existing = rules::find(&state::app().settings().auto.rules, &path).map(|r| r.path.clone());
    if existing.is_none() {
        // Для початку — пресет, що грає зараз (якщо це не «без обробки»), а не чернетка редактора.
        let preset = state::app()
            .engine()
            .and_then(|e| e.settled().ok().flatten())
            .filter(|id| id != FLAT)
            .unwrap_or_else(|| "balanced".to_string());
        state::app().update_settings(|s| s.auto.rules.push(AppRule { path: path.clone(), preset, when: When::Front }));
        play::auto_changed();
    }
    with(|p| {
        p.running = None;
        p.picker = format!("rule:{}", existing.unwrap_or(path));
    });
    crate::ui::refresh();
}

fn with<R>(f: impl FnOnce(&mut Page) -> R) -> R {
    PAGE.with(|p| f(&mut p.borrow_mut()))
}

const EXE_FILTER: &[(&str, &str)] = &[("*.exe", "*.exe")];

pub fn connect(ui: &MainWindow) {
    let play_ui = ui.global::<Play>();
    // The sound and the power plan take a moment: not on the window thread. The tile shows the
    // click at once and the real state once the switch is done.
    play_ui.on_toggle_scene(|id| {
        let on = play::active_scene().as_deref() != Some(id.as_str());
        let click = CLICKS.with(|c| {
            c.set(c.get() + 1);
            c.get()
        });
        CLICKED.with(|c| *c.borrow_mut() = Some((id.to_string(), on)));
        if let Some(ui) = crate::ui::window() {
            show_clicked(&ui);
        }
        std::thread::spawn(move || {
            play::toggle_scene(&id);
            let _ = slint::invoke_from_event_loop(move || {
                if CLICKS.with(Cell::get) == click {
                    CLICKED.with(|c| *c.borrow_mut() = None);
                }
                crate::ui::refresh();
            });
        });
    });
    play_ui.on_edit_scene(|id| {
        let scene = state::app().settings().scenes.iter().find(|s| s.id == id.as_str()).cloned();
        with(|p| p.draft = scene);
        crate::ui::refresh();
    });
    play_ui.on_set_enabled(|on| {
        play::set_enabled(on);
        crate::ui::refresh();
    });
    play_ui.on_set_option(|key, on| {
        state::app().update_settings(|s| match key.as_str() {
            "priority" => s.game.priority = on,
            "background" => s.game.background = on,
            "power" => s.game.power = on,
            "osd" => s.game.osd = on,
            _ => {}
        });
        crate::ui::refresh();
    });
    play_ui.on_open_picker(|target| {
        with(|p| p.picker = target.to_string());
        crate::ui::refresh();
    });
    play_ui.on_close_picker(|| {
        with(|p| p.picker.clear());
        crate::ui::refresh();
    });
    play_ui.on_pick(|id| {
        let sound = (!id.is_empty()).then(|| id.to_string());
        let target = with(|p| std::mem::take(&mut p.picker));
        if let Some(path) = target.strip_prefix("rule:") {
            if let Some(preset) = sound {
                let path = normalize(path);
                change_rules(|rules| {
                    if let Some(r) = rules.iter_mut().find(|r| normalize(&r.path) == path) {
                        r.preset = preset;
                    }
                });
            }
        } else if target == "game" {
            state::app().update_settings(|s| s.game.sound = sound);
        } else {
            with(|p| {
                if let Some(d) = p.draft.as_mut() {
                    d.sound = sound;
                }
            });
        }
        crate::ui::refresh();
    });
    play_ui.on_edit_power_set(|key| {
        with(|p| {
            if let Some(d) = p.draft.as_mut() {
                d.power = Power::from_key(&key);
            }
        });
        crate::ui::refresh();
    });
    play_ui.on_edit_add_app(|| {
        // Діалог модальний — у власному потоці, щоб вікно не застрягало.
        std::thread::spawn(|| {
            let Some(path) = dialogs::open_file(EXE_FILTER) else { return };
            let path = path.to_string_lossy().into_owned();
            let _ = slint::invoke_from_event_loop(move || {
                with(|p| {
                    if let Some(d) = p.draft.as_mut() {
                        let low = path.to_lowercase();
                        if !d.apps.iter().any(|a| a.to_lowercase() == low) {
                            d.apps.push(path);
                        }
                    }
                });
                crate::ui::refresh();
            });
        });
    });
    play_ui.on_edit_remove_app(|path| {
        with(|p| {
            if let Some(d) = p.draft.as_mut() {
                d.apps.retain(|a| a.as_str() != path.as_str());
            }
        });
        crate::ui::refresh();
    });
    play_ui.on_set_pin_enabled(|on| {
        state::app().update_settings(|s| s.pin.enabled = on);
        // While another combination is being entered all are unregistered; the capture restores them.
        if !keycapture::active() {
            state::app().register_hotkeys();
        }
        crate::ui::refresh();
    });
    play_ui.on_edit_reset(|| {
        with(|p| {
            if let Some(d) = p.draft.as_mut() {
                if let Some(default) = scenes::defaults().into_iter().find(|s| s.id == d.id) {
                    d.sound = default.sound;
                    d.power = default.power;
                }
            }
        });
        crate::ui::refresh();
    });
    play_ui.on_edit_cancel(|| {
        with(|p| {
            p.draft = None;
            p.picker.clear();
        });
        crate::ui::refresh();
    });
    play_ui.on_edit_save(|| {
        let Some(mut draft) = with(|p| p.draft.take()) else {
            return;
        };
        drop_deleted_sound(&mut draft);
        let id = draft.id.clone();
        state::app().update_settings(|s| {
            if let Some(slot) = s.scenes.iter_mut().find(|sc| sc.id == id) {
                // The combination is not the editor's (the hotkeys window changes it): the saved one stays.
                draft.hotkey = slot.hotkey.take();
                *slot = draft;
            }
        });
        // A changed active scene is turned on again so the new sound, power and screen apply; the
        // screen may take a second to switch, so not on the window thread.
        std::thread::spawn(move || {
            play::reapply_scene(&id);
            play::sync_watcher();
            crate::ui::request_fill();
        });
        crate::ui::refresh();
    });
    play_ui.on_confirm_game(|path| {
        let path = path.to_string();
        state::app().update_settings(|s| {
            s.game.excluded.retain(|p| !p.eq_ignore_ascii_case(&path));
            if !s.game.extra.iter().any(|p| p.eq_ignore_ascii_case(&path)) {
                s.game.extra.push(path.clone());
            }
        });
        let title = play::title_of(&path);
        let _ = GameLog::update(&play::games_path(), |log| {
            log.confirm(&path, &title, play::now());
            true
        });
        crate::ui::refresh();
    });
    // «Не гра»: і для схожих на гру, і для помилково розпізнаних ігор у списку.
    let reject = |path: slint::SharedString| {
        let path = path.to_string();
        state::app().update_settings(|s| {
            s.game.extra.retain(|p| !p.eq_ignore_ascii_case(&path));
            if !s.game.excluded.iter().any(|p| p.eq_ignore_ascii_case(&path)) {
                s.game.excluded.push(path.clone());
            }
        });
        let _ = GameLog::update(&play::games_path(), |log| {
            log.forget(&path);
            true
        });
        // Гра, що йде зараз: інакше після закриття вона повернулася б у список. Звук і живлення
        // міняються не миттєво — не в потоці вікна.
        std::thread::spawn(move || play::drop_game(&path));
        crate::ui::refresh();
    };
    play_ui.on_reject_game(reject);
    play_ui.on_forget_game(reject);
    play_ui.on_end_game(|| {
        std::thread::spawn(play::end_game);
    });
    play_ui.on_add_game(|| {
        std::thread::spawn(|| {
            let Some(path) = dialogs::open_file(EXE_FILTER) else { return };
            let path = path.to_string_lossy().into_owned();
            let title = play::title_of(&path);
            let _ = slint::invoke_from_event_loop(move || {
                state::app().update_settings(|s| {
                    s.game.excluded.retain(|p| !p.eq_ignore_ascii_case(&path));
                    if !s.game.extra.iter().any(|p| p.eq_ignore_ascii_case(&path)) {
                        s.game.extra.push(path.clone());
                    }
                });
                let _ = GameLog::update(&play::games_path(), |log| {
                    log.confirm(&path, &title, play::now());
                    true
                });
                crate::ui::refresh();
            });
        });
    });

    // ---------------------------------------------------------- звук за програмами
    play_ui.on_set_auto_enabled(|on| {
        state::app().update_settings(|s| s.auto.enabled = on);
        play::auto_changed();
        crate::ui::refresh();
    });
    play_ui.on_set_auto_over_scenes(|on| {
        state::app().update_settings(|s| s.auto.over_scenes = on);
        // Turned on during a scene or game: the rule of the current window applies right away.
        play::auto_changed();
        crate::ui::refresh();
    });
    play_ui.on_open_rules(|| {
        with(|p| p.rules_open = true);
        crate::ui::refresh();
    });
    play_ui.on_close_rules(|| {
        with(|p| {
            p.rules_open = false;
            p.running = None;
        });
        if let Some(ui) = crate::ui::window() {
            ui.global::<Play>().set_rules_query("".into());
        }
        crate::ui::refresh();
    });
    play_ui.on_rules_filter_changed(crate::ui::refresh);
    play_ui.on_rule_toggle_when(|path| {
        let path = normalize(&path);
        change_rules(|rules| {
            if let Some(r) = rules.iter_mut().find(|r| normalize(&r.path) == path) {
                r.when = if r.when == When::Front { When::Running } else { When::Front };
            }
        });
    });
    play_ui.on_rule_remove(|path| {
        let path = normalize(&path);
        change_rules(|rules| rules.retain(|r| normalize(&r.path) != path));
    });
    play_ui.on_rule_move(|path, to| {
        let path = normalize(&path);
        // While searching, `to` is a place in the shown rows: the rule lands where that row is.
        let query = crate::ui::window().map(|ui| ui.global::<Play>().get_rules_query().to_string()).unwrap_or_default();
        change_rules(|rules| {
            let to = full_index(rules, &query, to.max(0) as usize);
            if let Some(from) = rules.iter().position(|r| normalize(&r.path) == path) {
                let rule = rules.remove(from);
                rules.insert(to.min(rules.len()), rule);
            }
        });
    });
    play_ui.on_open_running(|| {
        // Перелік вікон — у фоні: так вікно не підвисає. Програми, що вже мають правило, не показуємо.
        let taken: Vec<String> = state::app().settings().auto.rules.iter().map(|r| r.path.clone()).collect();
        std::thread::spawn(move || {
            let apps: Vec<String> =
                procs::windowed().into_iter().filter(|p| !taken.iter().any(|t| rules::same_app(t, p))).collect();
            let _ = slint::invoke_from_event_loop(move || {
                with(|p| p.running = Some(apps));
                crate::ui::refresh();
            });
        });
    });
    play_ui.on_close_running(|| {
        with(|p| p.running = None);
        crate::ui::refresh();
    });
    play_ui.on_add_rule(|path| add_rule(path.to_string()));
    play_ui.on_add_rule_file(|| {
        std::thread::spawn(|| {
            let Some(path) = dialogs::open_file(EXE_FILTER) else { return };
            let path = path.to_string_lossy().into_owned();
            let _ = slint::invoke_from_event_loop(move || add_rule(path));
        });
    });
}

/// Whether the rules search shows this rule: program name, path or preset.
fn rule_matches(r: &RuleRow, query: &str) -> bool {
    listview::matches(query, &[r.name.as_str(), r.path.as_str(), r.preset.as_str()])
}

/// The place in the whole list of the row at `shown` among the rows the search shows (past the
/// last shown row — the end). Without a search the two are the same.
fn full_index(rules: &[AppRule], query: &str, shown: usize) -> usize {
    if query.trim().is_empty() {
        return shown;
    }
    let matching = rules.iter().map(|r| {
        let name = app_name(&r.path);
        let preset = state::app().name_of(&r.preset);
        listview::matches(query, &[name.as_str(), r.path.as_str(), preset.as_str()])
    });
    nth_shown(matching, shown).unwrap_or(rules.len())
}

/// The place in the whole list of the `shown`-th row the search shows; `None` — past the last one.
fn nth_shown(matching: impl IntoIterator<Item = bool>, shown: usize) -> Option<usize> {
    matching.into_iter().enumerate().filter(|(_, m)| *m).map(|(i, _)| i).nth(shown)
}

/// Пресет чернетки сцени могли видалити на сторінці «Звук», поки редактор лишався відкритим:
/// тоді звук сцени — «не змінювати», а не ідентифікатор неіснуючого пресета.
fn drop_deleted_sound(draft: &mut Scene) {
    // Файл, який зараз зайнято, — ще не видалений.
    if draft.sound.as_deref().is_some_and(|id| matches!(state::app().preset_exists(id), Ok(false))) {
        draft.sound = None;
    }
}

/// Назва пресета; того, чий файл був зайнятий на старті, бібліотека дочитує тепер.
fn preset_name(id: &str) -> String {
    let _ = state::app().preset_exists(id);
    state::app().name_of(id)
}

fn sound_name(id: Option<&str>) -> String {
    id.map(preset_name).unwrap_or_else(|| i18n::t("play.keep_sound"))
}

/// Назва схеми; `short` — для вузьких плиток сцен.
fn power_name(p: Power, short: bool, schemes: &play::Schemes) -> String {
    let name = i18n::t(&format!("power.{}{}", if short { "short." } else { "" }, p.key()));
    if play::power_available(p, schemes) {
        name
    } else {
        format!("{name} · {}", i18n::t("play.unavailable"))
    }
}

fn letter(title: &str) -> String {
    title.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into())
}

pub fn fill(ui: &MainWindow) {
    let settings = state::app().settings().clone();
    let snap = play::snapshot();
    let now = play::now();
    let page = PAGE.with(|p| {
        let p = p.borrow();
        (p.draft.clone(), p.picker.clone())
    });
    let play_ui = ui.global::<Play>();
    let sound = state::app().sound_available();
    play_ui.set_sound_available(sound);
    let schemes = play::available_schemes();

    let clicked = CLICKED.with(|c| c.borrow().clone());
    let tiles: Vec<SceneTile> = settings
        .scenes
        .iter()
        .map(|s| {
            let active = snap.scene.as_ref().filter(|a| a.id == s.id);
            let (active, by_app) =
                shown_state(&s.id, active.is_some(), active.is_some_and(|a| a.by_app.is_some()), &clicked);
            SceneTile {
                id: s.id.as_str().into(),
                name: play::scene_name(s).into(),
                sound: if sound { sound_name(s.sound.as_deref()) } else { String::new() }.into(),
                power: power_name(s.power, true, &schemes).into(),
                apps: s.apps.len() as i32,
                active,
                by_app,
            }
        })
        .collect();
    SCENES.with(|m| bind(m, tiles, || play_ui.get_scenes(), |v| play_ui.set_scenes(v)));

    let log = GameLog::load(&play::games_path()).unwrap_or_default();
    let games: Vec<GameRow> = log
        .recent()
        .into_iter()
        .map(|r| GameRow {
            path: r.path.as_str().into(),
            title: r.title.as_str().into(),
            letter: letter(&r.title).into(),
            detail: if r.sessions == 0 {
                i18n::t("play.never").into()
            } else {
                format!(
                    "{} · {} {}",
                    format::ago(now.saturating_sub(r.last)),
                    i18n::t("play.total"),
                    format::duration(r.seconds)
                )
                .into()
            },
        })
        .collect();
    GAMES.with(|m| bind(m, games, || play_ui.get_games(), |v| play_ui.set_games(v)));
    let candidates: Vec<GameRow> = log
        .candidates()
        .into_iter()
        .map(|r| GameRow {
            path: r.path.as_str().into(),
            title: r.title.as_str().into(),
            letter: letter(&r.title).into(),
            detail: format!("{} · {}", i18n::t("play.fullscreen"), format::ago(now.saturating_sub(r.last))).into(),
        })
        .collect();
    CANDIDATES.with(|m| bind(m, candidates, || play_ui.get_candidates(), |v| play_ui.set_candidates(v)));

    let excluded: Vec<GameRow> = settings
        .game
        .excluded
        .iter()
        .map(|path| {
            let title = app_name(path);
            GameRow {
                path: path.as_str().into(),
                letter: letter(&title).into(),
                title: title.into(),
                detail: path.as_str().into(),
            }
        })
        .collect();
    EXCLUDED.with(|m| bind(m, excluded, || play_ui.get_excluded(), |v| play_ui.set_excluded(v)));

    let g = &settings.game;
    play_ui.set_enabled(g.enabled);
    play_ui.set_priority(g.priority);
    play_ui.set_background(g.background);
    play_ui.set_power(g.power);
    play_ui.set_osd(g.osd);
    play_ui.set_power_available(play::power_available(Power::High, &schemes));
    play_ui.set_game_sound(sound_name(g.sound.as_deref()).into());
    match &snap.game {
        Some(session) => {
            let played = now.saturating_sub(session.started);
            let mut parts = vec![if played < 60 { i18n::t("ago.now") } else { format::duration(played) }];
            if session.raised.is_some() {
                parts.push(i18n::t("play.did.priority"));
            }
            if !session.lowered.is_empty() {
                parts.push(i18n::t("play.did.background").replace("{n}", &session.lowered.len().to_string()));
            }
            if session.undo.power.is_some() {
                parts.push(i18n::t("play.did.power"));
            }
            if let Some(change) = &session.undo.sound {
                parts.push(sound_name(change.after.as_deref()));
            }
            play_ui.set_now_title(session.title.as_str().into());
            play_ui.set_now_detail(parts.join(" · ").into());
        }
        None => {
            play_ui.set_now_title("".into());
            play_ui.set_now_detail("".into());
        }
    }

    // "Always on top".
    let pin = &settings.pin;
    let pin_keys = crate::keyspage::parts(&pin.hotkey);
    play_ui.set_pin_enabled(pin.enabled);
    play_ui.set_pin_keys(slint::ModelRc::new(VecModel::from(pin_keys)));
    // Another program took the saved combination — say so until it is changed.
    let pin_status =
        if pin.enabled && !state::app().pin_hotkey_ok() { i18n::t("play.edit.hotkey_busy") } else { String::new() };
    play_ui.set_pin_status(pin_status.into());

    let (mut draft, picker) = page;
    if let Some(d) = draft.as_mut() {
        drop_deleted_sound(d);
    }
    match &draft {
        Some(d) => {
            play_ui.set_edit_id(d.id.as_str().into());
            play_ui.set_edit_name(play::scene_name(d).into());
            play_ui.set_edit_sound(sound_name(d.sound.as_deref()).into());
            play_ui.set_edit_power(d.power.key().into());
            // The saved combination: the hotkeys window may have changed it while the editor was open.
            let saved = settings.scenes.iter().find(|s| s.id == d.id).and_then(|s| s.hotkey.clone());
            let keys: Vec<slint::SharedString> = match saved.as_deref().map(hotkey::parse) {
                Some(Ok(combo)) => combo.parts().into_iter().map(Into::into).collect(),
                Some(Err(_)) => vec!["?".into()],
                None => Vec::new(),
            };
            play_ui.set_edit_hotkey_keys(slint::ModelRc::new(VecModel::from(keys)));
            // Збережену комбінацію зайняла інша програма — кажемо про це, поки її не змінили.
            let status = if saved.is_some() && !state::app().scene_hotkey_ok(&d.id) {
                i18n::t("play.edit.hotkey_busy")
            } else {
                String::new()
            };
            play_ui.set_edit_hotkey_status(status.into());
            let apps: Vec<AppRow> =
                d.apps.iter().map(|a| AppRow { path: a.as_str().into(), name: play::title_of(a).into() }).collect();
            APPS.with(|m| bind(m, apps, || play_ui.get_edit_apps(), |v| play_ui.set_edit_apps(v)));
        }
        None => {
            play_ui.set_edit_id("".into());
        }
    }

    // Звук за програмами.
    let now_rule = play::auto_now();
    let rules: Vec<RuleRow> = settings
        .auto
        .rules
        .iter()
        .map(|r| {
            let name = app_name(&r.path);
            RuleRow {
                path: r.path.as_str().into(),
                letter: letter(&name).into(),
                name: name.into(),
                preset: preset_name(&r.preset).into(),
                running: r.when == When::Running,
                active: now_rule.as_ref().is_some_and(|(path, _)| normalize(path) == normalize(&r.path)),
            }
        })
        .collect();
    let preview: Vec<RuleRow> = rules.iter().take(2).cloned().collect();
    let query = play_ui.get_rules_query().to_string();
    let shown: Vec<RuleRow> = rules.iter().filter(|r| rule_matches(r, &query)).cloned().collect();
    let not_found = if !rules.is_empty() && shown.is_empty() {
        i18n::tv("list.not_found", &[("query", query.trim())])
    } else {
        String::new()
    };
    play_ui.set_rules_not_found(not_found.into());
    RULES_SHOWN.with(|m| bind(m, shown, || play_ui.get_rules_shown(), |v| play_ui.set_rules_shown(v)));
    RULES.with(|m| bind(m, rules, || play_ui.get_rules(), |v| play_ui.set_rules(v)));
    RULES_PREVIEW.with(|m| bind(m, preview, || play_ui.get_rules_preview(), |v| play_ui.set_rules_preview(v)));
    play_ui.set_auto_enabled(settings.auto.enabled);
    play_ui.set_auto_over_scenes(settings.auto.over_scenes);
    play_ui.set_auto_now(
        now_rule
            .map(|(path, preset)| {
                format!("{} {} · {}", i18n::t("auto.now"), app_name(&path), state::app().name_of(&preset))
            })
            .unwrap_or_else(|| if play::auto_paused() { i18n::t("auto.paused") } else { String::new() })
            .into(),
    );
    let (rules_open, running) = PAGE.with(|p| {
        let p = p.borrow();
        (p.rules_open, p.running.clone())
    });
    play_ui.set_rules_open(rules_open);
    if let Some(list) = &running {
        let apps: Vec<AppRow> =
            list.iter().map(|path| AppRow { path: path.as_str().into(), name: app_name(path).into() }).collect();
        RUNNING.with(|m| bind(m, apps, || play_ui.get_running_apps(), |v| play_ui.set_running_apps(v)));
    }
    play_ui.set_running_open(running.is_some());

    // Спершу список і позиція, потім відкриття: щоб вікно вибору одразу мало що прокручувати.
    if !picker.is_empty() {
        let rule_target = picker.strip_prefix("rule:").map(normalize);
        let selected = match &rule_target {
            Some(path) => settings.auto.rules.iter().find(|r| normalize(&r.path) == *path).map(|r| r.preset.clone()),
            None if picker == "game" => g.sound.clone(),
            None => draft.and_then(|d| d.sound),
        };
        let app = state::app();
        // Для правила програми «не змінювати» не має сенсу — лише конкретний пресет.
        let mut choices = if rule_target.is_some() {
            Vec::new()
        } else {
            vec![Choice { id: "".into(), name: i18n::t("play.keep_sound").into(), selected: selected.is_none() }]
        };
        choices.extend(choosable(app.library().all(), selected.as_deref()).map(|p| Choice {
            id: p.id.as_str().into(),
            name: app.preset_name(p).into(),
            selected: selected.as_deref() == Some(p.id.as_str()),
        }));
        let index = choices.iter().position(|c| c.selected).unwrap_or(0);
        play_ui.set_choice_index(index as i32);
        CHOICES.with(|m| bind(m, choices, || play_ui.get_choices(), |v| play_ui.set_choices(v)));
    }
    play_ui.set_picker(picker.as_str().into());
}

#[cfg(test)]
mod tests {
    use super::{choosable, drop_deleted_sound, nth_shown, shown_state, sound_name};
    use crate::state;
    use opti_core::audio::{library, Library, Preset, FLAT};
    use opti_core::play::{Power, Scene};

    #[test]
    fn a_scene_loses_only_a_sound_that_is_really_deleted() {
        use std::os::windows::fs::OpenOptionsExt;
        let presets = state::use_test_data_dir().join("presets");
        let mut draft = Scene {
            id: "work".into(),
            name: None,
            sound: Some("custom_716".into()),
            power: Power::Keep,
            apps: Vec::new(),
            hotkey: None,
        };
        // Бібліотеку вже прочитано: пресета в ній немає, бо його файл був зайнятий.
        assert!(state::app().preset("custom_716").is_none());
        let preset = Preset::from_apo("custom_716", "Мій звук", "Preamp: -2 dB").expect("пресет");
        let path = library::save_custom(&presets, &preset, true).expect("запис");
        let busy = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).expect("замок");
        drop_deleted_sound(&mut draft);
        assert_eq!(draft.sound.as_deref(), Some("custom_716"), "зайнятий — не видалений");
        drop(busy);
        assert_eq!(sound_name(draft.sound.as_deref()), "Мій звук");
        drop_deleted_sound(&mut draft);
        assert_eq!(draft.sound.as_deref(), Some("custom_716"));
        std::fs::remove_file(&path).expect("видалення");
        draft.sound = Some("custom_404".into());
        drop_deleted_sound(&mut draft);
        assert_eq!(draft.sound, None, "видалений");
    }

    #[test]
    fn mic_presets_are_not_offered_unless_one_is_already_set() {
        let library = Library::builtin();
        let ids = |selected| choosable(library.all(), selected).map(|p| p.id.as_str()).collect::<Vec<_>>();
        let offered = ids(Some("voice"));
        assert!(offered.contains(&FLAT) && offered.contains(&"voice"));
        assert!(!offered.contains(&"mic_quiet") && !offered.contains(&"mic_clean"), "{offered:?}");
        assert_eq!(ids(None), offered);
        let set = ids(Some("mic_quiet"));
        assert!(set.contains(&"mic_quiet") && !set.contains(&"mic_clean"), "{set:?}");
    }

    #[test]
    fn a_shown_row_maps_to_its_place_in_the_whole_list() {
        // Rows 0, 2 and 4 are shown: the shown places 0, 1, 2 are those; past them — none (the end).
        let matching = [true, false, true, false, true];
        assert_eq!(nth_shown(matching, 0), Some(0));
        assert_eq!(nth_shown(matching, 1), Some(2));
        assert_eq!(nth_shown(matching, 2), Some(4));
        assert_eq!(nth_shown(matching, 3), None);
        assert_eq!(nth_shown([false, false], 0), None);
    }

    #[test]
    fn a_clicked_scene_shows_its_new_state_and_turns_the_others_off() {
        let on = Some(("work".to_string(), true));
        assert_eq!(shown_state("work", false, false, &on), (true, false));
        assert_eq!(shown_state("game", true, true, &on), (false, false));
        let off = Some(("work".to_string(), false));
        assert_eq!(shown_state("work", true, true, &off), (false, false));
        // Turning one scene off leaves the others as they are.
        assert_eq!(shown_state("game", false, false, &off), (false, false));
        assert_eq!(shown_state("game", true, true, &None), (true, true));
    }
}
