//! Ігровий режим і сцени — фонова частина. Живе в процесі трея й не залежить від вікна.
//!
//! Нічого не опитує: потік стеження (`opti_win::watch`) повідомляє, коли змінюється
//! активне вікно і коли завершується гра. Усе змінене записується в `play.json`, тож
//! навіть після збою Opti наступний запуск поверне пріоритети, звук і живлення.

use crate::state::{self, Action};
use opti_core::fsutil::{load_json_patiently, Load};
use opti_core::play::games::{self, library_title, Lists, Verdict, BACKGROUND};
use opti_core::play::rules;
use opti_core::play::session::{ABOVE_NORMAL, BELOW_NORMAL, NORMAL};
use opti_core::play::{AutoSession, Change, GameLog, GameSession, PlayState, Power, Priority, SceneSession, Undo};
use opti_core::{i18n, system::format};
use opti_win::procs;
use opti_win::watch::{Event, Watcher};
use std::cell::Cell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
// У тестах звук і живлення фальшиві: справжню схему живлення й Equalizer APO не чіпаємо.
#[cfg(not(test))]
use opti_win::power;
#[cfg(test)]
use tests::{power, sound_now, switch_sound};

struct Runtime {
    state: PlayState,
    watcher: Option<Watcher>,
}

/// Opti завершується: нічого нового не вмикаємо й стеження не відновлюємо.
static CLOSING: AtomicBool = AtomicBool::new(false);

static RT: OnceLock<Mutex<Runtime>> = OnceLock::new();

fn rt() -> MutexGuard<'static, Runtime> {
    RT.get_or_init(|| Mutex::new(Runtime { state: load_state(), watcher: None }))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// Стан із попереднього сеансу. Зайнятий файл читаємо ще кілька разів: порожній стан у пам'яті
/// при першому ж збереженні затер би те, що треба повернути після незавершеної гри.
fn load_state() -> PlayState {
    match load_json_patiently(&state_path()) {
        Load::Ok(state) => state,
        Load::Missing => PlayState::default(),
        Load::Broken => {
            state::log("play: play.json could not be read at startup, starting empty");
            PlayState::default()
        }
    }
}

/// Дії ігрового режиму, сцен і правил виконуються по одній. Кожна спершу дивиться, що зараз
/// діє, потім десятки мілісекунд змінює звук і живлення й лише тоді записує, до чого повертатись:
/// без замка дві одночасні (клавіша сцени й поява вікна гри) затирали б одна одній undo.
/// Порядок замків: спершу цей, потім `rt()` чи налаштування — ніколи навпаки.
/// Поки його тримають, не можна чекати на потік стеження (знищення `Watcher` — join: потік
/// може саме чекати на цей замок в `on_event`) і на потік служби (`SendMessageW` — реєстрація
/// клавіш: потік служби може чекати на замок у `toggle_scene`).
static PLAY_LOCK: Mutex<()> = Mutex::new(());

thread_local! {
    /// Скільки разів цей потік уже взяв `PLAY_LOCK`: вкладені виклики (`stop_game` → `on_event`,
    /// `toggle_scene` → `activate_scene`) не чекають самі на себе.
    static DEPTH: Cell<u32> = const { Cell::new(0) };
    /// Це потік стеження: свій `Watcher` він знищити не може — join чекав би сам на себе.
    static ON_WATCHER: Cell<bool> = const { Cell::new(false) };
}

/// Тримає `PLAY_LOCK`; справжній замок — лише в найзовнішнього виклику потоку.
struct PlayGuard {
    _lock: Option<MutexGuard<'static, ()>>,
}

impl Drop for PlayGuard {
    fn drop(&mut self) {
        DEPTH.with(|d| d.set(d.get() - 1));
    }
}

fn play_lock() -> PlayGuard {
    let depth = DEPTH.with(Cell::get);
    let guard = (depth == 0).then(|| PLAY_LOCK.lock().unwrap_or_else(|e| e.into_inner()));
    DEPTH.with(|d| d.set(depth + 1));
    PlayGuard { _lock: guard }
}

/// Зупиняє потік стеження. Чекати на нього тут можна, лише якщо цей потік не тримає `PLAY_LOCK`
/// і сам не є потоком стеження; інакше на нього чекає окремий потік, а цей іде далі.
fn stop_watcher(watcher: Watcher) {
    if DEPTH.with(Cell::get) > 0 || ON_WATCHER.with(Cell::get) {
        std::thread::spawn(move || drop(watcher));
    } else {
        drop(watcher);
    }
}

fn state_path() -> PathBuf {
    state::data_dir().join("play.json")
}

pub fn games_path() -> PathBuf {
    state::data_dir().join("games.json")
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or_default()
}

fn save(rt: &Runtime) {
    if let Err(e) = rt.state.save(&state_path()) {
        state::log(&format!("play: state not saved: {e}"));
    }
}

/// Знімок стану для сторінки.
pub fn snapshot() -> PlayState {
    rt().state.clone()
}

// ------------------------------------------------------------ запуск і стеження

