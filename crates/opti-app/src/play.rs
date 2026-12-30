//! Ігровий режим і сцени — фонова частина. Живе в процесі трея й не залежить від вікна.
//!
//! Нічого не опитує: потік стеження (`opti_win::watch`) повідомляє, коли змінюється
//! активне вікно і коли завершується гра. Усе змінене записується в `play.json`, тож
//! навіть після збою Opti наступний запуск поверне пріоритети, звук і живлення.

use crate::state::{self, Action};
use opti_core::audio::FLAT;
use opti_core::fsutil::{load_json, load_json_patiently, Load};
use opti_core::play::games::{self, library_title, Lists, Verdict, BACKGROUND};
use opti_core::play::rules;
use opti_core::play::scenes;
use opti_core::play::session::{ABOVE_NORMAL, BELOW_NORMAL, NORMAL};
use opti_core::play::{
    AutoSession, Change, GameLog, GameSession, PlayState, Played, Power, Priority, SceneSession, Undo,
};
use opti_core::tweaks::engine::BALANCED;
use opti_core::tweaks::journal::Journal;
use opti_core::{i18n, system::format};
use opti_win::procs;
use opti_win::watch::{Event, Watcher};
use std::cell::Cell;
use std::path::{Path, PathBuf};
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
    /// `play.json` є, але на старті не прочитався (зайнятий). У ньому — що повернути після
    /// незавершеного сеансу, тож до вдалого читання його не можна ні писати, ні видаляти.
    unread: bool,
    watcher: Option<Watcher>,
    /// Запущені програми, чию сцену користувач вимкнув сам: до їх закриття вона сама не вмикається.
    scene_off: Vec<(u32, u64)>,
    /// Те саме для ігор: ігровий режим завершили кнопкою, а гра ще йде.
    game_off: Vec<(u32, u64)>,
}

/// Додає процеси до списку й заразом забуває ті, що вже завершилися.
fn decline(list: &mut Vec<(u32, u64)>, new: impl IntoIterator<Item = (u32, u64)>) {
    list.extend(new);
    list.retain(|&(pid, created)| procs::created(pid) == Some(created));
}

/// Opti завершується: нічого нового не вмикаємо й стеження не відновлюємо.
static CLOSING: AtomicBool = AtomicBool::new(false);

static RT: OnceLock<Mutex<Runtime>> = OnceLock::new();

fn rt() -> MutexGuard<'static, Runtime> {
    RT.get_or_init(|| {
        let (state, unread) = load_state();
        Mutex::new(Runtime { state, unread, watcher: None, scene_off: Vec::new(), game_off: Vec::new() })
    })
    .lock()
    .unwrap_or_else(|e| e.into_inner())
}

/// Стан із попереднього сеансу й чи лишився файл непрочитаним (`Runtime::unread`). Зайнятий файл
/// читаємо ще кілька разів, а потім — перед кожною новою дією (`reread_state`).
fn load_state() -> (PlayState, bool) {
    match load_json_patiently(&state_path()) {
        Load::Ok(state) => (state, false),
        Load::Missing => (PlayState::default(), false),
        Load::Broken => {
            state::log("play: play.json could not be read at startup, starting empty");
            (PlayState::default(), !moved_aside())
        }
    }
}

/// Зіпсований `play.json` відкладено поруч: на його місці можна писати.
fn moved_aside() -> bool {
    matches!(state_path().try_exists(), Ok(false))
}

/// Ще одна спроба прочитати файл, зайнятий на старті; `true` — стан із нього вже в пам'яті.
/// Поки в пам'яті є своя сесія, файл не чіпаємо: дві сесії разом не звести.
fn reread_state(read: fn(&Path) -> Load<PlayState>) -> bool {
    let wait = {
        let guard = rt();
        guard.unread && guard.state.is_empty()
    };
    if !wait {
        return false;
    }
    // Без замка `rt()`: читання може тривати пів секунди, а стан питає й потік вікна.
    let loaded = read(&state_path());
    let mut guard = rt();
    match loaded {
        Load::Ok(state) => {
            guard.state = state;
            guard.unread = false;
            state::log("play: play.json read after all");
            return true;
        }
        Load::Missing => guard.unread = false,
        Load::Broken => guard.unread = !moved_aside(),
    }
    false
}

/// Чи можна ввімкнути гру, сцену чи правило. Поки `play.json` не прочитано, записати, до чого
/// повертатись, нікуди, тож нічого й не змінюємо. Викликати під `PLAY_LOCK` до рішень за станом:
/// він міг щойно прочитатися з файлу.
fn can_start() -> bool {
    if reread_state(load_json_patiently) {
        resume_late();
    }
    let ready = !rt().unread;
    if !ready {
        state::log("play: nothing turned on: play.json is still unread, the way back could not be saved");
    }
    ready
}

/// Дії ігрового режиму, сцен і правил виконуються по одній. Кожна спершу дивиться, що зараз
/// діє, потім десятки мілісекунд змінює звук і живлення й записує, до чого повертатись:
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

/// Бере `PLAY_LOCK`. Якщо `play.json` на старті був зайнятий, а тепер прочитався, спершу
/// повертає те, що лишилося від попереднього сеансу: нова дія починає вже з цього.
fn play_lock() -> PlayGuard {
    let guard = lock_only();
    // Лише найзовніший виклик: вкладені застали б стан посеред дії.
    if guard._lock.is_some() && reread_state(load_json) {
        resume_late();
    }
    guard
}

fn lock_only() -> PlayGuard {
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
    if rt.unread {
        state::log("play: state not saved: play.json has not been read yet");
        return;
    }
    if let Err(e) = rt.state.save(&state_path()) {
        state::log(&format!("play: state not saved: {e}"));
    }
}

/// Записує стан `ahead` із новою сесією ще до зміни звуку й живлення: збій посеред неї не загубить,
/// до чого повертатись. `false` — записати не вдалося, тоді змінювати нічого не можна.
fn save_ahead(ahead: &PlayState) -> bool {
    let mut saved = ahead.save(&state_path());
    // Антивірус чи резервне копіювання тримає файл лише мить.
    for _ in 1..10 {
        if saved.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
        saved = ahead.save(&state_path());
    }
    if let Err(e) = &saved {
        state::log(&format!("play: nothing turned on: the way back could not be saved: {e}"));
    }
    saved.is_ok()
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
    restore_leftovers();
    write_played();
    sync_watcher();
    if auto_wanted() || rt().state.auto.is_some() {
        auto_changed();
    }
}

/// Те саме, що `init`, коли `play.json` прочитався вже посеред роботи. Під `PLAY_LOCK`.
fn resume_late() {
    restore_leftovers();
    sync_watcher();
    // Стеження могло працювати й до цього: про сесії з файлу воно ще не знає.
    let (game, scene) = {
        let guard = rt();
        let game = guard.state.game.as_ref().map(|g| (g.pid, g.created));
        (game, guard.state.scene.as_ref().and_then(|s| s.by_app))
    };
    game.into_iter().chain(scene).for_each(|(pid, created)| watch_exit(pid, created));
    recheck_rules();
    crate::ui::request_fill();
}

