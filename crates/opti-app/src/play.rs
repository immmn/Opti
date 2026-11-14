//! Ігровий режим і сцени — фонова частина. Живе в процесі трея й не залежить від вікна.
//!
//! Нічого не опитує: потік стеження (`opti_win::watch`) повідомляє, коли змінюється
//! активне вікно і коли завершується гра. Усе змінене записується в `play.json`, тож
//! навіть після збою Opti наступний запуск поверне пріоритети, звук і живлення.

use crate::state::{self, Action};
use opti_core::play::games::{self, library_title, Lists, Verdict, BACKGROUND};
use opti_core::play::rules;
use opti_core::play::session::{ABOVE_NORMAL, BELOW_NORMAL, NORMAL};
use opti_core::play::{AutoSession, Change, GameLog, GameSession, PlayState, Power, Priority, SceneSession, Undo};
use opti_core::{i18n, system::format};
use opti_win::watch::{Event, Watcher};
use opti_win::{power, procs};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

struct Runtime {
    state: PlayState,
    watcher: Option<Watcher>,
}

/// Opti завершується: нічого нового не вмикаємо й стеження не відновлюємо.
static CLOSING: AtomicBool = AtomicBool::new(false);

static RT: OnceLock<Mutex<Runtime>> = OnceLock::new();

fn rt() -> MutexGuard<'static, Runtime> {
    RT.get_or_init(|| Mutex::new(Runtime { state: PlayState::load(&state_path()), watcher: None }))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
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
    // Гра з попереднього сеансу досі йде (Opti перезапустили посеред гри) — продовжуємо той
    // самий сеанс: без смикання схеми живлення й зі збереженим часом гри. Інакше — повертаємо все.
    let enabled = state::app().settings().game.enabled;
    let leftover = rt().state.game.take();
    if let Some(session) = leftover {
        if enabled && procs::created(session.pid) == Some(session.created) {
            state::log(&format!("play: game session continues: {}", session.title));
            rt().state.game = Some(session);
        } else {
            state::log(&format!("play: restoring after an unfinished game session: {}", session.title));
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
            guard.watcher = Watcher::spawn(on_event);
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
        }
        (false, true) => {
            // Потік зупиняємо поза замком: його обробник подій теж бере цей замок.
            let watcher = guard.watcher.take();
            drop(guard);
            drop(watcher);
            state::log("play: watcher stopped");
        }
        _ => {}
    }
}

fn watch_exit(pid: u32, created: u64) {
    if let Some(w) = &rt().watcher {
        w.watch_exit(pid, created);
    }
}