/// Після запуску програми: повертає те, що лишилося від попереднього сеансу, і за
/// потреби вмикає стеження.
pub fn init() {
    let _one = play_lock();
    let pending = std::mem::take(&mut rt().state.pending);
    if !pending.is_empty() {
        undo(&pending);
        save(&rt());
    }
    // Гра з попереднього сеансу досі йде (Opti перезапустили посеред гри) — продовжуємо той
    // самий сеанс: без смикання схеми живлення й зі збереженим часом гри. Інакше — повертаємо все.
    let enabled = state::app().settings().game.enabled;
    let leftover = rt().state.game.take();
    if let Some(mut session) = leftover {
        if enabled && procs::created(session.pid) == Some(session.created) {
            state::log(&format!("play: game session continues: {}", session.title));
            rt().state.game = Some(session);
        } else {
            state::log(&format!("play: restoring after an unfinished game session: {}", session.title));
            // Як і звичайне завершення гри: сесії, що почалися після неї, повертатимуть до її початку.
            // A rule above the game keeps the sound (see `PlayState::finish`).
            session.undo = rt().state.finish(session.seq, &session.undo);
            restore_game(&session);
            save(&rt());
        }
    }
    // Сцену, ввімкнену програмою, яка вже не працює, вимикаємо.
    let stale = rt()
        .state
        .scene
        .as_ref()
        .and_then(|s| s.by_app)
        .is_some_and(|(pid, created)| procs::created(pid) != Some(created));
    if stale {
        deactivate_scene();
    }
    sync_watcher();
    if auto_wanted() || rt().state.auto.is_some() {
        auto_changed();
    }
}

/// Вмикає стеження, якщо воно потрібне, і вимикає, якщо ні: без ігрового режиму й без
/// сцен із програмами потік не працює зовсім.
pub fn sync_watcher() {
    // Рішення — під замком: інакше гра, що саме почалася, лишилася б без стеження за виходом.
    // Сам потік зупиняємо вже після замка: його обробник подій теж бере і цей замок, і `rt()`.
    let stopped = {
        let _one = play_lock();
        decide_watcher()
    };
    if let Some(watcher) = stopped {
        stop_watcher(watcher);
        state::log("play: watcher stopped");
    }
}

/// Запускає стеження, якщо воно потрібне; непотрібний `Watcher` віддає — зупинити поза замками.
fn decide_watcher() -> Option<Watcher> {
    let settings = state::app().settings().clone();
    let need = settings.game.enabled
        || settings.scenes.iter().any(|s| !s.apps.is_empty())
        // Правила «Звук за програмами» без рушія нічого не роблять.
        || (settings.auto.enabled && !settings.auto.rules.is_empty() && state::app().engine().is_some());
    let mut guard = rt();
    let closing = CLOSING.load(Ordering::SeqCst);
    // Гра чи сцена програми, що вже тривають, потребують стеження за виходом, хоч би що
    // стало з налаштуваннями (їх вимкнули або змінили під час сесії).
    let active = guard.state.game.is_some() || guard.state.scene.as_ref().is_some_and(|s| s.by_app.is_some());
    let need = !closing && (need || active);
    match (need, guard.watcher.is_some()) {
        (true, false) => {
            guard.watcher = Watcher::spawn(|event| {
                ON_WATCHER.with(|w| w.set(true));
                on_event(event);
            });
            // Гра й сцена з попереднього сеансу ще тривають — стежимо за їхнім завершенням.
            let pending: Vec<(u32, u64)> = guard
                .state
                .game
                .as_ref()
                .map(|g| (g.pid, g.created))
                .into_iter()
                .chain(guard.state.scene.as_ref().and_then(|s| s.by_app))
                .collect();
            if let Some(w) = &guard.watcher {
                pending.into_iter().for_each(|(pid, created)| w.watch_exit(pid, created));
            }
            state::log(&format!("play: watcher started={}", guard.watcher.is_some()));
            None
        }
        (false, true) => guard.watcher.take(),
        _ => None,
    }
}

fn watch_exit(pid: u32, created: u64) {
    if let Some(w) = &rt().watcher {
        w.watch_exit(pid, created);
    }
}

/// Події потоку стеження. Викликається в потоці стеження.
fn on_event(event: Event) {
    let _one = play_lock();
    // Подія могла вже стояти в черзі потоку (чи чекати на замок), коли почався вихід.
    if CLOSING.load(Ordering::SeqCst) {
        return;
    }
    match event {
        Event::Foreground(fg) => {
            if auto_wanted() {
                schedule_auto(fg.clone());
            }
            let settings = state::app().settings().clone();
            // Програма сцени: сцена вмикається, якщо зараз не ввімкнено іншу.
            let scene_free = rt().state.scene.is_none();
            if scene_free {
                if let Some(scene) = opti_core::play::scenes::for_app(&settings.scenes, &fg.path) {
                    activate_scene(&scene.id.clone(), Some((fg.pid, fg.created)));
                }
            }
            if !settings.game.enabled || rt().state.game.is_some() {
                return;
            }
            let lists = Lists { extra: &settings.game.extra, excluded: &settings.game.excluded };
            match games::classify(&fg.path, fg.fullscreen, lists) {
                Verdict::Game => start_game(fg.pid, fg.created, &fg.path),
                Verdict::Candidate => {
                    let title = title_of(&fg.path);
                    if let Ok(true) = GameLog::update(&games_path(), |log| log.suggest(&fg.path, &title, now())) {
                        state::log(&format!("play: looks like a game: {}", fg.path));
                        crate::ui::request_fill();
                    }
                }
                Verdict::No => {}
            }
        }
        Event::Exited { pid, created } => {
            let game = rt().state.game.as_ref().is_some_and(|g| (g.pid, g.created) == (pid, created));
            if game {
                stop_game(true);
            }
            let scene = rt().state.scene.as_ref().and_then(|s| s.by_app) == Some((pid, created));
            if scene {
                deactivate_scene();
            }
            // Сесія, що закінчилась, могла бути єдиною причиною стежити (режим вимкнули під час гри).
            if game || scene {
                sync_watcher();
            }
            // Могла закритися програма з правилом «поки працює».
            if auto_wanted() || rt().state.auto.is_some() {
                auto_decide(procs::foreground(None).as_ref());
            }
        }
    }
}