/// Повертає те, що лишилося від попереднього сеансу, крім гри й сцени, програма яких ще працює.
fn restore_leftovers() {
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
                schedule_auto(Some(fg.clone()));
            }
            let settings = state::app().settings().clone();
            scene_of_front(&fg);
            let busy = {
                let guard = rt();
                guard.state.game.is_some() || guard.game_off.contains(&(fg.pid, fg.created))
            };
            if !settings.game.enabled || busy {
                return;
            }
            let lists = Lists { extra: &settings.game.extra, excluded: &settings.game.excluded };
            match games::classify(&fg.path, fg.fullscreen, lists) {
                Verdict::Game => {
                    if can_start() && rt().state.game.is_none() {
                        start_game(fg.pid, fg.created, &fg.path);
                    }
                }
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
                scene_app_exited((pid, created), procs::foreground(None));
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

/// Програма сцени на передньому плані вмикає її, якщо зараз не ввімкнено іншу й користувач
/// не вимкнув цю сам, поки програма працює.
fn scene_of_front(fg: &procs::Foreground) {
    let process = (fg.pid, fg.created);
    let free = || {
        let guard = rt();
        guard.state.scene.is_none() && !guard.scene_off.contains(&process)
    };
    if !free() {
        return;
    }
    let scene = scenes::for_app(&state::app().settings().scenes, &fg.path).map(|s| s.id.clone());
    if let Some(id) = scene {
        // Разом із файлом могла повернутися сцена попереднього сеансу.
        if can_start() && free() {
            activate_scene(&id, Some(process));
        }
    }
}

/// Програма, що ввімкнула сцену, завершилася. Її друге вікно (окремий процес) могло вже стати
/// активним: його подія минула, поки сцена ще діяла, тож переднє вікно `front` перевіряємо самі.
fn scene_app_exited(process: (u32, u64), front: Option<procs::Foreground>) {
    let front = front.filter(|f| (f.pid, f.created) != process);
    let next = {
        let active = active_scene();
        let settings = state::app().settings();
        let scene = settings.scenes.iter().find(|s| Some(&s.id) == active.as_ref());
        front
            .as_ref()
            .filter(|f| scene.is_some_and(|s| scenes::for_app(std::slice::from_ref(s), &f.path).is_some()))
            .map(|f| (f.pid, f.created))
    };
    if let Some((pid, created)) = next {
        {
            let mut guard = rt();
            if let Some(scene) = guard.state.scene.as_mut() {
                scene.by_app = Some((pid, created));
            }
            save(&guard);
        }
        watch_exit(pid, created);
        return;
    }
    deactivate_scene();
    if let Some(fg) = front {
        scene_of_front(&fg);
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
        // Чернетку редактора ніде не збережено: повертатися можна лише до того, що було до неї.
        match engine.settled() {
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

/// Зміна звуку на пресет `id`, поки лише задумана.
fn plan_sound(id: &str) -> Option<Change<Option<String>>> {
    // Файл пресета міг бути зайнятий на старті: тоді бібліотека дочитує його тепер.
    let _ = state::app().preset_exists(id);
    // Не знаємо, що грало, — потім не було б до чого повертатись: звук лишаємо як є.
    let Some(before) = sound_now() else {
        state::log("play: the current sound could not be read, preset not switched");
        return None;
    };
    Some(Change { before, after: Some(id.to_string()) })
}

/// Сесія тримає свій пресет, навіть якщо його вже ввімкнула інша сесія.
fn set_sound(change: Change<Option<String>>) -> Option<Change<Option<String>>> {
    if change.before == change.after {
        return Some(change);
    }
    let after = switch_sound(Action::ApplyGeneral(change.after?))?;
    Some(Change { before: change.before, after })
}

fn undo_sound(change: &Change<Option<String>>) -> bool {
    #[cfg(not(test))]
    if state::app().engine().is_none() {
        return false;
    }
    let Some(current) = sound_now() else { return false };
    if let Some(back) = change.back(&current) {
        let action = match back {
            Some(id) => match state::app().preset_exists(&id) {
                Ok(true) => Action::ApplyGeneral(id),
                // Пресет видалили, поки він чекав: «без обробки», а не застряглий пресет гри чи сцени.
                Ok(false) => Action::ApplyGeneral(FLAT.to_string()),
                Err(e) => {
                    state::log(&format!("play: preset {id} could not be read, its sound waits: {e}"));
                    return false;
                }
            },
            None => Action::Detach,
        };
        return switch_sound(action).is_some();
    }
    true
}

/// Схеми живлення для вибору «Висока», «Збалансована», «Економія».
pub struct Schemes {
    /// Ті, що є в системі.
    all: Vec<String>,
    /// Копії «Високої», які створила оптимізація Opti (Windows на ноутбуках ховає саму схему).
    copies: Vec<String>,
}

/// Схеми живлення системи: один запит на оновлення сторінки, далі `power_available`.
pub fn available_schemes() -> Schemes {
    let all = power::schemes().into_iter().map(|(guid, _)| guid).collect();
    let journal = Journal::load(&crate::tweakstate::journal_path());
    let copies = journal.get("_created_power_plans").and_then(|v| v.as_array()).into_iter().flatten();
    Schemes { all, copies: copies.filter_map(|g| g.as_str().map(String::from)).collect() }
}

impl Schemes {
    /// Який вибір умикає цю схему.
    pub fn power_of(&self, guid: &str) -> Option<Power> {
        let all = [Power::Saver, Power::Balanced, Power::High];
        all.into_iter().find(|p| p.scheme(&self.all, &self.copies).as_deref() == Some(guid))
    }
}

/// Чи є серед `schemes` (`available_schemes`) схема для цього вибору.
pub fn power_available(p: Power, schemes: &Schemes) -> bool {
    p == Power::Keep || p.scheme(&schemes.all, &schemes.copies).is_some()
}

/// Зміна схеми живлення, поки лише задумана.
fn plan_power(p: Power) -> Option<Change<String>> {
    if p == Power::Keep {
        return None;
    }
    let schemes = available_schemes();
    let after = p.scheme(&schemes.all, &schemes.copies)?;
    Some(Change { before: power::active()?, after })
}

fn set_power(change: Change<String>) -> Option<Change<String>> {
    (change.before == change.after || power::set_active(&change.after)).then_some(change)
}

fn undo_power(change: &Change<String>) -> bool {
    let Some(current) = power::active() else { return false };
    let Some(back) = change.back(&current) else { return true };
    // Попередню схему видалили, поки вона чекала: «Збалансована» є завжди.
    power::set_active(&back) || (!power::schemes().iter().any(|(g, _)| *g == back) && power::set_active(BALANCED))
}

/// Користувач сам змінив схему живлення оптимізацією: гра чи сцена, що закінчиться згодом, її вже
/// не повертає. Викликати після успішної зміни, з фонового потоку.
pub fn power_chosen_by_user() {
    // Не `play_lock`: стан, прочитаний аж тепер, теж спершу має забути живлення.
    let _one = lock_only();
    let late = reread_state(load_json);
    {
        let mut guard = rt();
        guard.state.forget_power();
        save(&guard);
    }
    if late {
        resume_late();
    }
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

/// Починає гру чи сцену, яку `put` кладе в стан `next`: записує її, змінює звук і живлення, як
/// задумано в `planned`, і записує вже те, що справді змінилося (його й повертає). `under_rule` —
/// звук чекає під правилом (`PlayState::under_rule`), його не перемикаємо. `None` — сесію не
/// вдалося записати, і нічого не змінено.
fn start_session(
    mut next: PlayState,
    planned: Undo,
    under_rule: bool,
    put: impl Fn(&mut PlayState, Undo),
) -> Option<Undo> {
    let (mut ahead, mut undo) = (next.clone(), planned.clone());
    ahead.pending.pass_ahead(&mut undo);
    put(&mut ahead, undo);
    if !save_ahead(&ahead) {
        return None;
    }
    let mut undo = Undo {
        sound: if under_rule { planned.sound } else { planned.sound.and_then(set_sound) },
        power: planned.power.and_then(set_power),
    };
    next.pending.pass_to(&mut undo);
    put(&mut next, undo.clone());
    let mut guard = rt();
    guard.state = next;
    save(&guard);
    Some(undo)
}

// ------------------------------------------------------------ гра

/// Фонова програма, якій можна знизити пріоритет: зараз він звичайний (свій пріоритет програми не
/// чіпаємо). Разом із тим, до чого повертатись.
fn to_lower(pid: u32) -> Option<Priority> {
    let (current, created) = procs::priority(pid)?;
    (current == NORMAL).then_some(Priority { pid, created, class: current })
}

/// Гра, якій можна підвищити пріоритет. Нижчий за звичайний вона успадковує від лаунчера, якому
/// пріоритет знизила попередня гра, — потім повертаємо звичайний.
fn to_raise(pid: u32) -> Option<Priority> {
    let (current, created) = procs::priority(pid)?;
    matches!(current, NORMAL | BELOW_NORMAL).then_some(Priority { pid, created, class: NORMAL })
}

fn start_game(pid: u32, created: u64, path: &str) {
    let settings = state::app().settings().game.clone();
    let title = title_of(path);
    // Поки лише план: пріоритети змінюємо, коли шлях назад уже на диску.
    let raised = if settings.priority { to_raise(pid) } else { None };
    let lowered: Vec<Priority> = if settings.background {
        procs::list()
            .into_iter()
            .filter(|(_, name)| BACKGROUND.contains(&name.as_str()))
            .filter_map(|(p, _)| to_lower(p))
            .collect()
    } else {
        Vec::new()
    };
    // A rule that outranks game mode keeps the sound; the game's preset waits under it.
    let over_scenes = state::app().settings().auto.over_scenes;
    let mut next = snapshot();
    let under = settings.sound.as_deref().filter(|_| over_scenes).and_then(|id| next.under_rule(id));
    let under_rule = under.is_some();
    let (seq, sound) = match under {
        Some((seq, change)) => (seq, Some(change)),
        None => (next.next_seq(), settings.sound.as_deref().and_then(plan_sound)),
    };
    let planned = Undo { sound, power: if settings.power { plan_power(Power::High) } else { None } };
    let mut session = GameSession {
        pid,
        created,
        path: path.to_string(),
        title: title.clone(),
        started: now(),
        undo: Undo::default(),
        raised,
        lowered,
        seq,
    };
    let plan = session.clone();
    let put = move |state: &mut PlayState, undo| state.game = Some(GameSession { undo, ..plan.clone() });
    let Some(undo) = start_session(next, planned, under_rule, put) else { return };
    let set = |p: &Priority, class: u32| procs::set_priority(p.pid, p.created, class);
    session.raised = session.raised.filter(|p| set(p, ABOVE_NORMAL));
    session.lowered.retain(|p| set(p, BELOW_NORMAL));
    {
        let mut guard = rt();
        if let Some(game) = guard.state.game.as_mut() {
            (game.raised, game.lowered) = (session.raised, session.lowered.clone());
        }
        save(&guard);
    }
    state::log(&format!(
        "play: game started: {title} ({path}), raised={}, lowered={}, power={}, sound={}",
        session.raised.is_some(),
        session.lowered.len(),
        undo.power.is_some(),
        undo.sound.is_some()
    ));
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

/// Дописує в журнал зіграні ігри. Не вдалося (файл зайнятий) — вони чекають у `play.json` до
/// наступної гри чи запуску Opti.
fn write_played() {
    let played = rt().state.played.clone();
    if played.is_empty() {
        return;
    }
    let written = GameLog::update(&games_path(), |log| {
        played.iter().for_each(|p| log.record(&p.path, &p.title, p.seconds, p.ended));
        true
    });
    match written {
        Ok(_) => rt().state.played.clear(),
        Err(e) => state::log(&format!("play: the game log is busy, the time waits: {e}")),
    }
    save(&rt());
}

/// Завершує ігровий режим. `record` — записати гру в журнал.
pub fn stop_game(record: bool) {
    finish_game(record, true);
}

/// Кнопка «Завершити зараз»: повертає все, а гра, що ще йде, режиму знову не вмикає.
pub fn end_game() {
    let _one = play_lock();
    let Some(process) = rt().state.game.as_ref().map(|g| (g.pid, g.created)) else { return };
    decline(&mut rt().game_off, [process]);
    finish_game(true, false);
    recheck_rules();
}

/// Гру позначили «не гра»: якщо режим увімкнула саме вона, він закінчується без запису в журнал.
pub fn drop_game(path: &str) {
    let _one = play_lock();
    let current = rt().state.game.as_ref().is_some_and(|g| games::normalize(&g.path) == games::normalize(path));
    if current {
        stop_game(false);
    }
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
    release_all();
}

/// Без Opti нікому помітити, що програма закрилася: закінчуємо гру, правило й сцену, яку ввімкнула
/// програма. Сцена, ввімкнена вручну, лишається.
fn release_all() {
    finish_game(true, false);
    let rule = rt().state.auto.take();
    if let Some(s) = rule {
        let now = rt().state.finish(s.seq, &Undo { sound: Some(s.change), power: None });
        undo(&now);
        save(&rt());
    }
    let by_app = rt().state.scene.as_ref().is_some_and(|s| s.by_app.is_some());
    if by_app {
        deactivate_scene_quietly();
    }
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
        let (path, title) = (session.path.clone(), session.title.clone());
        rt().state.played.push(Played { path, title, seconds, ended: now() });
    }
    save(&rt());
    write_played();
    state::log(&format!("play: game stopped: {} after {seconds} s", session.title));
    if state::app().settings().game.osd {
        state::app().show_osd(&i18n::t("osd.game_off"), &format!("{} · {}", session.title, format::duration(seconds)));
    }
    crate::ui::request_fill();
    if recheck {
        recheck_rules();
    }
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
        // Вимкнули й увімкнули режим — гра, яку завершили кнопкою, знову рахується.
        rt().game_off.clear();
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
    switch_scene(id);
}

/// Вмикає саме цю сцену; `None` — вимикає ту, що ввімкнена.
pub fn choose_scene(id: Option<&str>) {
    let _one = play_lock();
    let now = active_scene();
    if now.as_deref() != id {
        if let Some(id) = id.or(now.as_deref()) {
            switch_scene(id);
        }
    }
}

fn switch_scene(id: &str) {
    // Клавіша чи меню сцени під час виходу: нічого нового не вмикаємо.
    if CLOSING.load(Ordering::SeqCst) || !can_start() {
        return;
    }
    if active_scene().as_deref() == Some(id) {
        decline_scene(id);
        deactivate_scene();
    } else {
        let replaced = active_scene().is_some();
        activate_scene(id, None);
        // Нова сцена могла лишитися без свого звуку: правила знову діють.
        if replaced {
            recheck_rules();
        }
    }
}

/// Сцену вимикає сам користувач: її програми, що вже працюють, не вмикають її знову.
fn decline_scene(id: &str) {
    let by_app = rt().state.scene.as_ref().and_then(|s| s.by_app);
    let apps = state::app().settings().scenes.iter().find(|s| s.id == id).map(|s| s.apps.clone()).unwrap_or_default();
    let all = if apps.is_empty() { Vec::new() } else { procs::list() };
    let running = apps.iter().flat_map(|path| procs::instances(&all, path));
    let off: Vec<(u32, u64)> = by_app.into_iter().chain(running).collect();
    decline(&mut rt().scene_off, off);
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
    // Сцена могла лишитися без свого звуку: правила знову діють.
    recheck_rules();
}

fn activate_scene(id: &str, by_app: Option<(u32, u64)>) {
    let Some(scene) = state::app().settings().scenes.iter().find(|s| s.id == id).cloned() else { return };
    if active_scene().is_some() {
        deactivate_scene_quietly();
    }
    // A rule that outranks scenes keeps the sound; the scene's preset waits under it.
    let over_scenes = state::app().settings().auto.over_scenes;
    let mut next = snapshot();
    let under = scene.sound.as_deref().filter(|_| over_scenes).and_then(|id| next.under_rule(id));
    let under_rule = under.is_some();
    let (seq, sound) = match under {
        Some((seq, change)) => (seq, Some(change)),
        None => (next.next_seq(), scene.sound.as_deref().and_then(plan_sound)),
    };
    let planned = Undo { sound, power: plan_power(scene.power) };
    let put = |state: &mut PlayState, undo| state.scene = Some(SceneSession { id: id.to_string(), by_app, undo, seq });
    if start_session(next, planned, under_rule, put).is_none() {
        // Попередню сцену вже вимкнено.
        crate::ui::request_fill();
        return;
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
        recheck_rules();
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
/// Активне вікно питаємо в системи, коли настане час (див. `settled`); `None` — нової події не було.
static AUTO_QUEUE: Mutex<(Debounce<Option<procs::Foreground>>, bool)> = Mutex::new((Debounce(None), false));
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
fn schedule_auto(front: Option<procs::Foreground>) {
    let mut queue = AUTO_QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    queue.0.set(front, Instant::now() + AUTO_DELAY);
    // У тестах рішення приймає сам тест: потік змінював би звук посеред наступного.
    if !queue.1 && !cfg!(test) {
        queue.1 = true;
        std::thread::spawn(auto_worker);
    }
    AUTO_WAKE.notify_all();
}

/// Закінчилася сцена чи гра, що тримала правила на паузі: програма правила могла тим часом
/// закритися чи стати активною, а нової події «змінилося вікно» не буде.
fn recheck_rules() {
    if auto_wanted() || rt().state.auto.is_some() {
        schedule_auto(None);
    }
}

/// The window to decide by: the one in front now. After Alt+Tab the last event comes from the
/// switcher's own window (explorer.exe), when the program is already in front. The window from the
/// event stays only when there is none to ask about: Opti's own window or a minimized game.
fn settled(event: Option<procs::Foreground>, now: Option<procs::Foreground>) -> Option<procs::Foreground> {
    now.or(event)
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
            auto_decide(settled(front, procs::foreground(None)).as_ref());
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
    if settings.enabled && !settings.rules.is_empty() && !can_start() {
        return;
    }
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
            PlayState { auto: None, ..snapshot() }
        }
        (session, Some((rule, (pid, created)))) => {
            // Після оновлення програми процес може змінитися без зміни пресета.
            watch_exit(pid, created);
            let Some(current) = sound_now() else {
                state::log("play: the current sound could not be read, the rule waits");
                return;
            };
            let wanted = Some(rule.preset.clone());
            // Сцена чи гра, що почалася пізніше, тепер під правилом: порядок міняється, навіть коли
            // звук у них однаковий.
            let over = rt().state.session_over_rule();
            // До чого повертатись: що грало до правил. Якщо користувач сам перемкнув
            // пресет, поки діяло правило, — повертаємось уже до його вибору.
            let base = match &session {
                Some(s) if current == s.change.after && !over => s.change.before.clone(),
                _ => current.clone(),
            };
            let same = session
                .as_ref()
                .is_some_and(|s| games::normalize(&s.rule) == games::normalize(&rule.path) && s.change.after == wanted);
            if same && current == wanted && !over {
                return;
            }
            let mut next = snapshot();
            // The replaced rule session ends here: a scene or game above it now returns where
            // it would have (otherwise they would return to its preset and stay there).
            if let Some(s) = &session {
                next.hand_over(s.seq, &Undo { sound: Some(s.change.clone()), power: None });
            }
            let mut change = Change { before: base, after: wanted };
            if let Some(pending) = next.pending.sound.take() {
                pending.hand_over(&mut change);
            }
            let seq = next.next_seq();
            next.auto = Some(AutoSession { rule: rule.path.clone(), change: change.clone(), seq });
            if current != change.after {
                // Файл пресета міг бути зайнятий на старті: тоді бібліотека дочитує його тепер.
                let _ = state::app().preset_exists(&rule.preset);
                let mut ahead = next.clone();
                ahead.pending.sound = change.if_not_made(&current);
                if !save_ahead(&ahead) {
                    return;
                }
                if switch_sound(Action::ApplyGeneral(rule.preset.clone())).is_none() {
                    save(&rt());
                    return;
                }
            }
            next
        }
    };
    state::log(&format!("play: auto sound -> {:?}", next.auto.as_ref().map(|s| (&s.rule, &s.change.after))));
    {
        let mut guard = rt();
        guard.state = next;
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

/// Правила є, але чекають: звук тримає гра чи сцена (див. `PlayState::rules_paused`).
pub fn auto_paused() -> bool {
    let auto = state::app().settings().auto.clone();
    let guard = rt();
    auto.enabled
        && !auto.rules.is_empty()
        && guard.state.rules_paused(auto.over_scenes)
        && !guard.state.rule_over_session()
}

/// Пресет `id` видалено: сцена, гра чи правило, що мали до нього повернутися, повернуть «без обробки».
pub fn forget_preset(id: &str) {
    let _one = play_lock();
    let mut guard = rt();
    if guard.state.forget_sound(id, FLAT) {
        save(&guard);
    }
}

/// Програма, чиє правило зараз діє, і пресет. Правило на паузі не діє, хоч його сесія й триває.
pub fn auto_now() -> Option<(String, String)> {
    if auto_paused() {
        return None;
    }
    rt().state.auto.as_ref().map(|s| (s.rule.clone(), s.change.after.clone().unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use opti_core::play::scenes::SAVER;
    use opti_core::play::Scene;
    use opti_core::tweaks::engine::HIGH;
    use std::sync::atomic::AtomicU32;

    /// Скільки триває кожне перемикання: щоб одночасні дії справді перетиналися.
    const STEP: Duration = Duration::from_millis(100);
    static SOUND: Mutex<Option<String>> = Mutex::new(None);
    static FAIL_SOUND: AtomicBool = AtomicBool::new(false);
    static UNREADABLE: AtomicBool = AtomicBool::new(false);
    /// `play.json`, яким він був, коли звук ще не перемкнувся: його застав би збій Opti.
    static AT_SWITCH: Mutex<Option<String>> = Mutex::new(None);
    /// Процес «гри» і його пріоритет, коли звук ще не перемкнувся.
    static PLAYER: AtomicU32 = AtomicU32::new(0);
    static PRIORITY_AT_SWITCH: Mutex<Option<u32>> = Mutex::new(None);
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
        *AT_SWITCH.lock().unwrap_or_else(|e| e.into_inner()) = std::fs::read_to_string(state_path()).ok();
        *PRIORITY_AT_SWITCH.lock().unwrap_or_else(|e| e.into_inner()) =
            rt().state.game.is_none().then(|| procs::priority(PLAYER.load(Ordering::SeqCst))).flatten().map(|p| p.0);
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
        /// Схема, яку «видалили».
        pub static DELETED: Mutex<Option<&str>> = Mutex::new(None);

        pub fn schemes() -> Vec<(String, String)> {
            let deleted = *DELETED.lock().unwrap_or_else(|e| e.into_inner());
            let all = [super::SAVER, super::BALANCED, super::HIGH].into_iter().filter(|g| Some(*g) != deleted);
            all.map(|g| (g.to_string(), String::new())).collect()
        }

        pub fn active() -> Option<String> {
            Some(ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).clone())
        }

        pub fn set_active(guid: &str) -> bool {
            if !schemes().iter().any(|(g, _)| g == guid) {
                return false;
            }
            std::thread::sleep(super::STEP);
            *ACTIVE.lock().unwrap_or_else(|e| e.into_inner()) = guid.to_string();
            true
        }
    }

    fn scene(id: &str, sound: &str, power: Power) -> Scene {
        Scene { id: id.into(), name: None, sound: Some(sound.into()), power, apps: Vec::new(), hotkey: None }
    }

    /// Opti запустилася знову: стан — з файлу.
    fn restart() {
        let (state, unread) = load_state();
        let mut guard = rt();
        guard.state = state;
        guard.unread = unread;
    }

    /// Дві сцени, звук «flat», живлення «Збалансована», жодної сесії.
    fn setup() -> MutexGuard<'static, ()> {
        let serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        // Стеження з попереднього тесту бачило б справжні вікна цього ПК і втручалося б у цей тест.
        let left = rt().watcher.take();
        drop(left);
        // Своя тимчасова тека даних: справжні налаштування й play.json не чіпаємо.
        state::use_test_data_dir();
        state::app().update_settings(|s| {
            s.scenes = vec![scene("work", "voice", Power::Saver), scene("movie", "movie", Power::High)];
            s.auto.over_scenes = false;
        });
        {
            let mut guard = rt();
            guard.state = PlayState::default();
            guard.unread = false;
            guard.scene_off.clear();
            guard.game_off.clear();
        }
        AUTO_QUEUE.lock().unwrap_or_else(|e| e.into_inner()).0 = Debounce(None);
        *power::DELETED.lock().unwrap_or_else(|e| e.into_inner()) = None;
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

    /// After Alt+Tab the last event is the switcher's own window (explorer.exe), not the program
    /// the user moved to.
    #[test]
    fn the_window_in_front_now_beats_the_one_from_the_event() {
        let explorer = window((1, 10), "explorer.exe");
        let brave = window((2, 20), "brave.exe");
        assert_eq!(settled(Some(explorer), Some(brave.clone())), Some(brave.clone()));
        assert_eq!(settled(None, Some(brave.clone())), Some(brave.clone()));
        // Opti's own window or a minimized game in front: the last real window stays.
        assert_eq!(settled(Some(brave.clone()), None), Some(brave));
    }

    #[test]
    fn a_rule_paused_by_a_scene_is_not_shown_as_playing() {
        let _serial = setup();
        rule_for_x(false);
        front_x();
        assert_eq!((auto_now().is_some(), auto_paused()), (true, false));
        toggle_scene("movie");
        assert_eq!(current_sound().as_deref(), Some("movie"));
        assert_eq!((auto_now(), auto_paused()), (None, true));
        toggle_scene("movie");
        assert_eq!((auto_now().is_some(), auto_paused()), (true, false));
        // A rule that outranks the scene keeps playing, and is shown.
        rule_for_x(true);
        toggle_scene("movie");
        assert_eq!((auto_now().is_some(), auto_paused()), (true, false));
        // Without rules there is nothing to pause.
        state::app().update_settings(|s| s.auto = Default::default());
        auto_decide(None);
        assert_eq!((auto_now(), auto_paused()), (None, false));
        toggle_scene("movie");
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
                    s.game.sound = Some("movie".into());
                });
                start_game(0, 0, "test.exe");
                toggle_scene("movie");
                if game_first {
                    stop_game(false);
                } else {
                    toggle_scene("movie");
                }
                assert_eq!(current_sound().as_deref(), Some("movie"));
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
            assert_eq!(current_sound().as_deref(), Some("movie"));
            assert!(state_path().exists());
            power::set_active(HIGH);
            if manual {
                switch_sound(Action::ApplyGeneral("voice".into()));
            }
            restart();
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
        assert_eq!(current_sound().as_deref(), Some("movie"));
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
        assert_eq!(current_sound().as_deref(), Some("movie"), "back to the scene");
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
            assert_eq!(current_sound().as_deref(), Some("movie"), "without the toggle the scene wins");
            rule_for_x(true);
            front_x();
            assert_eq!(current_sound().as_deref(), Some("bass"), "with it the rule takes the sound back");
            if program_closes_first {
                auto_decide(None);
                assert_eq!(current_sound().as_deref(), Some("movie"));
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
        assert_eq!(current_sound().as_deref(), Some("movie"), "the scene outranks the rule again");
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

    fn me() -> (u32, u64) {
        let pid = std::process::id();
        (pid, procs::created(pid).expect("час"))
    }

    fn window(process: (u32, u64), path: &str) -> procs::Foreground {
        procs::Foreground { pid: process.0, created: process.1, path: path.into(), fullscreen: false }
    }

    /// Сцена «movie» вмикається програмою `path`; ігровий режим і правила вимкнено.
    fn scene_app(path: &str) {
        state::app().update_settings(|s| {
            s.scenes[1].apps = vec![path.into()];
            s.game.enabled = false;
            s.auto.enabled = false;
        });
    }

    #[test]
    fn scene_turned_off_by_hand_stays_off_while_its_app_runs() {
        let _serial = setup();
        let own = std::env::current_exe().expect("шлях").to_string_lossy().into_owned();
        scene_app(&own);
        on_event(Event::Foreground(window(me(), &own)));
        assert_eq!(active_scene().as_deref(), Some("movie"));
        toggle_scene("movie");
        on_event(Event::Foreground(window(me(), &own)));
        assert_eq!(active_scene(), None, "the user turned it off");
        // Увімкнена й вимкнена вручну, поки програма вже працює, — теж.
        rt().scene_off.clear();
        toggle_scene("movie");
        toggle_scene("movie");
        on_event(Event::Foreground(window(me(), &own)));
        assert_eq!(active_scene(), None, "turned on and off by hand");
        // Нова копія програми — новий запуск.
        on_event(Event::Foreground(window((me().0, me().1 + 1), &own)));
        assert_eq!(active_scene().as_deref(), Some("movie"));
    }

    #[test]
    fn scene_passes_to_the_second_window_of_its_app() {
        let _serial = setup();
        scene_app(r"C:\vlc.exe");
        on_event(Event::Foreground(window((10, 1), r"C:\vlc.exe")));
        scene_app_exited((10, 1), Some(window((11, 2), r"C:\VLC.exe")));
        assert_eq!(rt().state.scene.as_ref().and_then(|s| s.by_app), Some((11, 2)));
        assert_eq!(current_sound().as_deref(), Some("movie"));
        // Далі активне вікно іншої програми, а потім — програми іншої сцени.
        scene_app_exited((11, 2), Some(window((12, 3), r"C:\other.exe")));
        assert_eq!((active_scene(), current_sound().as_deref()), (None, Some("flat")));
        state::app().update_settings(|s| s.scenes[0].apps = vec![r"C:\word.exe".into()]);
        on_event(Event::Foreground(window((10, 1), r"C:\vlc.exe")));
        scene_app_exited((10, 1), Some(window((13, 4), r"C:\word.exe")));
        assert_eq!(active_scene().as_deref(), Some("work"));
    }

    /// Гра без змін пріоритетів, із живленням «Висока» і звуком «steps».
    fn game_settings() {
        state::app().update_settings(|s| {
            s.game = opti_core::settings::GameSettings {
                enabled: true,
                priority: false,
                background: false,
                osd: false,
                sound: Some("steps".into()),
                ..Default::default()
            };
        });
    }

    #[test]
    fn a_game_rejected_while_running_ends_and_is_not_recorded() {
        let _serial = setup();
        game_settings();
        let path = r"C:\Games\Rejected\r.exe";
        start_game(1, 1, path);
        if let Some(game) = rt().state.game.as_mut() {
            game.started -= 60;
        }
        drop_game(r"C:\other.exe");
        assert!(rt().state.game.is_some(), "another program");
        drop_game(&path.to_uppercase());
        assert!(rt().state.game.is_none());
        assert_eq!(current_sound().as_deref(), Some("flat"));
        let log = GameLog::load(&games_path()).expect("журнал");
        assert!(log.recent().iter().all(|r| r.path != path));
    }

    #[test]
    fn a_game_ended_by_the_button_does_not_start_again() {
        let _serial = setup();
        game_settings();
        let path = r"C:\Games\Ended\e.exe";
        on_event(Event::Foreground(window(me(), path)));
        assert_eq!(power::active().as_deref(), Some(HIGH));
        end_game();
        on_event(Event::Foreground(window(me(), path)));
        assert!(rt().state.game.is_none());
        assert_eq!((current_sound().as_deref(), power::active().as_deref()), (Some("flat"), Some(BALANCED)));
        // Новий запуск гри рахується.
        on_event(Event::Foreground(window((me().0, me().1 + 1), path)));
        assert!(rt().state.game.is_some());
        finish_game(false, false);
    }

    #[test]
    fn rules_are_decided_again_after_a_scene_that_paused_them() {
        let _serial = setup();
        rule_for_x(false);
        front_x();
        toggle_scene("movie");
        auto_decide(None);
        assert_eq!(current_sound().as_deref(), Some("movie"), "paused");
        toggle_scene("movie");
        assert_eq!(current_sound().as_deref(), Some("bass"), "back to the rule whose program is gone");
        let asked = AUTO_QUEUE.lock().unwrap_or_else(|e| e.into_inner()).0.take_due(Instant::now() + AUTO_DELAY);
        assert_eq!(asked, Some(None), "the front window is asked when the time comes");
        auto_decide(None);
        assert_eq!(current_sound().as_deref(), Some("flat"));
    }

    #[test]
    fn what_was_deleted_meanwhile_is_replaced_on_the_way_back() {
        let _serial = setup();
        *SOUND.lock().unwrap_or_else(|e| e.into_inner()) = Some("custom_404".into());
        *power::ACTIVE.lock().unwrap_or_else(|e| e.into_inner()) = SAVER.into();
        toggle_scene("movie");
        *power::DELETED.lock().unwrap_or_else(|e| e.into_inner()) = Some(SAVER);
        toggle_scene("movie");
        assert_eq!((current_sound().as_deref(), power::active().as_deref()), (Some(FLAT), Some(BALANCED)));
        assert!(rt().state.pending.is_empty());
    }

    /// Файл, який тримає інша програма: ні прочитати, ні змінити.
    fn lock(path: &std::path::Path) -> std::fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().read(true).share_mode(0).open(path).expect("замок")
    }

    #[test]
    fn a_preset_whose_file_is_busy_waits_instead_of_being_replaced() {
        let _serial = setup();
        state::app().update_settings(|s| {
            s.game.enabled = false;
            s.auto.enabled = false;
        });
        let presets = state::data_dir().join("presets");
        let preset = opti_core::audio::Preset::from_apo("custom_405", "test", "Preamp: -2 dB").expect("пресет");
        // У бібліотеці його немає: файл був зайнятий і на старті.
        let path = opti_core::audio::library::save_custom(&presets, &preset, true).expect("запис");
        *SOUND.lock().unwrap_or_else(|e| e.into_inner()) = Some("custom_405".into());
        toggle_scene("movie");
        let busy = lock(&path);
        toggle_scene("movie");
        let (sound, waits) = (current_sound(), rt().state.pending.sound.is_some());
        drop(busy);
        init();
        let _ = std::fs::remove_file(&path);
        assert_eq!((sound.as_deref(), waits), (Some("movie"), true));
        assert_eq!(current_sound().as_deref(), Some("custom_405"));
        assert!(rt().state.pending.is_empty());
    }

    /// Перемикання знає лише пресети з бібліотеки в пам'яті.
    #[test]
    fn a_preset_busy_at_startup_is_loaded_when_a_scene_or_a_rule_needs_it() {
        let _serial = setup();
        rule_for_x(false);
        let presets = state::data_dir().join("presets");
        for (id, by_rule) in [("custom_717", false), ("custom_718", true)] {
            let preset = opti_core::audio::Preset::from_apo(id, "test", "Preamp: -2 dB").expect("пресет");
            let path = opti_core::audio::library::save_custom(&presets, &preset, true).expect("запис");
            assert!(state::app().preset(id).is_none(), "на старті не прочитався");
            if by_rule {
                state::app().update_settings(|s| s.auto.rules[0].preset = id.into());
                front_x();
                auto_decide(None);
            } else {
                state::app().update_settings(|s| s.scenes[0].sound = Some(id.into()));
                toggle_scene("work");
                toggle_scene("work");
            }
            let _ = std::fs::remove_file(&path);
            assert!(state::app().preset(id).is_some(), "{id}");
        }
    }

    #[test]
    fn a_state_file_busy_at_startup_is_kept_and_resumed_later() {
        let _serial = setup();
        game_settings();
        state::app().update_settings(|s| (s.game.enabled, s.auto.enabled) = (false, false));
        // Гра, якої вже немає: звук «steps» і живлення «Висока» лишилися після збою Opti.
        start_game(1, 1, "test.exe");
        let saved = std::fs::read_to_string(state_path()).expect("стан");
        let busy = lock(&state_path());
        restart();
        toggle_scene("work");
        assert_eq!(active_scene(), None, "повернення сцени не було б де записати");
        drop(busy);
        assert_eq!(std::fs::read_to_string(state_path()).ok(), Some(saved), "непрочитаний файл не чіпаємо");
        assert_eq!((current_sound().as_deref(), power::active().as_deref()), (Some("steps"), Some(HIGH)));
        // Тепер файл читається: спершу повертається те, що було до гри, потім вмикається сцена.
        toggle_scene("work");
        assert!(rt().state.game.is_none());
        assert_eq!((current_sound().as_deref(), power::active().as_deref()), (Some("voice"), Some(SAVER)));
        assert_eq!(PlayState::load(&state_path()), rt().state);
        toggle_scene("work");
        assert_eq!((current_sound().as_deref(), power::active().as_deref()), (Some("flat"), Some(BALANCED)));
        assert!(!state_path().exists());
    }

    #[test]
    fn programs_start_nothing_while_the_state_file_is_unread() {
        let _serial = setup();
        game_settings();
        rule_for_x(false);
        let vlc = r"C:\vlc.exe";
        state::app().update_settings(|s| s.scenes[0].apps = vec![vlc.into()]);
        std::fs::write(state_path(), r#"{"last_seq":7}"#).expect("запис");
        let busy = lock(&state_path());
        restart();
        let game = r"C:\Games\Busy\b.exe";
        on_event(Event::Foreground(window(me(), game)));
        on_event(Event::Foreground(window(me(), vlc)));
        front_x();
        let state = snapshot();
        let system = (current_sound(), power::active());
        drop(busy);
        assert!(state.is_empty(), "{state:?}");
        assert_eq!((system.0.as_deref(), system.1.as_deref()), (Some("flat"), Some(BALANCED)));
        // Файл прочитався — усе знову вмикається.
        on_event(Event::Foreground(window(me(), game)));
        assert_eq!(rt().state.game.as_ref().map(|g| g.seq), Some(8));
        finish_game(false, false);
    }

    #[test]
    fn a_scene_from_the_late_file_is_not_replaced_by_a_program() {
        let _serial = setup();
        scene_app(r"C:\vlc.exe");
        toggle_scene("work");
        let busy = lock(&state_path());
        restart();
        // Файл звільняється, поки подія на нього чекає.
        let free = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            drop(busy);
        });
        on_event(Event::Foreground(window(me(), r"C:\vlc.exe")));
        free.join().expect("замок");
        assert_eq!((active_scene().as_deref(), current_sound().as_deref()), (Some("work"), Some("voice")));
        toggle_scene("work");
        assert_eq!((current_sound().as_deref(), power::active().as_deref()), (Some("flat"), Some(BALANCED)));
    }

    #[test]
    fn nothing_changes_when_the_new_session_cannot_be_written() {
        let _serial = setup();
        state::app().update_settings(|s| (s.game.enabled, s.auto.enabled) = (false, false));
        toggle_scene("work");
        game_settings();
        let busy = lock(&state_path());
        start_game(me().0, me().1, r"C:\Games\Unsaved\u.exe");
        let game = rt().state.game.is_some();
        let system = (current_sound(), power::active());
        drop(busy);
        assert!(!game);
        assert_eq!((system.0.as_deref(), system.1.as_deref()), (Some("voice"), Some(SAVER)));
        toggle_scene("work");
        assert_eq!((current_sound().as_deref(), power::active().as_deref()), (Some("flat"), Some(BALANCED)));
    }

    /// Opti впала посеред увімкнення: `start` почався, але встиг змінити лише `sound` і `power`.
    /// Наступний запуск усе одно повертає те, що було спочатку.
    fn crash_while(what: &str, start: impl Fn(), sound: Option<&str>, power: Option<&str>) {
        let _serial = setup();
        state::app().update_settings(|s| (s.game.enabled, s.auto.enabled) = (false, false));
        start();
        let written = AT_SWITCH.lock().unwrap_or_else(|e| e.into_inner()).take().expect("записано до перемикання");
        std::fs::write(state_path(), written).expect("запис");
        if let Some(sound) = sound {
            *SOUND.lock().unwrap_or_else(|e| e.into_inner()) = Some(sound.into());
        }
        if let Some(power) = power {
            *power::ACTIVE.lock().unwrap_or_else(|e| e.into_inner()) = power.into();
        }
        restart();
        state::app().update_settings(|s| s.auto.enabled = false);
        restore_leftovers();
        auto_decide(None);
        deactivate_scene();
        let case = format!("{what}, {sound:?}, {power:?}");
        assert_eq!((current_sound().as_deref(), power::active().as_deref()), (Some("flat"), Some(BALANCED)), "{case}");
        assert!(rt().state.is_empty(), "{case}");
    }

    #[test]
    fn a_crash_in_the_middle_of_turning_on_loses_no_way_back() {
        for power in [BALANCED, HIGH] {
            for sound in ["flat", "movie"] {
                crash_while("scene", || toggle_scene("movie"), Some(sound), Some(power));
            }
            for sound in ["flat", "steps"] {
                let game = || {
                    game_settings();
                    start_game(1, 1, "test.exe");
                };
                crash_while("game", game, Some(sound), Some(power));
            }
        }
        for sound in ["flat", "bass"] {
            let rule = || {
                rule_for_x(false);
                front_x();
            };
            crash_while("rule", rule, Some(sound), None);
        }
        // Нове правило замість попереднього: пресет ще старий або вже новий.
        for sound in ["bass", "voice"] {
            let next_rule = || {
                rule_for_x(false);
                front_x();
                state::app().update_settings(|s| s.auto.rules[0].preset = "voice".into());
                front_x();
            };
            crash_while("next rule", next_rule, Some(sound), None);
        }
        // Попередня сцена звуку ще не повернула.
        for sound in ["movie", "voice"] {
            let after_failed_undo = || {
                toggle_scene("movie");
                FAIL_SOUND.store(true, Ordering::SeqCst);
                toggle_scene("movie");
                FAIL_SOUND.store(false, Ordering::SeqCst);
                toggle_scene("work");
            };
            crash_while("after a failed undo", after_failed_undo, Some(sound), Some(BALANCED));
        }
    }

    #[test]
    fn a_failed_switch_leaves_the_saved_state_true() {
        let _serial = setup();
        rule_for_x(false);
        front_x();
        state::app().update_settings(|s| s.auto.rules[0].preset = "voice".into());
        FAIL_SOUND.store(true, Ordering::SeqCst);
        front_x();
        let after_rule = PlayState::load(&state_path());
        toggle_scene("movie");
        FAIL_SOUND.store(false, Ordering::SeqCst);
        assert_eq!(after_rule.auto.and_then(|a| a.change.after).as_deref(), Some("bass"));
        assert_eq!(PlayState::load(&state_path()), rt().state);
        assert!(rt().state.scene.as_ref().is_some_and(|s| s.undo.sound.is_none() && s.undo.power.is_some()));
        toggle_scene("movie");
        auto_decide(None);
        assert_eq!((current_sound().as_deref(), power::active().as_deref()), (Some("flat"), Some(BALANCED)));
    }

    #[test]
    fn a_state_file_that_is_gone_or_broken_no_longer_blocks_saving() {
        for broken in [false, true] {
            let _serial = setup();
            std::fs::write(state_path(), "{").expect("запис");
            let busy = lock(&state_path());
            restart();
            drop(busy);
            if !broken {
                std::fs::remove_file(state_path()).expect("видалення");
            }
            toggle_scene("work");
            assert_eq!(PlayState::load(&state_path()), rt().state, "broken: {broken}");
            toggle_scene("work");
            assert!(!state_path().exists());
        }
    }

    #[test]
    fn a_plan_chosen_before_a_late_read_stays() {
        let _serial = setup();
        game_settings();
        state::app().update_settings(|s| (s.game.enabled, s.auto.enabled) = (false, false));
        start_game(1, 1, "test.exe");
        let busy = lock(&state_path());
        restart();
        drop(busy);
        power_chosen_by_user();
        assert_eq!((current_sound().as_deref(), power::active().as_deref()), (Some("flat"), Some(HIGH)));
        assert!(!state_path().exists());
    }

    #[test]
    fn rules_are_decided_again_after_one_scene_replaces_another() {
        let _serial = setup();
        rule_for_x(false);
        state::app().update_settings(|s| s.scenes[0].sound = None);
        front_x();
        toggle_scene("movie");
        auto_decide(None);
        toggle_scene("work");
        assert_eq!(current_sound().as_deref(), Some("bass"), "back to the rule whose program is gone");
        let asked = AUTO_QUEUE.lock().unwrap_or_else(|e| e.into_inner()).0.take_due(Instant::now() + AUTO_DELAY);
        assert_eq!(asked, Some(None), "the front window is asked when the time comes");
        auto_decide(None);
        assert_eq!(current_sound().as_deref(), Some("flat"));
    }

    #[test]
    fn exit_ends_the_rule_and_the_scene_of_a_program_but_not_a_manual_one() {
        for by_app in [true, false] {
            let _serial = setup();
            rule_for_x(false);
            front_x();
            activate_scene("movie", by_app.then_some((1, 1)));
            release_all();
            assert!(auto_now().is_none());
            assert_eq!(active_scene().is_some(), !by_app);
            let expected = if by_app { ("flat", BALANCED) } else { ("movie", HIGH) };
            assert_eq!((current_sound().as_deref(), power::active().as_deref()), (Some(expected.0), Some(expected.1)));
            if !by_app {
                toggle_scene("movie");
                assert_eq!(current_sound().as_deref(), Some("flat"), "the way back is kept");
            }
        }
    }

    #[test]
    fn a_plan_chosen_during_a_scene_stays_after_it() {
        let _serial = setup();
        toggle_scene("movie");
        power_chosen_by_user();
        toggle_scene("movie");
        assert_eq!((current_sound().as_deref(), power::active().as_deref()), (Some("flat"), Some(HIGH)));
    }

    /// Процес, який «грає» 30 секунд.
    fn player() -> std::process::Child {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            // Otherwise it takes a lowered priority from whoever runs the tests.
            .creation_flags(NORMAL)
            .stdout(std::process::Stdio::null())
            .spawn()
            .expect("ping")
    }

    /// Збій між зміною пріоритету й записом лишив би його зміненим назавжди.
    #[test]
    fn the_way_back_for_priorities_is_saved_before_they_change() {
        let _serial = setup();
        game_settings();
        state::app().update_settings(|s| s.game.priority = true);
        let mut child = player();
        let pid = child.id();
        PLAYER.store(pid, Ordering::SeqCst);
        start_game(pid, procs::created(pid).expect("час"), r"C:\Games\Player\p.exe");
        let written = AT_SWITCH.lock().unwrap_or_else(|e| e.into_inner()).take().expect("записано");
        let saved: PlayState = serde_json::from_str(&written).expect("стан");
        let at_switch = PRIORITY_AT_SWITCH.lock().unwrap_or_else(|e| e.into_inner()).take();
        let running = procs::priority(pid).map(|p| p.0);
        let raised = rt().state.game.as_ref().and_then(|g| g.raised);
        let on_disk = PlayState::load(&state_path()).game.and_then(|g| g.raised);
        finish_game(false, false);
        let ended = procs::priority(pid).map(|p| p.0);
        PLAYER.store(0, Ordering::SeqCst);
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(saved.game.and_then(|g| g.raised).map(|p| p.pid), Some(pid), "written first");
        assert_eq!(at_switch, Some(NORMAL), "changed only after that");
        assert_eq!((running, raised.map(|p| p.pid), on_disk), (Some(ABOVE_NORMAL), Some(pid), raised));
        assert_eq!(ended, Some(NORMAL));
    }

    #[test]
    fn a_session_with_the_same_sound_as_the_rule_gets_it_back() {
        let _serial = setup();
        rule_for_x(false);
        front_x();
        state::app().update_settings(|s| s.scenes[1].sound = Some("bass".into()));
        toggle_scene("movie");
        // The toggle is turned on, then the rule gets another preset.
        rule_for_x(true);
        front_x();
        state::app().update_settings(|s| s.auto.rules[0].preset = "voice".into());
        front_x();
        assert_eq!(current_sound().as_deref(), Some("voice"));
        auto_decide(None);
        assert_eq!(current_sound().as_deref(), Some("bass"), "the scene is still on");
        toggle_scene("movie");
        assert_eq!(current_sound().as_deref(), Some("flat"));
    }

    /// Ідентифікатор видаленого пресета дістається наступному новому.
    #[test]
    fn a_new_preset_with_the_id_of_a_deleted_one_is_not_played_on_the_way_back() {
        let _serial = setup();
        *SOUND.lock().unwrap_or_else(|e| e.into_inner()) = Some("voice".into());
        toggle_scene("movie");
        forget_preset("voice");
        let on_disk = PlayState::load(&state_path());
        assert_eq!(on_disk, rt().state);
        toggle_scene("movie");
        assert_eq!(current_sound().as_deref(), Some("flat"));
    }

    #[test]
    fn a_game_played_while_the_log_is_busy_is_counted_later() {
        let _serial = setup();
        game_settings();
        let path = r"C:\Games\Busy\b.exe";
        let played = || {
            let log = GameLog::load(&games_path()).expect("журнал");
            log.recent().iter().find(|r| r.path == path).map(|r| (r.sessions, r.seconds))
        };
        if !games_path().exists() {
            GameLog::update(&games_path(), |log| log.suggest("other.exe", "Other", 1)).expect("запис");
        }
        start_game(1, 1, path);
        if let Some(game) = rt().state.game.as_mut() {
            game.started -= 60;
        }
        let busy = lock(&games_path());
        finish_game(true, false);
        drop(busy);
        assert_eq!(played(), None);
        // Opti restarted meanwhile.
        restart();
        write_played();
        let seconds = played().map(|p| p.1).unwrap_or_default();
        assert_eq!((played().map(|p| p.0), (60..70).contains(&seconds)), (Some(1), true));
        write_played();
        assert_eq!(played(), Some((1, seconds)), "once");
        assert!(rt().state.is_empty() && !state_path().exists());
    }

    #[test]
    fn a_game_started_with_a_lowered_priority_is_raised() {
        use std::os::windows::process::CommandExt;
        use std::process::Stdio;
        let mut child = std::process::Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .creation_flags(BELOW_NORMAL)
            .stdout(Stdio::null())
            .spawn()
            .expect("ping");
        let raised = to_raise(child.id()).filter(|p| procs::set_priority(p.pid, p.created, ABOVE_NORMAL));
        let now = procs::priority(child.id()).map(|(class, _)| class);
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!((raised.map(|p| p.class), now), (Some(NORMAL), Some(ABOVE_NORMAL)));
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