/// Події потоку стеження. Викликається в потоці стеження.
fn on_event(event: Event) {
    // Подія могла вже стояти в черзі потоку, коли почався вихід.
    if CLOSING.load(Ordering::SeqCst) {
        return;
    }
    match event {
        Event::Foreground(fg) => {
            if auto_wanted() {
                schedule_auto(fg.path.clone());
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
                    let mut log = GameLog::load(&games_path());
                    if log.suggest(&fg.path, &title_of(&fg.path), now()) {
                        let _ = log.save(&games_path());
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
            // Могла закритися програма з правилом «поки працює».
            if auto_wanted() || rt().state.auto.is_some() {
                let front = procs::foreground(None).map(|f| f.path);
                auto_decide(front.as_deref());
            }
        }
    }
}

/// Назва гри: тека в бібліотеці, опис файлу, а за браком — ім'я файлу.
pub fn title_of(path: &str) -> String {
    library_title(path).or_else(|| procs::describe(path)).unwrap_or_else(|| games::file_title(path))
}

// ------------------------------------------------------------ звук і живлення

fn current_sound() -> Option<String> {
    state::app().engine().and_then(|e| e.current())
}

/// Вмикає пресет; повертає зміну, якщо щось справді змінилося.
fn set_sound(id: &str) -> Option<Change<Option<String>>> {
    let before = current_sound();
    if before.as_deref() == Some(id) {
        return None;
    }
    let outcome = state::app().perform(Action::ApplyGeneral(id.to_string()));
    state::app().announce(&outcome, false);
    outcome.ok().map(|after| Change { before, after })
}

fn undo_sound(change: &Change<Option<String>>) {
    if let Some(back) = change.back(&current_sound()) {
        let action = match back {
            Some(id) => Action::ApplyGeneral(id),
            None => Action::Detach,
        };
        let outcome = state::app().perform(action);
        state::app().announce(&outcome, false);
    }
}

fn available_schemes() -> Vec<String> {
    power::schemes().into_iter().map(|(guid, _)| guid).collect()
}

/// Чи є в системі схема для цього вибору.
pub fn power_available(p: Power) -> bool {
    p == Power::Keep || p.scheme(&available_schemes()).is_some()
}

fn set_power(p: Power) -> Option<Change<String>> {
    let target = p.scheme(&available_schemes())?;
    let before = power::active()?;
    if before == target || !power::set_active(&target) {
        return None;
    }
    Some(Change { before, after: target })
}

fn undo_power(change: &Change<String>) {
    if let Some(back) = power::active().and_then(|current| change.back(&current)) {
        power::set_active(&back);
    }
}

fn undo(u: &Undo) {
    if let Some(c) = &u.sound {
        undo_sound(c);
    }
    if let Some(c) = &u.power {
        undo_power(c);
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
    let undo = Undo {
        power: if settings.power { set_power(Power::High) } else { None },
        sound: settings.sound.as_deref().and_then(set_sound),
    };
    let session = GameSession {
        pid,
        created,
        path: path.to_string(),
        title: title.clone(),
        started: now(),
        undo,
        raised,
        lowered,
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
        guard.state.game = Some(session);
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
    // Потік стеження зупиняємо першим і поза замком: його обробник подій теж бере `rt()`,
    // тож `drop` під замком завис би. Подія, що вже в черзі, побачить `CLOSING` і нічого не ввімкне.
    let watcher = rt().watcher.take();
    drop(watcher);
    finish_game(true, false);
}

/// `recheck` — після завершення перевірити, чи не гра зараз на передньому плані (заглушки запуску).
fn finish_game(record: bool, recheck: bool) {
    let session = {
        let mut guard = rt();
        let Some(session) = guard.state.game.take() else { return };
        guard.state.hand_over(&session.undo);
        session
    };
    restore_game(&session);
    let seconds = now().saturating_sub(session.started);
    // Коротше за півхвилини — найчастіше заглушка запуску або випадковий клік, не гра.
    if record && seconds >= 30 {
        let mut log = GameLog::load(&games_path());
        log.record(&session.path, &session.title, seconds, now());
        let _ = log.save(&games_path());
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
    state::app().update_settings(|s| s.game.enabled = enabled);
    if !enabled {
        stop_game(true);
    }
    sync_watcher();
}

// ------------------------------------------------------------ сцени

pub fn active_scene() -> Option<String> {
    rt().state.scene.as_ref().map(|s| s.id.clone())
}

/// Клік по сцені: увімкнути, а якщо вона вже активна — повернути як було.
pub fn toggle_scene(id: &str) {
    if active_scene().as_deref() == Some(id) {
        deactivate_scene();
    } else {
        activate_scene(id, None);
    }
}

/// Сцену змінили в редакторі: якщо вона активна — вмикаємо заново з новими звуком і живленням.
pub fn reapply_scene(id: &str) {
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
    let undo = Undo { sound: scene.sound.as_deref().and_then(set_sound), power: set_power(scene.power) };
    {
        let mut guard = rt();
        guard.state.scene = Some(SceneSession { id: id.to_string(), by_app, undo });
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
    let session = {
        let mut guard = rt();
        let session = guard.state.scene.take()?;
        guard.state.hand_over(&session.undo);
        session
    };
    undo(&session.undo);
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
static AUTO_GEN: AtomicU64 = AtomicU64::new(0);
/// Рішення ухвалюються по одному: з потоку затримки, після завершення програми, з вікна.
static AUTO_LOCK: Mutex<()> = Mutex::new(());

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
fn schedule_auto(front: String) {
    let generation = AUTO_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        std::thread::sleep(AUTO_DELAY);
        if AUTO_GEN.load(Ordering::SeqCst) == generation {
            auto_decide(Some(&front));
        }
    });
}

/// Застосовує правило для поточного стану: активне вікно `front` і запущені програми.
pub fn auto_decide(front: Option<&str>) {
    let _one = AUTO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if CLOSING.load(Ordering::SeqCst) {
        return;
    }
    let settings = state::app().settings().auto.clone();
    // Сцена чи ігровий режим зі своїм звуком важливіші — поки вони діють, правила не чіпаємо.
    let paused = {
        let guard = rt();
        guard.state.scene.is_some() || guard.state.game.as_ref().is_some_and(|g| g.undo.sound.is_some())
    };
    if paused {
        return;
    }
    let target = if settings.enabled {
        rules::choose(&settings.rules, front, &|path| procs::running(path).is_some()).cloned()
    } else {
        None
    };
    let current = current_sound();
    let session = rt().state.auto.clone();
    let next = match (session, target) {
        (None, None) => return,
        (Some(s), None) => {
            // Правило перестало діяти: гра чи сцена над ним тепер повертають туди, куди повернуло б воно.
            rt().state.hand_over(&Undo { sound: Some(s.change.clone()), power: None });
            undo_sound(&s.change);
            None
        }
        (session, Some(rule)) => {
            let wanted = Some(rule.preset.clone());
            // До чого повертатись: що грало до правил. Якщо користувач сам перемкнув
            // пресет, поки діяло правило, — повертаємось уже до його вибору.
            let base = match &session {
                Some(s) if current == s.change.after => s.change.before.clone(),
                _ => current.clone(),
            };
            let same = session.as_ref().is_some_and(|s| {
                games::normalize(&s.rule) == games::normalize(&rule.path) && s.change.after == wanted
            });
            if same && current == wanted {
                return;
            }
            if current != wanted {
                let outcome = state::app().perform(Action::ApplyGeneral(rule.preset.clone()));
                state::app().announce(&outcome, false);
                if outcome.is_err() {
                    return;
                }
            }
            // Стежимо, коли програма закриється, — для обох режимів: після закриття на
            // передньому плані може опинитися вікно, яке нової події не дасть (сама Opti).
            if let Some((pid, created)) = procs::running(&rule.path) {
                watch_exit(pid, created);
            }
            Some(AutoSession { rule: rule.path.clone(), change: Change { before: base, after: wanted } })
        }
    };
    state::log(&format!("play: auto sound -> {:?}", next.as_ref().map(|s| (&s.rule, &s.change.after))));
    {
        let mut guard = rt();
        guard.state.auto = next;
        save(&guard);
    }
    crate::ui::request_fill();
}

/// Правила змінили у вікні: застосувати одразу (без затримки).
pub fn auto_changed() {
    sync_watcher();
    std::thread::spawn(|| {
        let front = procs::foreground(None).map(|f| f.path);
        auto_decide(front.as_deref());
    });
}

/// Програма, чиє правило зараз діє, і пресет.
pub fn auto_now() -> Option<(String, String)> {
    rt().state.auto.as_ref().map(|s| (s.rule.clone(), s.change.after.clone().unwrap_or_default()))
}