/// Назва гри: тека в бібліотеці, опис файлу, а за браком — ім'я файлу.
pub fn title_of(path: &str) -> String {
    library_title(path).or_else(|| procs::describe(path)).unwrap_or_else(|| games::file_title(path))
}

// ------------------------------------------------------------ звук і живлення

/// Що грає: `Some(None)` — Opti конфігом не керує, `None` — не вдалося прочитати.
#[cfg(not(test))]
fn sound_now() -> Option<Option<String>> {
    // Проба редактора, що ще не дописалась, змінила б звук уже після рішення за цим пресетом.
    drop(state::app().stop_previews());
    let Some(engine) = state::app().engine() else { return Some(None) };
    // Equalizer APO чи антивірус тримає файл лише мить.
    for _ in 0..10 {
        match engine.current_checked() {
            Ok(current) => return Some(current),
            // Файла пресета немає зовсім: чекати нічого, перемикання створить його знову.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(None),
            Err(_) => std::thread::sleep(Duration::from_millis(30)),
        }
    }
    None
}

/// Перемикає загальний пресет; `Some(що тепер грає)` — вдалося.
#[cfg(not(test))]
fn switch_sound(action: Action) -> Option<Option<String>> {
    let outcome = state::app().perform(action);
    state::app().announce(&outcome, false);
    outcome.ok()
}

/// Сесія тримає свій пресет, навіть якщо його вже ввімкнула інша сесія.
fn set_sound(id: &str) -> Option<Change<Option<String>>> {
    // Не знаємо, що грало, — потім не було б до чого повертатись: звук лишаємо як є.
    let Some(before) = sound_now() else {
        state::log("play: the current sound could not be read, preset not switched");
        return None;
    };
    if before.as_deref() == Some(id) {
        return Some(Change { before: before.clone(), after: before });
    }
    switch_sound(Action::ApplyGeneral(id.to_string())).map(|after| Change { before, after })
}

fn undo_sound(change: &Change<Option<String>>) -> bool {
    #[cfg(not(test))]
    if state::app().engine().is_none() {
        return false;
    }
    let Some(current) = sound_now() else { return false };
    if let Some(back) = change.back(&current) {
        let action = match back {
            Some(id) => Action::ApplyGeneral(id),
            None => Action::Detach,
        };
        return switch_sound(action).is_some();
    }
    true
}

/// Схеми живлення системи: один запит на оновлення сторінки, далі `power_available`.
pub fn available_schemes() -> Vec<String> {
    power::schemes().into_iter().map(|(guid, _)| guid).collect()
}

/// Чи є серед `schemes` (`available_schemes`) схема для цього вибору.
pub fn power_available(p: Power, schemes: &[String]) -> bool {
    p == Power::Keep || p.scheme(schemes).is_some()
}

fn set_power(p: Power) -> Option<Change<String>> {
    let target = p.scheme(&available_schemes())?;
    let before = power::active()?;
    if before != target && !power::set_active(&target) {
        return None;
    }
    Some(Change { before, after: target })
}

fn undo_power(change: &Change<String>) -> bool {
    let Some(current) = power::active() else { return false };
    change.back(&current).is_none_or(|back| power::set_active(&back))
}

fn undo(u: &Undo) {
    if let Some(c) = &u.sound {
        if c.before != c.after && !undo_sound(c) {
            rt().state.pending.sound = Some(c.clone());
        }
    }
    if let Some(c) = &u.power {
        if c.before != c.after && !undo_power(c) {
            rt().state.pending.power = Some(c.clone());
        }
    }
}

// ------------------------------------------------------------ гра

/// Змінює пріоритет процесу, якщо зараз звичайний (свій пріоритет гри не чіпаємо).
fn renice(pid: u32, class: u32) -> Option<Priority> {
    let (current, created) = procs::priority(pid)?;
    (current == NORMAL && procs::set_priority(pid, created, class)).then_some(Priority { pid, created, class: current })
}

fn start_game(pid: u32, created: u64, path: &str) {
    let settings = state::app().settings().game.clone();
    let title = title_of(path);
    let raised = if settings.priority { renice(pid, ABOVE_NORMAL) } else { None };
    let lowered: Vec<Priority> = if settings.background {
        procs::list()
            .into_iter()
            .filter(|(_, name)| BACKGROUND.contains(&name.as_str()))
            .filter_map(|(p, _)| renice(p, BELOW_NORMAL))
            .collect()
    } else {
        Vec::new()
    };
    // A rule that outranks game mode keeps the sound; the game's preset waits under it.
    let over_scenes = state::app().settings().auto.over_scenes;
    let under = settings.sound.as_deref().filter(|_| over_scenes).and_then(|id| rt().state.under_rule(id));
    let mut undo = Undo {
        power: if settings.power { set_power(Power::High) } else { None },
        sound: match &under {
            Some((_, change)) => Some(change.clone()),
            None => settings.sound.as_deref().and_then(set_sound),
        },
    };
    rt().state.pending.pass_to(&mut undo);
    let session = GameSession {
        pid,
        created,
        path: path.to_string(),
        title: title.clone(),
        started: now(),
        undo,
        raised,
        lowered,
        // Номер дається під час запису в стан.
        seq: 0,
    };
    state::log(&format!(
        "play: game started: {title} ({path}), raised={}, lowered={}, power={}, sound={}",
        session.raised.is_some(),
        session.lowered.len(),
        session.undo.power.is_some(),
        session.undo.sound.is_some()
    ));
    {
        let mut guard = rt();
        let seq = match under {
            Some((seq, _)) => seq,
            None => guard.state.next_seq(),
        };
        guard.state.game = Some(GameSession { seq, ..session });
        save(&guard);
    }
    watch_exit(pid, created);
    if settings.osd {
        state::app().show_osd(&i18n::t("osd.game_on"), &title);
    }
    crate::ui::request_fill();
}

/// Повертає пріоритети, звук і живлення.
fn restore_game(session: &GameSession) {
    // Повертаємо, лише якщо пріоритет досі той, що поставили ми.
    let back = |p: &Priority, ours: u32| {
        if procs::priority(p.pid) == Some((ours, p.created)) {
            procs::set_priority(p.pid, p.created, p.class);
        }
    };
    session.raised.iter().for_each(|p| back(p, ABOVE_NORMAL));
    session.lowered.iter().for_each(|p| back(p, BELOW_NORMAL));
    undo(&session.undo);
}

/// Завершує ігровий режим. `record` — записати гру в журнал.
pub fn stop_game(record: bool) {
    finish_game(record, true);
}

/// Opti завершується: гру закінчуємо без повторної перевірки вікна — інакше ігровий режим
/// увімкнувся б знову просто перед виходом і лишився б після нього.
pub fn shutdown() {
    CLOSING.store(true, Ordering::SeqCst);
    // Під замком черги: потік рішень або ще не заснув (і побачить `CLOSING`), або вже спить і прокинеться.
    drop(AUTO_QUEUE.lock().unwrap_or_else(|e| e.into_inner()));
    AUTO_WAKE.notify_all();
    // Потік стеження зупиняємо першим і поза замком: його обробник подій теж бере `rt()`,
    // тож `drop` під замком завис би. Подія, що вже в черзі, побачить `CLOSING` і нічого не ввімкне.
    let watcher = rt().watcher.take();
    drop(watcher);
    // Гра, сцена чи правило, що саме вмикаються з іншого потоку, спершу закінчать своє.
    let _one = play_lock();
    finish_game(true, false);
}

/// `recheck` — після завершення перевірити, чи не гра зараз на передньому плані (заглушки запуску).
fn finish_game(record: bool, recheck: bool) {
    let session = {
        let mut guard = rt();
        let Some(mut session) = guard.state.game.take() else { return };
        // A rule above the game keeps the sound (see `PlayState::finish`).
        session.undo = guard.state.finish(session.seq, &session.undo);
        session
    };
    restore_game(&session);
    let seconds = now().saturating_sub(session.started);
    // Коротше за півхвилини — найчастіше заглушка запуску або випадковий клік, не гра.
    if record && seconds >= 30 {
        let _ = GameLog::update(&games_path(), |log| {
            log.record(&session.path, &session.title, seconds, now());
            true
        });
    }
    save(&rt());
    state::log(&format!("play: game stopped: {} after {seconds} s", session.title));
    if state::app().settings().game.osd {
        state::app().show_osd(&i18n::t("osd.game_off"), &format!("{} · {}", session.title, format::duration(seconds)));
    }
    crate::ui::request_fill();
    // Деякі ігри запускаються через програму-заглушку, яка завершується, щойно відкрилося
    // вікно самої гри. Нової події «змінилося вікно» тоді не буде — перевіряємо самі.
    if recheck && record && state::app().settings().game.enabled {
        if let Some(fg) = procs::foreground(None) {
            on_event(Event::Foreground(fg));
        }
    }
}

/// Ігровий режим вимкнули в налаштуваннях: якщо гра йде — повертаємо все одразу.
pub fn set_enabled(enabled: bool) {
    {
        let _one = play_lock();
        state::app().update_settings(|s| s.game.enabled = enabled);
        if !enabled {
            stop_game(true);
        }
    }
    // Після замка: тоді непотрібне стеження зупиняється одразу, тут же.
    sync_watcher();
}

// ------------------------------------------------------------ сцени

pub fn active_scene() -> Option<String> {
    rt().state.scene.as_ref().map(|s| s.id.clone())
}

/// Клік по сцені: увімкнути, а якщо вона вже активна — повернути як було.
pub fn toggle_scene(id: &str) {
    let _one = play_lock();
    // Клавіша чи меню сцени під час виходу: нічого нового не вмикаємо.
    if CLOSING.load(Ordering::SeqCst) {
        return;
    }
    if active_scene().as_deref() == Some(id) {
        deactivate_scene();
    } else {
        activate_scene(id, None);
    }
}

/// Сцену змінили в редакторі: якщо вона активна — вмикаємо заново з новими звуком і живленням.
pub fn reapply_scene(id: &str) {
    let _one = play_lock();
    let by_app = match rt().state.scene.as_ref() {
        Some(s) if s.id == id => s.by_app,
        _ => return,
    };
    deactivate_scene_quietly();
    activate_scene(id, by_app);
}

fn activate_scene(id: &str, by_app: Option<(u32, u64)>) {
    let Some(scene) = state::app().settings().scenes.iter().find(|s| s.id == id).cloned() else { return };
    if active_scene().is_some() {
        deactivate_scene_quietly();
    }
    // A rule that outranks scenes keeps the sound; the scene's preset waits under it.
    let over_scenes = state::app().settings().auto.over_scenes;
    let under = scene.sound.as_deref().filter(|_| over_scenes).and_then(|id| rt().state.under_rule(id));
    let mut undo = Undo {
        sound: match &under {
            Some((_, change)) => Some(change.clone()),
            None => scene.sound.as_deref().and_then(set_sound),
        },
        power: set_power(scene.power),
    };
    {
        let mut guard = rt();
        let seq = match under {
            Some((seq, _)) => seq,
            None => guard.state.next_seq(),
        };
        guard.state.pending.pass_to(&mut undo);
        guard.state.scene = Some(SceneSession { id: id.to_string(), by_app, undo, seq });
        save(&guard);
    }
    if let Some((pid, created)) = by_app {
        watch_exit(pid, created);
    }
    let name = scene_name(&scene);
    state::log(&format!("play: scene on: {id} (by app: {})", by_app.is_some()));
    state::app().show_osd(&i18n::t("osd.scene_on"), &name);
    crate::ui::request_fill();
}

fn deactivate_scene_quietly() -> Option<String> {
    let (session, now) = {
        let mut guard = rt();
        let session = guard.state.scene.take()?;
        // A rule above the scene keeps the sound (see `PlayState::finish`).
        let now = guard.state.finish(session.seq, &session.undo);
        (session, now)
    };
    undo(&now);
    save(&rt());
    state::log(&format!("play: scene off: {}", session.id));
    Some(session.id)
}

pub fn deactivate_scene() {
    if let Some(id) = deactivate_scene_quietly() {
        let name = state::app().settings().scenes.iter().find(|s| s.id == id).map(scene_name).unwrap_or(id);
        state::app().show_osd(&i18n::t("osd.scene_off"), &name);
        crate::ui::request_fill();
    }
}

pub fn scene_name(scene: &opti_core::play::Scene) -> String {
    scene.name.clone().unwrap_or_else(|| i18n::t(&scene.name_key()))
}

// ------------------------------------------------------------ звук за програмами

/// Скільки чекати, поки вікно «встоїться»: швидкий Alt+Tab через кілька вікон не
/// перемикає звук на кожному з них.
const AUTO_DELAY: Duration = Duration::from_millis(500);

/// Одне відкладене рішення: нове вікно замінює попереднє й починає відлік заново.
struct Debounce<T>(Option<(Instant, T)>);

impl<T> Debounce<T> {
    fn set(&mut self, item: T, due: Instant) {
        self.0 = Some((due, item));
    }

    fn due(&self) -> Option<Instant> {
        self.0.as_ref().map(|(due, _)| *due)
    }

    /// Віддає вікно, лише коли настав його час.
    fn take_due(&mut self, now: Instant) -> Option<T> {
        if self.due()? > now {
            return None;
        }
        self.0.take().map(|(_, item)| item)
    }
}

/// Черга єдиного потоку, що вирішує за вікном (`auto_worker`), і чи він уже запущений.
static AUTO_QUEUE: Mutex<(Debounce<procs::Foreground>, bool)> = Mutex::new((Debounce(None), false));
static AUTO_WAKE: Condvar = Condvar::new();

/// Чи є що вирішувати: правила ввімкнено, вони є, і є рушій (без нього правила нічого не роблять).
/// Саме `engine()`, а не `sound_available()`: та сама викликає сюди ж (`auto_changed`).
fn auto_wanted() -> bool {
    let wanted = {
        let s = state::app().settings();
        s.auto.enabled && !s.auto.rules.is_empty()
    };
    wanted && state::app().engine().is_some()
}

/// Вікно змінилося: вирішити через пів секунди, якщо за цей час воно не змінилося знову.
/// Усе робить один потік: кожне нове вікно лише переставляє його таймер.
fn schedule_auto(front: procs::Foreground) {
    let mut queue = AUTO_QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    queue.0.set(front, Instant::now() + AUTO_DELAY);
    if !queue.1 {
        queue.1 = true;
        std::thread::spawn(auto_worker);
    }
    AUTO_WAKE.notify_all();
}

fn auto_worker() {
    let mut queue = AUTO_QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        if CLOSING.load(Ordering::SeqCst) {
            queue.1 = false;
            return;
        }
        let now = Instant::now();
        if let Some(front) = queue.0.take_due(now) {
            // Рішення бере `PLAY_LOCK`: нашу чергу на цей час відпускаємо.
            drop(queue);
            auto_decide(Some(&front));
            queue = AUTO_QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        } else if let Some(due) = queue.0.due() {
            queue = AUTO_WAKE.wait_timeout(queue, due - now).unwrap_or_else(|e| e.into_inner()).0;
        } else {
            queue = AUTO_WAKE.wait(queue).unwrap_or_else(|e| e.into_inner());
        }
    }
}

/// Застосовує правило для поточного стану: активне вікно `front` і запущені програми.
/// Під `PLAY_LOCK`: інакше сцена, що ввімкнулася між перевіркою `paused` і перемиканням,
/// втратила б свій звук.
fn auto_decide(front: Option<&procs::Foreground>) {
    let _one = play_lock();
    if CLOSING.load(Ordering::SeqCst) {
        return;
    }
    // Which window the rules see: a game can grab the front for a moment while another window stays on screen.
    let name = front.and_then(|f| f.path.rsplit(['\\', '/']).next());
    state::log(&format!("play: auto front = {}", name.unwrap_or("-")));
    let settings = state::app().settings().auto.clone();
    // Сцена чи ігровий режим зі своїм звуком важливіші — поки вони діють, правила не чіпаємо.
    // Unless the rules outrank them (`over_scenes`); a scene without its own sound never pauses them.
    let target = if !settings.enabled || settings.rules.is_empty() {
        None
    } else if rt().state.rules_paused(settings.over_scenes) {
        if !rt().state.rule_over_session() {
            return;
        }
        None
    } else {
        // Один знімок процесів на рішення, і лише коли правило «поки працює» справді перевіряється.
        let all = std::cell::OnceCell::new();
        let running = |path: &str| procs::running_in(all.get_or_init(procs::list), path);
        rules::choose(&settings.rules, front.map(|f| (f.path.as_str(), (f.pid, f.created))), running)
    };
    let session = rt().state.auto.clone();
    let next = match (session, target) {
        (None, None) => return,
        (Some(s), None) => {
            // Правило перестало діяти: гра чи сцена над ним тепер повертають туди, куди повернуло б воно.
            let now = rt().state.finish(s.seq, &Undo { sound: Some(s.change), power: None });
            undo(&now);
            None
        }
        (session, Some((rule, (pid, created)))) => {
            // Після оновлення програми процес може змінитися без зміни пресета.
            watch_exit(pid, created);
            let Some(current) = sound_now() else {
                state::log("play: the current sound could not be read, the rule waits");
                return;
            };
            let wanted = Some(rule.preset.clone());
            // До чого повертатись: що грало до правил. Якщо користувач сам перемкнув
            // пресет, поки діяло правило, — повертаємось уже до його вибору.
            let base = match &session {
                Some(s) if current == s.change.after => s.change.before.clone(),
                _ => current.clone(),
            };
            let same = session
                .as_ref()
                .is_some_and(|s| games::normalize(&s.rule) == games::normalize(&rule.path) && s.change.after == wanted);
            if same && current == wanted {
                return;
            }
            if current != wanted && switch_sound(Action::ApplyGeneral(rule.preset.clone())).is_none() {
                return;
            }
            // The replaced rule session ends here: a scene or game above it now returns where
            // it would have (otherwise they would return to its preset and stay there).
            if let Some(s) = &session {
                rt().state.hand_over(s.seq, &Undo { sound: Some(s.change.clone()), power: None });
            }
            let mut change = Change { before: base, after: wanted };
            if let Some(pending) = rt().state.pending.sound.take() {
                pending.hand_over(&mut change);
            }
            // Номер дається під час запису в стан.
            Some(AutoSession { rule: rule.path.clone(), change, seq: 0 })
        }
    };
    state::log(&format!("play: auto sound -> {:?}", next.as_ref().map(|s| (&s.rule, &s.change.after))));
    {
        let mut guard = rt();
        let next = next.map(|s| AutoSession { seq: guard.state.next_seq(), ..s });
        guard.state.auto = next;
        save(&guard);
    }
    crate::ui::request_fill();
}

/// Правила змінили у вікні: застосувати одразу (без затримки). Обидві частини беруть
/// `PLAY_LOCK` самі; спільний замок довкола `sync_watcher` лише відклав би зупинку стеження.
pub fn auto_changed() {
    sync_watcher();
    std::thread::spawn(|| {
        auto_decide(procs::foreground(None).as_ref());
    });
}

/// Програма, чиє правило зараз діє, і пресет.
pub fn auto_now() -> Option<(String, String)> {
    rt().state.auto.as_ref().map(|s| (s.rule.clone(), s.change.after.clone().unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use opti_core::play::scenes::SAVER;
    use opti_core::play::Scene;
    use opti_core::tweaks::engine::{BALANCED, HIGH};

    /// Скільки триває кожне перемикання: щоб одночасні дії справді перетиналися.
    const STEP: Duration = Duration::from_millis(100);
    static SOUND: Mutex<Option<String>> = Mutex::new(None);
    static FAIL_SOUND: AtomicBool = AtomicBool::new(false);
    static UNREADABLE: AtomicBool = AtomicBool::new(false);
    /// Тести спільно користуються станом ігор і сцен — виконуються по одному.
    static SERIAL: Mutex<()> = Mutex::new(());

    pub fn current_sound() -> Option<String> {
        SOUND.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn sound_now() -> Option<Option<String>> {
        (!UNREADABLE.load(Ordering::SeqCst)).then(current_sound)
    }

    pub fn switch_sound(action: Action) -> Option<Option<String>> {
        if FAIL_SOUND.load(Ordering::SeqCst) {
            return None;
        }
        std::thread::sleep(STEP);
        let now = match action {
            Action::ApplyGeneral(id) => Some(id),
            Action::Detach => None,
            other => panic!("сцени так звук не перемикають: {other:?}"),
        };
        *SOUND.lock().unwrap_or_else(|e| e.into_inner()) = now.clone();
        Some(now)
    }

    pub mod power {
        use std::sync::Mutex;

        pub static ACTIVE: Mutex<String> = Mutex::new(String::new());

        pub fn schemes() -> Vec<(String, String)> {
            [super::SAVER, super::BALANCED, super::HIGH].iter().map(|g| (g.to_string(), String::new())).collect()
        }

        pub fn active() -> Option<String> {
            Some(ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).clone())
        }

        pub fn set_active(guid: &str) -> bool {
            std::thread::sleep(super::STEP);
            *ACTIVE.lock().unwrap_or_else(|e| e.into_inner()) = guid.to_string();
            true
        }
    }

    fn scene(id: &str, sound: &str, power: Power) -> Scene {
        Scene { id: id.into(), name: None, sound: Some(sound.into()), power, apps: Vec::new(), hotkey: None }
    }

    /// Дві сцени, звук «flat», живлення «Збалансована», жодної сесії.
    fn setup() -> MutexGuard<'static, ()> {
        let serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        // Своя тимчасова тека даних: справжні налаштування й play.json не чіпаємо.
        state::use_test_data_dir();
        state::app().update_settings(|s| {
            s.scenes = vec![scene("work", "voice", Power::Saver), scene("movie", "cinema", Power::High)];
            s.auto.over_scenes = false;
        });
        rt().state = PlayState::default();
        *SOUND.lock().unwrap_or_else(|e| e.into_inner()) = Some("flat".into());
        *power::ACTIVE.lock().unwrap_or_else(|e| e.into_inner()) = BALANCED.into();
        serial
    }

    #[test]
    fn the_last_window_wins_and_is_decided_once() {
        let start = Instant::now();
        let mut queue = Debounce(None);
        assert_eq!(queue.take_due(start), None);
        // Сто швидких перемикань: кожне переносить час і замінює вікно.
        for n in 0..100u64 {
            queue.set(n, start + Duration::from_millis(n) + AUTO_DELAY);
        }
        assert_eq!(queue.take_due(start + Duration::from_millis(99)), None, "ще рано");
        assert_eq!(queue.due(), Some(start + Duration::from_millis(99) + AUTO_DELAY));
        assert_eq!(queue.take_due(start + Duration::from_millis(99) + AUTO_DELAY), Some(99));
        assert_eq!(queue.take_due(start + Duration::from_secs(10)), None, "рішення одне");
    }

    #[test]
    fn shared_game_and_scene_choices_last_until_both_end() {
        for game_first in [true, false] {
            for manual in [false, true] {
                let _serial = setup();
                state::app().update_settings(|s| {
                    s.game.priority = false;
                    s.game.background = false;
                    s.game.osd = false;
                    s.game.power = true;
                    s.game.sound = Some("cinema".into());
                });
                start_game(0, 0, "test.exe");
                toggle_scene("movie");
                if game_first {
                    stop_game(false);
                } else {
                    toggle_scene("movie");
                }
                assert_eq!(current_sound().as_deref(), Some("cinema"));
                assert_eq!(power::active().as_deref(), Some(HIGH));
                if manual {
                    switch_sound(Action::ApplyGeneral("voice".into()));
                    power::set_active(SAVER);
                }
                if game_first {
                    toggle_scene("movie");
                } else {
                    stop_game(false);
                }
                assert_eq!(current_sound().as_deref(), Some(if manual { "voice" } else { "flat" }));
                assert_eq!(power::active().as_deref(), Some(if manual { SAVER } else { BALANCED }));
            }
        }
    }

    #[test]
    fn restart_retries_only_failed_restores_and_respects_manual_changes() {
        for manual in [false, true] {
            let _serial = setup();
            state::app().update_settings(|s| {
                s.game.enabled = false;
                s.auto.enabled = false;
            });
            toggle_scene("movie");
            FAIL_SOUND.store(true, Ordering::SeqCst);
            toggle_scene("movie");
            FAIL_SOUND.store(false, Ordering::SeqCst);
            assert_eq!(power::active().as_deref(), Some(BALANCED));
            assert_eq!(current_sound().as_deref(), Some("cinema"));
            assert!(state_path().exists());
            power::set_active(HIGH);
            if manual {
                switch_sound(Action::ApplyGeneral("voice".into()));
            }
            rt().state = load_state();
            assert!(active_scene().is_none());
            init();
            assert_eq!(current_sound().as_deref(), Some(if manual { "voice" } else { "flat" }));
            assert_eq!(power::active().as_deref(), Some(HIGH));
            assert!(!state_path().exists());
        }
    }

    /// Інакше «що грало» записалося б як «нічого», і після сцени Opti від'єднала б свій пресет.
    #[test]
    fn an_unreadable_config_is_not_taken_for_a_detached_one() {
        let _serial = setup();
        rule_for_x(false);
        UNREADABLE.store(true, Ordering::SeqCst);
        toggle_scene("movie");
        let scene = active_scene();
        toggle_scene("movie");
        front_x();
        let rule = auto_now();
        UNREADABLE.store(false, Ordering::SeqCst);
        assert_eq!((scene.as_deref(), rule.is_none()), (Some("movie"), true));
        assert_eq!(current_sound().as_deref(), Some("flat"));
        assert_eq!(power::active().as_deref(), Some(BALANCED));
    }

    #[test]
    fn updated_app_with_the_same_preset_is_watched_again() {
        let _serial = setup();
        rule_for_x(false);
        state::app().update_settings(|s| {
            s.auto.rules[0].path = r"C:\Discord\app-1.0\Discord.exe".into();
            s.auto.rules[0].when = rules::When::Running;
        });
        let (tx, rx) = std::sync::mpsc::channel();
        rt().watcher = Watcher::spawn(move |event| {
            if let Event::Exited { pid, created } = event {
                let _ = tx.send((pid, created));
            }
        });
        let pid = std::process::id();
        let created = procs::created(pid).expect("час");
        let mut exits = Vec::new();
        for old in [created - 2, created - 1] {
            let fg = procs::Foreground {
                pid,
                created: old,
                path: r"C:\Discord\app-1.1\Discord.exe".into(),
                fullscreen: false,
            };
            auto_decide(Some(&fg));
            exits.push(rx.recv_timeout(Duration::from_secs(2)).ok());
        }
        let watcher = rt().watcher.take();
        drop(watcher);
        assert_eq!(exits, [Some((pid, created - 2)), Some((pid, created - 1))]);
        assert_eq!(current_sound().as_deref(), Some("bass"));
        auto_decide(None);
        assert_eq!(current_sound().as_deref(), Some("flat"));
    }

    fn front_x() {
        auto_decide(Some(&procs::Foreground { pid: 1, created: 1, path: "x.exe".into(), fullscreen: false }));
    }

    #[test]
    fn disabling_paused_rules_hands_the_original_sound_to_the_scene() {
        let _serial = setup();
        rule_for_x(false);
        front_x();
        toggle_scene("movie");
        state::app().update_settings(|s| s.auto.enabled = false);
        auto_decide(None);
        assert!(auto_now().is_none());
        assert_eq!(current_sound().as_deref(), Some("cinema"));
        toggle_scene("movie");
        assert_eq!(current_sound().as_deref(), Some("flat"));
    }

    #[test]
    fn simultaneous_scenes_keep_what_to_restore() {
        let _serial = setup();
        let first = std::thread::spawn(|| toggle_scene("work"));
        // Друга вмикається посеред першої: звук уже змінено, живлення ще ні, сесії ще немає.
        std::thread::sleep(STEP * 3 / 2);
        let second = std::thread::spawn(|| toggle_scene("movie"));
        first.join().expect("перша сцена");
        second.join().expect("друга сцена");
        while let Some(id) = active_scene() {
            toggle_scene(&id);
        }
        assert_eq!(current_sound().as_deref(), Some("flat"));
        assert_eq!(power::active().as_deref(), Some(BALANCED));
    }

    #[test]
    fn watcher_stops_when_the_last_app_session_ends() {
        let _serial = setup();
        // Стеження потрібне лише сцені, яку ввімкнула програма: ні ігрового режиму, ні правил.
        state::app().update_settings(|s| {
            s.game.enabled = false;
            s.auto.enabled = false;
        });
        rt().state.scene =
            Some(SceneSession { id: "work".into(), by_app: Some((4242, 7)), undo: Undo::default(), seq: 1 });
        sync_watcher();
        assert!(rt().watcher.is_some(), "сцена програми потребує стеження");
        on_event(Event::Exited { pid: 4242, created: 7 });
        assert!(rt().state.scene.is_none());
        assert!(rt().watcher.is_none(), "після останньої сесії стеження не потрібне");
    }

    /// A rule «x.exe» → «bass» (while its window is in front) and the given `over_scenes`.
    fn rule_for_x(over_scenes: bool) {
        state::app().update_settings(|s| {
            s.auto.enabled = true;
            s.auto.over_scenes = over_scenes;
            s.auto.rules = vec![opti_core::play::rules::AppRule {
                path: "x.exe".into(),
                preset: "bass".into(),
                when: opti_core::play::rules::When::Front,
            }];
        });
    }

    #[test]
    fn rule_opened_during_a_scene_wins_and_hands_back_to_it() {
        let _serial = setup();
        rule_for_x(true);
        toggle_scene("movie");
        front_x();
        assert_eq!(current_sound().as_deref(), Some("bass"), "the rule outranks the scene");
        auto_decide(None);
        assert_eq!(current_sound().as_deref(), Some("cinema"), "back to the scene");
        toggle_scene("movie");
        assert_eq!(current_sound().as_deref(), Some("flat"));
    }

    #[test]
    fn toggle_turned_on_mid_scene_keeps_the_way_back() {
        for program_closes_first in [true, false] {
            let _serial = setup();
            rule_for_x(false);
            front_x();
            toggle_scene("movie");
            assert_eq!(current_sound().as_deref(), Some("cinema"), "without the toggle the scene wins");
            rule_for_x(true);
            front_x();
            assert_eq!(current_sound().as_deref(), Some("bass"), "with it the rule takes the sound back");
            if program_closes_first {
                auto_decide(None);
                assert_eq!(current_sound().as_deref(), Some("cinema"));
                toggle_scene("movie");
            } else {
                toggle_scene("movie");
                assert_eq!(current_sound().as_deref(), Some("bass"), "the rule still holds the sound");
                auto_decide(None);
            }
            assert_eq!(current_sound().as_deref(), Some("flat"), "program closes first: {program_closes_first}");
            assert!(rt().state.auto.is_none() && rt().state.scene.is_none());
        }
    }

    #[test]
    fn toggle_turned_off_gives_the_sound_back_to_the_scene() {
        let _serial = setup();
        rule_for_x(true);
        front_x();
        toggle_scene("movie");
        assert_eq!(current_sound().as_deref(), Some("bass"), "the scene waits under the rule");
        rule_for_x(false);
        front_x();
        assert_eq!(current_sound().as_deref(), Some("cinema"), "the scene outranks the rule again");
        assert!(rt().state.auto.is_none());
        toggle_scene("movie");
        assert_eq!(current_sound().as_deref(), Some("flat"));
    }

    #[test]
    fn scene_waits_under_a_rule_that_outranks_it() {
        let _serial = setup();
        state::app().update_settings(|s| s.auto.over_scenes = true);
        // The rule holds the sound: «flat» → «bass».
        *SOUND.lock().unwrap_or_else(|e| e.into_inner()) = Some("bass".into());
        let seq = rt().state.next_seq();
        rt().state.auto = Some(AutoSession {
            rule: "x.exe".into(),
            change: Change { before: Some("flat".into()), after: Some("bass".into()) },
            seq,
        });
        toggle_scene("work");
        let auto = rt().state.auto.clone().expect("rule");
        let scene = rt().state.scene.clone().expect("scene");
        assert_eq!(current_sound().as_deref(), Some("bass"), "the rule keeps the sound");
        assert_eq!(auto.change.before.as_deref(), Some("voice"), "the rule returns to the scene's sound");
        assert!(auto.seq > scene.seq, "the rule stays on top");
        // The scene ends first: the sound stays, the rule now returns to where it started.
        toggle_scene("work");
        assert_eq!(current_sound().as_deref(), Some("bass"));
        assert_eq!(rt().state.auto.clone().expect("rule").change.before.as_deref(), Some("flat"));
    }

    #[test]
    fn scene_does_not_turn_on_while_opti_is_closing() {
        let _serial = setup();
        CLOSING.store(true, Ordering::SeqCst);
        toggle_scene("work");
        let active = active_scene();
        CLOSING.store(false, Ordering::SeqCst);
        assert_eq!(active, None);
        assert_eq!(current_sound().as_deref(), Some("flat"));
    }
}
