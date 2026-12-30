//! Вікно програми. Живе лише в потоці інтерфейсу; інші потоки просять його
//! показати чи оновити через `request_*`.
//!
//! Коли вікно закривають, воно вивантажується повністю — у треї лишаються тільки
//! фонові служби. Наступне відкриття будує вікно заново.

use crate::models::bind;
use crate::state::{self, Action, Failure, Outcome, TAB_INPUT, TAB_OUTPUT};
use crate::status::Status;
use crate::{
    apoinstall, appearancepage, appspage, backdrop, cleanpage, denoiseplugin, discord, editor, fxdialog, healthpage,
    home, keyspage, playpage, startpage, tweakpage,
};
use crate::{curve, ApoSetup, Clean, Home, MainWindow, Palette, PresetRow, Shell, Sound, Startup, Theme, Tr, Tweaks};
use opti_core::audio::control::MicMove;
use opti_core::audio::denoise::Level;
use opti_core::audio::fx::Flow;
use opti_core::audio::{edit, switch, Engine, Filter, Preset, FLAT};
use opti_core::settings::{effective_motion, is_light, Motion, NavMode, WindowPlace};
use opti_core::{i18n, nav, splash, themes};
use opti_win::{system, winframe, winicon};
use slint::winit_030::winit::event::WindowEvent;
use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::winit_030::{EventResult, WinitWindowAccessor};
use slint::{ComponentHandle, SharedString, VecModel};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

thread_local! {
    static WINDOW: RefCell<Option<MainWindow>> = const { RefCell::new(None) };
    /// Коли вікно вперше намалювалося після запуску заставки (`watch_redraws`).
    static FIRST_PAINT: Cell<Option<Instant>> = const { Cell::new(None) };
    /// A hidden window shown again is cloaked until its first frame is drawn (`show`): this one,
    /// and since when.
    static CLOAKED: Cell<Option<(isize, Instant)>> = const { Cell::new(None) };
    /// Вікно згорнуте — живі виміри сплять (`set_minimized`).
    static MINIMIZED: Cell<bool> = const { Cell::new(false) };
    /// The window is hidden to the tray (minimized, or the tray icon clicked) but still loaded: it
    /// comes back on the same page, with the splash as any window that was not on screen.
    static HIDDEN: Cell<bool> = const { Cell::new(false) };
    /// The native window that got its title strip, icon and frame colours (`apply_icon`): a window
    /// opened again is a new one, made by winit only after `show` returns.
    static DRESSED: Cell<isize> = const { Cell::new(0) };
    /// The window has the keyboard focus (is the active window), and when it last lost it.
    static FOCUSED: Cell<bool> = const { Cell::new(false) };
    /// The refresh rate of the window's monitor, mHz, and when Windows was asked for it.
    static REFRESH: Cell<Option<(u32, Instant)>> = const { Cell::new(None) };
    /// The window has already been put somewhere since Opti started.
    static PLACED: Cell<bool> = const { Cell::new(false) };
    static FOCUS_LOST: Cell<Option<Instant>> = const { Cell::new(None) };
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
    /// Повідомлення під кривою (тон — чи це успіх); `None` — нічого не показувати.
    static STATUS: RefCell<Option<Status<bool>>> = const { RefCell::new(None) };
    /// Тека Equalizer APO і чи можна в неї писати (див. `writable`); `None` — ще не перевіряли.
    static WRITABLE: RefCell<Option<(PathBuf, bool)>> = const { RefCell::new(None) };
    /// Лише для знімків (`OPTI_SCREENSHOT_MIC=1`): показувати мікрофон так, ніби він має Equalizer APO.
    static SCREENSHOT_MIC: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Таймер заставки: живе лише поки йде заставка, після неї його звільнено.
    static CURVE: RefCell<CurveMotion> = RefCell::default();
    static SPLASH_TIMER: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
    /// Завантаження плагіна шумоприглушення: (чи триває, текст перебігу чи підсумку).
    static DENOISE: RefCell<(bool, String)> = const { RefCell::new((false, String::new())) };
    /// Screenshots only (`OPTI_SCREENSHOT_NAV_EXPANDED=1`): the menu is open, "on hover" as "always
    /// open" (the cursor is not on it).
    static SCREENSHOT_NAV: Cell<bool> = const { Cell::new(false) };
    /// Screenshot mode: the window keeps its own size and place and saves neither.
    static SCREENSHOT: Cell<bool> = const { Cell::new(false) };
    /// The window's place while it is a normal window (not maximized or minimized): a maximized
    /// window returns there, and it is what gets saved (`save_place`). The height is the one to ask
    /// winit for: the window's own minus what its title strip took from the system caption.
    static PLACE: Cell<Option<WindowPlace>> = const { Cell::new(None) };
    /// Logical pixels the title strip added to the window's height (`caption::taken_height`), set
    /// once the strip is there; 0 before, when the window is as high as winit was asked.
    static TAKEN: Cell<f32> = const { Cell::new(0.0) };
    /// The window shown has to come to the front once its native window is made.
    static TO_FRONT: Cell<bool> = const { Cell::new(false) };
    /// A new window was placed maximized: it is maximized right after it is shown.
    static MAXIMIZE_ON_SHOW: Cell<bool> = const { Cell::new(false) };
}

/// Рівні шумоприглушення в порядку пігулок картки «Мікрофон» (`Sound.denoise-level`).
const LEVELS: [Level; 4] = [Level::Off, Level::Light, Level::Medium, Level::Strong];

/// Показати вікно — з будь-якого потоку.
pub fn request_show() {
    let _ = slint::invoke_from_event_loop(open_window);
}

fn open_window() {
    // A window hidden to the tray is not on screen: it opens with the splash, as one unloaded does.
    let visible = window().is_some_and(|ui| ui.window().is_visible());
    let splash = splash::wanted_on_open(visible, splash_on());
    state::log(&format!("window: open visible={visible} hidden={} splash={splash}", HIDDEN.get()));
    launch(splash);
}

/// A click on the tray icon, like a taskbar button: the active window hides to the tray, otherwise
/// it opens or comes to the front. Pressing the icon activates the taskbar first, so "active" is
/// also a window that lost the focus just before the click.
pub fn request_toggle() {
    let _ = slint::invoke_from_event_loop(|| {
        if let Some(ui) = window() {
            let shown = ui.window().is_visible() && !MINIMIZED.get() && !HIDDEN.get();
            let lost = FOCUS_LOST.get().map(|t| t.elapsed());
            let active = FOCUSED.get() || lost.is_some_and(|t| t < JUST_ACTIVE);
            state::log(&format!("tray: shown={shown} focused={} lost={lost:?}", FOCUSED.get()));
            if shown && active {
                hide_to_tray(&ui);
                return;
            }
        }
        open_window();
    });
}

/// How long after losing the focus a window still counts as the active one for a tray click.
const JUST_ACTIVE: Duration = Duration::from_millis(1000);

/// Hides the window to the tray: no taskbar button, live measurements asleep; it stays loaded.
fn hide_to_tray(ui: &MainWindow) {
    save_place();
    HIDDEN.set(true);
    let _ = ui.hide();
    set_minimized(true);
}

/// Whether the window is maximized (the title strip shows "restore" then).
fn maximized(ui: &MainWindow) -> bool {
    ui.window().with_winit_window(|w| w.is_maximized()) == Some(true)
}

/// The window's own handle, once the native window exists.
pub(crate) fn hwnd(ui: &MainWindow) -> Option<isize> {
    ui.window()
        .with_winit_window(|w| match w.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(h)) => Some(h.hwnd.get()),
            _ => None,
        })
        .flatten()
}

/// Оновити вікно, якщо воно відкрите, — з будь-якого потоку.
pub fn request_refresh() {
    let _ = slint::invoke_from_event_loop(|| {
        VIEWED.with(|v| v.borrow_mut().take());
        STATUS.with(|s| s.borrow_mut().take());
        refresh();
    });
}

/// Оновити вікно, нічого не скидаючи (вибраний пресет, повідомлення), — з будь-якого потоку.
pub fn request_fill() {
    let _ = slint::invoke_from_event_loop(refresh);
}

/// Equalizer APO setup state on the install buttons, from any thread.
pub fn request_apo_setup() {
    let _ = slint::invoke_from_event_loop(|| {
        if let Some(ui) = window() {
            fill_apo_setup(&ui);
        }
    });
}

fn fill_apo_setup(ui: &MainWindow) {
    let setup = ui.global::<ApoSetup>();
    let (busy, status, failed) = apoinstall::view();
    setup.set_can_install(apoinstall::supported());
    setup.set_busy(busy);
    setup.set_status(status.into());
    setup.set_failed(failed);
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

/// Відкриває розділ. Живі виміри Головної працюють, лише поки її видно.
pub fn open_page(page: &str) {
    let Some(page) = nav::resolve(page, state::app().sound_available()) else {
        return;
    };
    if page != "appearance" {
        keyspage::leave();
    }
    let left = PAGE.with(|p| p.replace(page.to_string()));
    if left == "apps" && page != "apps" {
        appspage::leave();
    }
    if left == "startup" && page != "startup" {
        startpage::leave();
    }
    if left == "tweaks" && page != "tweaks" {
        crate::livepc::bench::forget();
    }
    if left == "play" && page != "play" {
        crate::dial::forget();
    }
    if left == "health" && page != "health" {
        healthpage::leave();
    }
    enter(page);
    rewatch();
    if let Some(ui) = window() {
        let shell = ui.global::<Shell>();
        shell.set_page_side(if nav::below(page, &left) { 1 } else { -1 });
        shell.set_page(page.into());
        // The names over the page close on a section, as a dropdown does.
        shell.set_nav_open(false);
        fill(&ui);
    }
}

/// Вмикає виміри лише відкритого розділу, і лише поки вікно є й не згорнуте.
fn rewatch() {
    let (current, shown) = (page(), window().is_some() && !MINIMIZED.get());
    home::watch(matches!(current.as_str(), "home" | "tweaks") && shown);
}

/// The user works in Opti's window now.
pub fn focused() -> bool {
    FOCUSED.get()
}

/// The timer of a picture that moves about every `period`. It is a whole number of the monitor's refreshes, less
/// a half: the frame is then ready in time for the refresh it is meant for. Restarted when a frame is shown.
pub fn beat(ui: &MainWindow, period: Duration) -> Duration {
    let (rate, read) = REFRESH.get().unwrap_or((60_000, Instant::now()));
    if REFRESH.get().is_none() || read.elapsed() > Duration::from_secs(2) {
        let asked = ui.window().with_winit_window(|w| w.current_monitor().and_then(|m| m.refresh_rate_millihertz()));
        // Windows says 0 or 1 Hz for some virtual displays.
        let rate = asked.flatten().filter(|&r| r >= 20_000).unwrap_or(60_000);
        REFRESH.set(Some((rate, Instant::now())));
        return beat_at(rate, period);
    }
    beat_at(rate, period)
}

fn beat_at(millihertz: u32, period: Duration) -> Duration {
    let refresh = 1000.0 / f64::from(millihertz);
    let count = (period.as_secs_f64() / refresh).round().max(1.0);
    Duration::from_secs_f64((count - 0.5) * refresh)
}

/// Some of the window is on screen, not under another one. A snapshot is taken wherever the window is.
pub fn in_sight(ui: &MainWindow) -> bool {
    SCREENSHOT.get() || hwnd(ui).is_some_and(opti_win::system::in_sight)
}

/// Home is open and the window is neither minimized nor in the tray.
pub fn home_shown() -> bool {
    shown("home")
}

/// The same of any page.
pub fn shown(own: &str) -> bool {
    page() == own && window().is_some_and(|ui| ui.window().is_visible()) && !MINIMIZED.get() && !HIDDEN.get()
}

/// Згортання вікна присипляє виміри, розгортання — відновлює. Вікно, лише закрите іншим, міряє далі:
/// Windows не повідомляє про перекриття надійно.
pub fn set_minimized(minimized: bool) {
    if minimized {
        // Комбінацію, натиснуту в іншій програмі, не зберігаємо.
        keyspage::leave();
    }
    MINIMIZED.set(minimized);
    rewatch();
}

/// Підготувати дані розділу, який відкривається.
fn enter(page: &str) {
    match page {
        "sound" => {
            // Права на теку могли змінитися поза Opti.
            WRITABLE.take();
            let oversized = state::app().take_oversized_presets();
            if oversized > 0 {
                store_status_count("edit.oversized", false, oversized);
            }
            sync_mic_section();
        }
        "clean" => cleanpage::open(),
        "startup" => startpage::open(),
        "tweaks" => {
            tweakpage::open();
            if let Some(ui) = window() {
                home::fill_bench(&ui);
            }
        }
        "health" => healthpage::open(),
        "apps" => appspage::open(),
        _ => {}
    }
}

/// Оновити Головну чи модель на «Оптимізації», якщо їх видно (викликається потоком вимірів раз на секунду).
pub fn refresh_home() {
    let Some(ui) = window() else { return };
    match page().as_str() {
        "home" => home::fill(&ui),
        "tweaks" => home::fill_bench(&ui),
        _ => {}
    }
}

/// Оновити «Стан ПК», якщо його видно (зібрані дані й дії вкладки).
pub fn refresh_health() {
    if page() == "health" {
        if let Some(ui) = window() {
            healthpage::fill(&ui);
        }
    }
}

/// Показати повідомлення під кривою (у потоці інтерфейсу): ключ перекладу.
pub fn set_status(key: &'static str, ok: bool) {
    STATUS.with(|s| *s.borrow_mut() = Some(Status::new(key, ok)));
    refresh();
}

/// Те саме, з числом для `{count}` у тексті.
pub fn set_status_count(key: &'static str, ok: bool, count: usize) {
    store_status_count(key, ok, count);
    refresh();
}

fn store_status_count(key: &'static str, ok: bool, count: usize) {
    let status = Status::new(key, ok).with("count", crate::status::Arg::Text(count.to_string()));
    STATUS.with(|s| *s.borrow_mut() = Some(status));
}

/// Прибрати повідомлення під кривою: його привід минув. Вікно оновлює викликач.
pub fn clear_status() {
    STATUS.take();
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

pub(crate) fn window() -> Option<MainWindow> {
    WINDOW.with(|w| w.borrow().as_ref().map(|ui| ui.clone_strong()))
}

/// Вікно, що вже є, або щойно збудоване.
fn ensure_window() -> Option<MainWindow> {
    if let Some(ui) = window() {
        return Some(ui);
    }
    let Ok(ui) = build() else {
        state::log("window: could not be created");
        return None;
    };
    state::log("window: built");
    place(&ui);
    WINDOW.with(|w| *w.borrow_mut() = Some(ui.clone_strong()));
    Some(ui)
}

/// Whether the interface moves: the chosen level, or by the PC and Windows (`effective_motion`).
pub fn motion_on() -> bool {
    // A separate `let`: `home::tier` must not run under the settings guard.
    let setting = state::app().settings().motion;
    effective_motion(setting, home::tier(), system::animations_on()) != Motion::Off
}

/// Whether the window opens with the splash: it is on, and so are the animations.
pub fn splash_on() -> bool {
    // A separate `let`: `motion_on` takes the settings too.
    let setting = state::app().settings().splash;
    setting && motion_on()
}

/// Size of the first window, logical pixels (`preferred-width` and `-height` in main.slint).
const FIRST_SIZE: (f32, f32) = (1120.0, 720.0);

/// Puts a new window in the middle of the monitor it was on last time, or of the main one. Opened again from the
/// tray it stands where the user has left it. A window too big for the monitor's work area is made smaller: on a laptop
/// at 150 % the usual height goes under the taskbar.
fn place(ui: &MainWindow) {
    // A new native window: no title strip yet.
    TAKEN.set(0.0);
    if SCREENSHOT.get() {
        return;
    }
    let saved = state::app().settings().window;
    let saved = saved.filter(|p| winframe::on_screen(p.x, p.y));
    let wanted = saved.map_or(FIRST_SIZE, |p| (p.width, p.height));
    let (size, middle) = winframe::fit(wanted, saved.map(|p| (p.x, p.y)));
    let again = PLACED.replace(true);
    let (x, y) = saved.filter(|_| again && size == wanted).map_or(middle, |p| (p.x, p.y));
    ui.window().set_position(slint::PhysicalPosition::new(x, y));
    ui.window().set_size(slint::LogicalSize::new(size.0, size.1));
    PLACE.set(Some(WindowPlace { x, y, width: size.0, height: size.1, maximized: false }));
    MAXIMIZE_ON_SHOW.set(saved.is_some_and(|p| p.maximized));
}

/// Remembers the place of a normal window after it moved or changed size: the corner from `Moved`
/// itself, the size once Slint has taken the new one in (this hook runs before Slint sees the
/// event). Restored from maximized, the window moves before its size changes, so the size read on
/// `Moved` would still be the maximized one.
fn track_place(ui: &MainWindow, event: &WindowEvent) {
    match event {
        WindowEvent::Moved(p) => {
            if let Some(mut place) = normal_place(ui) {
                (place.x, place.y) = (p.x, p.y);
                PLACE.set(Some(place));
            }
        }
        WindowEvent::Resized(_) => slint::Timer::single_shot(Duration::ZERO, || {
            if let Some((ui, mut place)) = window().and_then(|ui| normal_place(&ui).map(|p| (ui, p))) {
                let size = ui.window().size().to_logical(ui.window().scale_factor());
                if size.width > 0.0 && size.height > 0.0 {
                    (place.width, place.height) = (size.width, size.height - TAKEN.get());
                    PLACE.set(Some(place));
                }
            }
        }),
        _ => {}
    }
}

/// The place remembered so far (the window's own at first), if the window is a normal one now.
/// Windows itself is asked, not winit: winit learns of a maximize only after the move to the
/// maximized place, which then passed for the normal one.
fn normal_place(ui: &MainWindow) -> Option<WindowPlace> {
    if !hwnd(ui).is_some_and(winframe::is_normal) {
        return None;
    }
    Some(PLACE.get().unwrap_or_else(|| {
        let (position, size) = (ui.window().position(), ui.window().size().to_logical(ui.window().scale_factor()));
        let height = size.height - TAKEN.get();
        WindowPlace { x: position.x, y: position.y, width: size.width, height, maximized: false }
    }))
}

/// Saves where the window is, for the next start: its normal place and whether it is maximized.
/// Only a change is written.
pub fn save_place() {
    if SCREENSHOT.get() {
        return;
    }
    let Some(ui) = window() else {
        return;
    };
    let Some(place) = PLACE.get() else {
        return;
    };
    // Slint is asked, not winit as in `maximized`: winit takes a minimized window for a normal one.
    let place = WindowPlace { maximized: ui.window().is_maximized(), ..place };
    let app = state::app();
    // A separate `let`: the `settings()` guard must not live into `update_settings`.
    let saved = app.settings().window;
    if saved != Some(place) && place.usable() {
        app.update_settings(|s| s.window = Some(place));
    }
}

/// Показує вікно; якщо його вивантажено — будує заново.
pub fn show() {
    let Some(ui) = ensure_window() else {
        return;
    };
    ui.global::<Shell>().set_page(page().into());
    enter(&page());
    fill(&ui);
    // Windows drops what a hidden window showed, and Slint draws a window shown again only on the
    // next turn of the event loop: in between the window is blank, a white flash. The first show
    // has no such gap (Slint draws before it shows). So a hidden window is shown cloaked and
    // uncloaked after its first frame (`watch_redraws`), or after `CLOAK_WAIT` without one.
    if let Some(native) = hwnd(&ui).filter(|_| !ui.window().is_visible()) {
        winframe::cloak(native, true);
        CLOAKED.set(Some((native, Instant::now())));
        slint::Timer::single_shot(CLOAK_WAIT, || uncloak("no frame"));
    }
    let _ = ui.show();
    apply_icon();
    // Під час першого показу до запуску циклу подій рідне вікно ще не створене — повторюємо вже в циклі.
    let _ = slint::invoke_from_event_loop(apply_icon);
    ui.window().set_minimized(false);
    if MAXIMIZE_ON_SHOW.replace(false) {
        ui.window().set_maximized(true);
    }
    HIDDEN.set(false);
    set_minimized(false);
    // Over the others, whoever asked for it: the start of Opti, a tray click, Opti started again. A new
    // window has no native one yet: Slint makes it on the next turn of the event loop (`watch_redraws`).
    TO_FRONT.set(hwnd(&ui).is_none());
    if let Some(hwnd) = hwnd(&ui) {
        to_front(hwnd);
    }
}

fn to_front(hwnd: isize) {
    // A snapshot leaves the user where they are.
    if !SCREENSHOT.get() {
        let active = winframe::to_front(hwnd);
        state::log(&format!("window: in front active={active}"));
    }
}

/// The longest a window shown again stays cloaked when it draws no frame (minimized, say).
const CLOAK_WAIT: Duration = Duration::from_millis(300);

/// Shows the window cloaked by `show`, if it still is.
fn uncloak(why: &str) {
    if let Some((native, since)) = CLOAKED.take() {
        winframe::cloak(native, false);
        state::log(&format!("window: uncloaked after {} ms ({why})", since.elapsed().as_millis()));
    }
}

/// Puts the launch screen of this moment on the window. Returns whether it goes on; at its end the window
/// is as if there had been none.
fn apply_splash(ui: &MainWindow, ms: u32, ready: Option<u32>) -> bool {
    let shell = ui.global::<Shell>();
    let frame = splash::frame(ms, ready);
    if frame.veil < 1.0 {
        crate::livepc::splash::hand_over();
    }
    if frame.veil > 0.0 {
        let size = ui.window().size();
        let eye = ui.global::<crate::Appearance>().get_eye();
        let picture = crate::livepc::splash::picture(
            [size.width as i32, size.height as i32],
            &eye,
            ms as f32 / 1000.0,
            frame.pull,
        );
        shell.set_splash_picture(picture);
    }
    shell.set_splash(!frame.done);
    shell.set_splash_veil(frame.veil);
    shell.set_splash_label(frame.label);
    shell.set_splash_bar(frame.bar);
    shell.set_splash_intro(frame.intro);
    if frame.done {
        end_splash(&shell);
    }
    !frame.done
}

/// Frees the pictures of the launch screen.
fn end_splash(shell: &Shell) {
    shell.set_splash_picture(slint::Image::default());
    crate::livepc::splash::end();
}

/// Один обробник подій winit на кожне створене вікно: перший `RedrawRequested` рушає годинник
/// заставки, а коли Windows втратила вміст вікна — рендерер віддає на екран усе вікно, а не лише
/// змінене (правка №3 у `vendor/README.md`).
fn watch_redraws(ui: &MainWindow) {
    ui.window().on_winit_window_event(|window, event| {
        // The first event of a new native window: its title strip, icon and frame colours, after
        // this event (the strip recalculates the frame, which sends the window more events).
        let native = window.with_winit_window(|w| match w.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
            _ => 0,
        });
        if let Some(native) = native.filter(|&h| h != 0 && h != DRESSED.get()) {
            DRESSED.set(native);
            slint::Timer::single_shot(Duration::ZERO, move || {
                apply_icon();
                if TO_FRONT.take() {
                    to_front(native);
                }
            });
        }
        if let WindowEvent::Focused(focused) = event {
            if !focused && crate::keycapture::active() {
                opti_win::keys::cancel_capture();
            }
            if FOCUSED.get() && !focused {
                FOCUS_LOST.set(Some(Instant::now()));
            }
            if !FOCUSED.get() && *focused {
                // After this event: the window is still handling it.
                slint::Timer::single_shot(Duration::ZERO, recheck_engine);
            }
            FOCUSED.set(*focused);
        }
        let lost = match event {
            // WM_PAINT від системи має недійсну область; winit надсилає подію до `DefWindowProcW`,
            // тож область ще не очищена. Власні перемальовування winit її не мають.
            WindowEvent::RedrawRequested => {
                crate::livepc::drawn();
                crate::dial::drawn();
                if FIRST_PAINT.get().is_none() {
                    FIRST_PAINT.set(Some(Instant::now()));
                }
                // The frame is drawn right after this event: uncloak once it is.
                if CLOAKED.get().is_some() {
                    let _ = slint::invoke_from_event_loop(|| uncloak("drawn"));
                }
                // The splash frame is taken at the moment it is drawn. Frames come every 11.8 ms
                // (170 Hz monitor), and a 16 ms timer moved the splash the same step on frames
                // 11, 11 and 28 ms apart, so the motion pulsed.
                if SPLASH_TIMER.with(|t| t.borrow().is_some()) {
                    if let Some(ui) = self::window() {
                        if splash_step(&ui) {
                            // `draw` clears the pending redraw right after this event: ask for the
                            // next frame once it is done.
                            let _ = slint::invoke_from_event_loop(|| {
                                if let Some(ui) = self::window() {
                                    ui.window().request_redraw();
                                }
                            });
                        }
                    }
                }
                window.with_winit_window(|w| {
                    matches!(w.window_handle().map(|h| h.as_raw()), Ok(RawWindowHandle::Win32(h)) if system::has_update_region(h.hwnd.get()))
                }) == Some(true)
            }
            WindowEvent::Resized(_)
            | WindowEvent::Occluded(_)
            | WindowEvent::ScaleFactorChanged { .. }
            | WindowEvent::ThemeChanged(_) => true,
            _ => false,
        };
        // A new size (also after a DPI change): the backdrop image follows it in physical pixels.
        if let WindowEvent::Resized(size) = event {
            if let Some(ui) = self::window() {
                backdrop::resized(&ui, size.width, size.height);
            }
        }
        if matches!(event, WindowEvent::Resized(_)) {
            if let Some(ui) = self::window() {
                ui.global::<Shell>().set_maximized(maximized(&ui));
            }
        }
        if let Some(ui) = self::window() {
            track_place(&ui, event);
        }
        if matches!(event, WindowEvent::Occluded(_) | WindowEvent::Resized(_)) {
            let minimized = window.with_winit_window(|w| w.is_minimized()) == Some(Some(true));
            if minimized != MINIMIZED.get() {
                set_minimized(minimized);
            }
            // Minimizing hides Opti to the tray (the user's wish, 25.11.2026): no taskbar button.
            // After this event: the window is still handling it.
            if minimized && !HIDDEN.get() {
                slint::Timer::single_shot(Duration::ZERO, || {
                    if let Some(ui) = self::window() {
                        hide_to_tray(&ui);
                    }
                });
            }
        }
        if lost {
            i_slint_renderer_software::request_full_present();
        }
        EventResult::Propagate
    });
}

/// Запуск вікна: з `splash` — із заставкою (див. `opti_core::splash`), інакше як `show`.
/// Заставка вмикається до першого `show()`, тож першим кадром уже йде вона.
pub fn launch(splash: bool) {
    if !splash {
        show();
        return;
    }
    crate::livepc::splash::begin();
    let Some(ui) = ensure_window() else {
        crate::livepc::splash::end();
        return;
    };
    apply_splash(&ui, 0, None);
    // Годинник заставки йде від першого малювання вікна: рідне вікно створюється й малюється вже в циклі
    // подій, тож відлік від `show()` з'їв би початок (заплющене око) ще за кадром. Програмний рендерер
    // не має `set_rendering_notifier`, тому беремо `RedrawRequested` з winit (див. `watch_redraws`).
    FIRST_PAINT.set(None);
    let shown = Instant::now();
    show();
    // The frames themselves move the splash (`watch_redraws`); this timer only keeps it going
    // while the window doesn't paint (minimized, hidden) and ends it with the window gone.
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(100), move || {
        let Some(ui) = window() else {
            SPLASH_TIMER.with(|t| t.borrow_mut().take());
            crate::livepc::splash::end();
            return;
        };
        // Вікно, що так і не намалювалося (згорнуте, сховане), не тримає заставку вічно.
        if FIRST_PAINT.get().is_none() && shown.elapsed() > PAINT_WAIT {
            FIRST_PAINT.set(Some(Instant::now()));
        }
        splash_step(&ui);
    });
    SPLASH_TIMER.with(|t| *t.borrow_mut() = Some(timer));
}

/// Puts the splash frame of this moment on the window, once its clock runs (first paint). Returns
/// whether the splash goes on; at its end the timer is stopped and freed.
fn splash_step(ui: &MainWindow) -> bool {
    let Some(start) = FIRST_PAINT.get() else {
        return true;
    };
    let ms = elapsed_ms(start);
    let running = apply_splash(ui, ms, crate::livepc::splash::ready_at(ms));
    if !running {
        SPLASH_TIMER.with(|t| t.borrow_mut().take());
    }
    running
}

/// Скільки чекати першого малювання, перш ніж запустити годинник заставки без нього.
const PAINT_WAIT: Duration = Duration::from_secs(3);

fn elapsed_ms(start: Instant) -> u32 {
    u32::try_from(start.elapsed().as_millis()).unwrap_or(u32::MAX)
}

/// Чи світла Opti зараз: вибрана тема або тема Windows (окремий `let`: захисник `settings()` не має
/// дожити до виклику далі).
pub fn light_theme() -> bool {
    let theme = crate::state::app().settings().theme.clone();
    is_light(&theme, system::apps_light)
}

/// `light_theme` at the start of the program, for `setting_changed` to compare with.
pub fn start_mode() {
    LIGHT.set(light_theme());
}

/// Ставить на вікно значок, що відповідає темі Opti (у потоці інтерфейсу).
pub fn apply_icon() {
    let dark = !light_theme();
    let icon = crate::eyes::icon(&state::app().settings().eye, dark);
    winicon::apply_to_ui_windows(&icon);
    state::app().set_tray_icon(icon);
    // On the first show the native window appears only now (see `show`).
    if let Some(ui) = window() {
        apply_caption(&ui, state::app().settings().nav());
        apply_frame(&ui);
    }
}

/// Height of Opti's title strip and width of its buttons, logical pixels: `Theme.title-h`, the
/// capsule of `CaptionButtons` at its right end and the hidden menu's one at its left end, each
/// with the 12 px beside it.
const TITLE_HEIGHT: u32 = 40;
const TITLE_BUTTONS: u32 = 126 + 12;
const MENU_BUTTON: u32 = 46 + 12;

/// Opti's own title strip on the native window, once it exists; with the hidden menu its left end
/// is the menu button, not a part to drag the window by.
fn apply_caption(ui: &MainWindow, nav: NavMode) {
    if let Some(hwnd) = hwnd(ui) {
        opti_win::caption::install(hwnd, TITLE_HEIGHT, TITLE_BUTTONS);
        TAKEN.set(opti_win::caption::taken_height(hwnd) as f32 / ui.window().scale_factor());
        opti_win::caption::set_left(hwnd, if nav == NavMode::Hidden { MENU_BUTTON } else { 0 });
    }
}

thread_local! {
    /// Window, eye and mode the title bar was last painted for.
    static FRAME: RefCell<Option<(isize, String, bool)>> = const { RefCell::new(None) };
    /// The mode everything outside the window follows now (`apply_mode`): light or dark.
    static LIGHT: Cell<bool> = const { Cell::new(false) };
}

/// Title bar in the theme's background colour with the text that sits on that background
/// (`bg-text`), without a border line, instead of the Windows accent colour on an active window. Repeated only
/// when the window, eye or mode changed.
fn apply_frame(ui: &MainWindow) {
    let Some(hwnd) = hwnd(ui) else {
        return;
    };
    let dark = !light_theme();
    let key = (hwnd, backdrop::eye(), dark);
    if FRAME.with(|f| f.borrow().as_ref() == Some(&key)) {
        return;
    }
    let p = themes::palette(&key.1, dark);
    let rgb = |hex: &str| {
        let c = themes::Rgba::parse(hex).unwrap_or(themes::Rgba { r: 0.0, g: 0.0, b: 0.0, a: 1.0 });
        let byte = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
        [byte(c.r), byte(c.g), byte(c.b)]
    };
    winframe::color(hwnd, rgb(&p.bg), rgb(&p.bg_text), dark);
    FRAME.with(|f| *f.borrow_mut() = Some(key));
}

/// A system setting changed (`WM_SETTINGCHANGE`). winit then gives the window the light or dark
/// mode of Windows apps again (the window has no theme of its own in winit), which can differ from
/// Opti's: the caption buttons took the wrong mode. Paint the title bar again once the window has
/// had the message too; the broadcast reaches the windows one after another. The `auto` theme and
/// animations follow Windows here.
pub(crate) fn setting_changed() {
    slint::Timer::single_shot(Duration::from_millis(250), || {
        FRAME.with(|f| f.borrow_mut().take());
        if light_theme() != LIGHT.get() {
            apply_mode();
        } else if let Some(ui) = window() {
            apply_frame(&ui);
            ui.global::<Theme>().set_motion(motion_on());
        }
    });
}

/// The theme mode (`light`, `dark` or `auto`): saved, then shown.
pub(crate) fn set_theme(theme: &str) {
    state::app().update_settings(|s| s.theme = theme.into());
    apply_mode();
}

/// Everything that follows the light or dark mode: the window icon and the tray icon
/// (the palette changes in `fill`).
fn apply_mode() {
    start_mode();
    apply_icon();
    refresh();
    crate::livepc::follow();
    crate::dial::follow();
}

/// Interface language: saved, the tray tooltip retold in it, the window refilled.
pub(crate) fn set_language(lang: &str) {
    i18n::set_language(lang);
    let lang = i18n::language();
    let app = state::app();
    app.update_settings(|s| s.language = lang.into());
    let current = app.sound_view().preset;
    app.announce(&Ok(current), false);
    refresh();
}

pub fn refresh() {
    if let Some(ui) = window() {
        fill(&ui);
    }
}

/// Equalizer APO installed or removed outside Opti (its own installer, say): the window catches up
/// when the user comes back to it, not only after it is hidden and shown again. One registry read.
/// "Sound" is filled anyway: the output device may have been switched in Windows meanwhile.
fn recheck_engine() {
    let app = state::app();
    if app.engine().is_some() != app.engine_seen() {
        state::log("engine: changed outside Opti");
        refresh();
    } else if page() == "sound" && !editor::active() {
        refresh();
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

/// Дія над мікрофоном із вікна. Підказка в треї — про вивід, тож її не чіпаємо.
/// Поки Opti не керує конфігом, нічого не робить (кнопки й так неактивні, див. [`mic_allowed`]).
fn act_mic(action: MicMove) {
    if !mic_allowed() {
        return;
    }
    let viewed = match &action {
        MicMove::Apply(id) => Some(id.clone()),
        _ => None,
    };
    let outcome = state::app().perform_mic(action);
    if outcome == Err(Failure::NoFavorites) {
        // Обхід мікрофона, а повертатися нема до чого: загальний текст говорить про обрані виводу.
        set_status("mic.err.nolast", false);
    } else {
        show_result(&outcome, viewed);
    }
}

/// Дії мікрофона (пресети й редактор на «Ввід», обхід, шумоприглушення) — лише коли Opti керує
/// конфігом: інакше перезапис конфігу поставив би виводу «flat» без попередження. Картка
/// «Мікрофон» тоді каже, що зробити; ядро (`control::perform_mic`) теж відмовить.
pub(crate) fn mic_allowed() -> bool {
    state::app().engine().and_then(|e| e.current()).is_some()
}

/// Секція мікрофона в конфігу — за пристроями (Equalizer APO на мікрофоні могли ввімкнути поза
/// Opti). Поки редагують пресет, у конфігу чернетка: її не затираємо.
fn sync_mic_section() {
    if !editor::active() {
        state::app().sync_mic_section();
    }
}

/// Завантажує плагін шумоприглушення у фоновому потоці: одне завантаження за раз,
/// наявний плагін не перевстановлюється.
fn install_denoise() {
    if DENOISE.with(|d| d.borrow().0) {
        return;
    }
    if denoiseplugin::installed() {
        refresh();
        return;
    }
    DENOISE.with(|d| *d.borrow_mut() = (true, i18n::t("mic.dn.working")));
    refresh();
    std::thread::spawn(|| {
        // Збій усередині не має лишити кнопку назавжди «зайнятою». Діє лише в debug і тестах:
        // у release `panic = "abort"` (Cargo.toml), і паніка там просто завершує програму.
        let result = std::panic::catch_unwind(denoiseplugin::install)
            .unwrap_or_else(|_| Err(denoiseplugin::Fail::Copy("panic in install".into())));
        let _ = slint::invoke_from_event_loop(move || {
            let text = match &result {
                Ok(()) => i18n::t("mic.dn.done"),
                Err(fail) => i18n::t(fail.message_key()),
            };
            DENOISE.with(|d| *d.borrow_mut() = (false, text));
            // Плагін на місці — рядок шумоприглушення з'являється в конфігу з поточним рівнем.
            // Поки редагують пресет, конфіг перепише сам редактор.
            if result.is_ok() && !editor::active() {
                state::app().rewrite_config();
            }
            refresh();
        });
    });
}

/// «Звук» Windows на вкладці «Запис» — там змінюють формат мікрофона.
fn open_sound_settings() {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    if let Err(error) = std::process::Command::new(format!(r"{root}\System32\control.exe")).arg("mmsys.cpl,,1").spawn()
    {
        state::log(&format!("sound settings: control.exe not started: {error}"));
    }
}

/// Показує результат дії, що вже виконана (закріплення пристрою).
fn finish(outcome: Outcome) {
    finish_with(outcome, None);
}

fn finish_with(outcome: Outcome, viewed: Option<String>) {
    state::app().announce(&outcome, false);
    show_result(&outcome, viewed);
}

fn show_result(outcome: &Outcome, viewed: Option<String>) {
    // Дія показала, що права вже не ті, що під час проби: перевіряємо теку ще раз.
    let seen = WRITABLE.with_borrow(|w| w.as_ref().map(|(_, ok)| *ok));
    if matches!((outcome, seen), (Ok(_), Some(false)) | (Err(Failure::Denied), Some(true))) {
        WRITABLE.take();
    }
    VIEWED.with(|v| *v.borrow_mut() = viewed);
    let status = outcome.as_ref().err().map(|failure| Status::new(failure.message_key(), false));
    STATUS.with(|s| *s.borrow_mut() = status);
    refresh();
}

/// Чи відкрито вкладку «Ввід» сторінки «Звук».
pub(crate) fn input_tab() -> bool {
    window().is_some_and(|ui| ui.global::<Sound>().get_tab() == TAB_INPUT)
}

fn build() -> Result<MainWindow, slint::PlatformError> {
    let ui = MainWindow::new()?;
    watch_redraws(&ui);
    let app = state::app();

    ui.global::<Tr>().on_lookup(|key, lang| i18n::tl(&lang, &key).into());

    let sound = ui.global::<Sound>();
    sound.set_mic_shown(state::MIC);
    // Клік по пресету діє на вкладку, де по ньому клікнули: «Ввід» — на мікрофон, вивід не змінюється.
    sound.on_apply(|id| {
        if input_tab() {
            act_mic(MicMove::Apply(id.to_string()));
        } else {
            act(Action::Apply(id.to_string()));
        }
    });
    let weak = ui.as_weak();
    sound.on_tab_changed(move || {
        VIEWED.with(|v| v.borrow_mut().take());
        STATUS.with(|s| s.borrow_mut().take());
        // Підсумок завантаження плагіна — теж, якщо воно вже скінчилось.
        DENOISE.with(|d| {
            let mut d = d.borrow_mut();
            if !d.0 {
                d.1.clear();
            }
        });
        // Категорії у вкладок різні.
        if let Some(ui) = weak.upgrade() {
            ui.global::<Sound>().set_category("all".into());
        }
        if input_tab() {
            sync_mic_section();
        }
        refresh();
    });
    sound.on_mic_bypass(|| {
        if !editor::active() {
            act_mic(MicMove::Bypass);
        }
    });
    sound.on_set_denoise(|index| {
        if let Some(level) = usize::try_from(index).ok().and_then(|i| LEVELS.get(i)) {
            if !editor::active() {
                act_mic(MicMove::Denoise(*level));
            }
        }
    });
    sound.on_install_denoise(install_denoise);
    sound.on_open_denoise_page(|| {
        system::open(denoiseplugin::PAGE_URL);
    });
    sound.on_open_sound_settings(open_sound_settings);
    sound.on_volume_step(editor::step_volume);
    sound.on_open_devices(|| fxdialog::open(if input_tab() { Flow::Capture } else { Flow::Render }));
    sound.on_fix_mic_effects(|| fxdialog::open_to_fix(Flow::Capture));
    sound.on_toggle_device(|guid| fxdialog::toggle(&guid));
    sound.on_apply_devices(fxdialog::apply);
    sound.on_close_devices(fxdialog::close);
    sound.on_open_device_selector(fxdialog::open_selector);
    // Поки пресет редагується, дії зі вікна не змінюють звук (клавіші й трей поза цим правилом).
    // Цифри 1–9 і 0 — обрані й обхід виводу: на вкладці «Ввід» вони нічого не роблять.
    sound.on_apply_index(|index| match index {
        _ if editor::active() || input_tab() => {}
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
    sound.on_detach(|| {
        if !editor::active() {
            act(Action::Detach);
        }
    });
    sound.on_pin_device(|id| {
        if !editor::active() {
            finish(state::app().pin_device(&id));
        }
    });
    sound.on_unpin_device(|id| {
        if !editor::active() {
            let outcome = state::app().unpin(&id);
            fxdialog::note_failure(&outcome);
            finish(outcome);
        }
    });
    sound.on_filter_changed(refresh);
    // Розмір вікна змінився: крива йде за ним сама, точки редактора перебудовуємо.
    let weak = ui.as_weak();
    sound.on_curve_at(|done, _, width, height| curve_at(done, width, height));
    sound.on_chart_resized(move || {
        let Some(ui) = weak.upgrade() else { return };
        if editor::active() {
            editor::sync(&ui);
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
    sound.on_grant_access(move || {
        // Запит UAC і зміна прав тривають секунди — не в потоці інтерфейсу.
        if let Some(engine) = app.engine() {
            std::thread::spawn(move || {
                let granted = system::grant_modify(engine.dir());
                state::log(&format!("engine: write access granted: {granted:?}"));
                let _ = slint::invoke_from_event_loop(move || {
                    WRITABLE.take();
                    VIEWED.take();
                    match granted {
                        Some(true) => {
                            clear_status();
                            refresh();
                        }
                        Some(false) => set_status("engine.grant_failed", false),
                        None => set_status("engine.grant_cancelled", false),
                    }
                });
            });
        }
    });

    ui.global::<ApoSetup>().on_install(apoinstall::start);
    crate::livepc::connect(&ui);

    let home_global = ui.global::<Home>();
    home_global.on_open_page(|page| {
        if page == DOWNLOAD_APO {
            apoinstall::start();
        } else if page.starts_with("ms-settings:") {
            opti_win::system::open(&page);
        } else {
            open_page(&page);
        }
    });

    let clean = ui.global::<Clean>();
    clean.on_toggle(|key| cleanpage::toggle(&key));
    clean.on_select_all(cleanpage::select_all);
    clean.on_clean(cleanpage::start_clean);
    clean.on_rescan(cleanpage::rescan);
    clean.on_size_text(|bytes, partial| cleanpage::size_text(bytes as u64, partial).into());
    startpage::connect(&ui.global::<Startup>());
    let tweaks = ui.global::<Tweaks>();
    tweaks.on_toggle(|id, on| tweakpage::toggle(&id, on));
    tweaks.on_profile(|id| tweakpage::use_profile(&id));
    tweaks.on_track(tweakpage::track);
    tweaks.on_apply(tweakpage::apply);
    tweaks.on_reset(tweakpage::reset);
    tweaks.on_set_restore_point(tweakpage::set_restore_point);
    playpage::connect(&ui);
    crate::dial::connect(&ui);
    healthpage::connect(&ui);
    appspage::connect(&ui);

    let shell = ui.global::<Shell>();
    shell.on_open_page(|page| open_page(&page));
    // A light theme becomes dark and the other way round.
    shell.on_toggle_theme(|| set_theme(if light_theme() { "dark" } else { "light" }));
    // The title strip's buttons (the system caption is gone, `opti_win::caption`). Minimize hides
    // Opti to the tray, as the system minimize does (`watch_redraws`).
    shell.on_window_minimize(|| {
        if let Some(ui) = window() {
            hide_to_tray(&ui);
        }
    });
    shell.on_window_maximize(|| {
        if let Some(ui) = window() {
            ui.window().set_maximized(!maximized(&ui));
        }
    });
    shell.on_window_close(|| {
        if let Some(ui) = window() {
            // As the system close: `on_close_requested` below unloads the window.
            let _ = ui.window().dispatch_event_with_result(slint::platform::WindowEvent::CloseRequested);
        }
    });
    appearancepage::connect(&ui);
    keyspage::connect(&ui);

    ui.window().on_close_requested(|| {
        // Незбережену чернетку відкидаємо й повертаємо звук, що грав до редагування.
        editor::cancel();
        keyspage::leave();
        // Вікно «Пристрої» — теж, якщо зміни не виконуються: нове вікно програми почне з «Виводу».
        fxdialog::forget();
        home::watch(false);
        // Залишки процесу з правами «Стану ПК» у %TEMP% (ruling 10).
        healthpage::forget();
        save_place();
        HIDDEN.set(false);
        // Вивантажуємо вікно трохи згодом: просто зараз воно ще обробляє власну подію.
        slint::Timer::single_shot(Duration::from_millis(50), || {
            WINDOW.with(|w| w.borrow_mut().take());
            crate::livepc::forget();
            crate::dial::forget();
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

/// The curve on "Sound": the shape it flows from, the one it flows to, and since when.
#[derive(Default)]
struct CurveMotion {
    from: Vec<f64>,
    to: Vec<f64>,
    since: Option<Instant>,
}

impl CurveMotion {
    /// The shape at this moment.
    fn shown(&self) -> Vec<f64> {
        let at = self.since.map_or(1.0, |t| t.elapsed().as_secs_f64() / CURVE_TIME.as_secs_f64());
        curve::between(&self.from, &self.to, at)
    }
}

/// As long as `morph` in `sound.slint` runs.
const CURVE_TIME: Duration = Duration::from_millis(180);

/// A new shape of the curve; the page flows to it from what it shows now (`curve_at`).
pub(crate) fn set_curve(sound: &Sound, filters: &[Filter]) {
    let to = curve::levels(filters);
    let new = CURVE.with_borrow_mut(|c| {
        let new = c.to != to;
        if new {
            *c = CurveMotion { from: c.shown(), to, since: Some(Instant::now()) };
        }
        new
    });
    if new {
        sound.set_curve_no(sound.get_curve_no() + 1);
    }
}

/// The curve as it is drawn now; `done` — the motion is over (or there is none).
fn curve_at(done: bool, width: f32, height: f32) -> crate::Curve {
    let levels = CURVE.with_borrow(|c| if done { c.to.clone() } else { c.shown() });
    let (line, area) = curve::paths(&levels, f64::from(width), f64::from(height));
    crate::Curve { line: line.into(), area: area.into() }
}

/// Число зі знаком «мінус» замість дефіса: «−5».
fn signed(value: f64) -> String {
    edit::shown_number(value, i18n::language()).replace('-', "−")
}

/// Підсилення пресета для великої картки: «Гучність  +6 дБ»; порожньо, коли його немає.
/// Його задають у редакторі на «Ввід», а діє воно й на виводі — тож видно на обох вкладках.
fn gain_label(gain: f64) -> String {
    if gain == 0.0 {
        return String::new();
    }
    let plus = if gain > 0.0 { "+" } else { "" };
    format!("{}  {plus}{} {}", i18n::t("edit.volume"), signed(gain), i18n::t("unit.db"))
}

/// `#rrggbb[aa]` from `data/themes.json` as a Slint colour (the data is checked by the core tests).
pub(crate) fn slint_color(hex: &str) -> slint::Color {
    let byte = |v: f32| (v * 255.0).round() as u8;
    themes::Rgba::parse(hex)
        .map(|c| slint::Color::from_argb_u8(byte(c.a), byte(c.r), byte(c.g), byte(c.b)))
        .unwrap_or_default()
}

/// The theme palette in the shape of the Slint `Palette` struct (`ui/theme.slint`).
fn slint_palette(p: &themes::Palette) -> Palette {
    Palette {
        bg: slint_color(&p.bg),
        card: slint_color(&p.card),
        raised: slint_color(&p.raised),
        hover: slint_color(&p.hover),
        track: slint_color(&p.track),
        knob: slint_color(&p.knob),
        border: slint_color(&p.border),
        outline: slint_color(&p.outline),
        text: slint_color(&p.text),
        text_2: slint_color(&p.text_2),
        text_3: slint_color(&p.text_3),
        bg_text: slint_color(&p.bg_text),
        bg_text_2: slint_color(&p.bg_text_2),
        bg_text_3: slint_color(&p.bg_text_3),
        invert: slint_color(&p.invert),
        invert_text: slint_color(&p.invert_text),
        disabled_fill: slint_color(&p.disabled_fill),
        disabled_knob: slint_color(&p.disabled_knob),
        ring_1: slint_color(&p.ring_1),
        ring_2: slint_color(&p.ring_2),
        ring_3: slint_color(&p.ring_3),
        ring_lit: slint_color(&p.ring_lit),
        ok: slint_color(&p.ok),
        bad: slint_color(&p.bad),
        warn: slint_color(&p.warn),
        rail_text: slint_color(&p.rail_text),
        rail_tile: slint_color(&p.rail_tile),
        radius: p.radius,
    }
}

fn fill(ui: &MainWindow) {
    let app = state::app();
    let sound_on = app.sound_available();
    ui.global::<Shell>().set_sound_available(sound_on);
    fill_apo_setup(ui);
    // Рушій зник, а відкрито «Звук» — переходимо на Головну. Чернетку редактора й вікно
    // «Порядок обраних» закриваємо, як при закритті вікна: інакше вони з'явилися б знову,
    // щойно рушій повернеться.
    if !sound_on && page() == "sound" {
        PAGE.with(|p| *p.borrow_mut() = "home".into());
        ui.global::<Shell>().set_page("home".into());
        rewatch();
        ORDER_OPEN.with(|o| *o.borrow_mut() = false);
        fxdialog::forget();
        editor::cancel();
    }
    let settings = app.settings().clone();

    let dark = !light_theme();
    ui.global::<Theme>().set_dark(dark);
    ui.global::<crate::Appearance>().set_eye(settings.eye.as_str().into());
    ui.global::<Theme>().set_eye(settings.eye.as_str().into());
    ui.global::<Theme>().set_motion(motion_on());
    ui.global::<Theme>().set_p(slint_palette(&themes::palette(&settings.eye, dark)));
    crate::livepc::show_accent(ui);
    let shell = ui.global::<Shell>();
    let nav = match settings.nav() {
        NavMode::Hover if SCREENSHOT_NAV.get() => NavMode::Open,
        nav => nav,
    };
    shell.set_settings_unsaved(app.settings_unsaved());
    shell.set_nav_mode(nav.id().into());
    apply_caption(ui, nav);
    backdrop::refresh(ui);
    apply_frame(ui);
    ui.global::<Tr>().set_lang(i18n::language().into());
    // Розділ «Звук» читає конфіг Equalizer APO, тож оновлюється, лише поки його видно. Відкриття
    // сторінки теж проходить тут, а поза нею з `Sound` беруть хіба що стан редактора (нижче).
    if page() == "sound" {
        fill_sound(ui, &settings);
    }

    // У режимі редагування велика картка показує чернетку, а не вибраний пресет.
    editor::sync(ui);

    match page().as_str() {
        "home" => home::fill(ui),
        "clean" => cleanpage::fill(ui),
        "startup" => startpage::fill(ui),
        "tweaks" => tweakpage::fill(ui),
        "play" => playpage::fill(ui),
        "health" => healthpage::fill(ui),
        "apps" => appspage::fill(ui),
        "appearance" => {
            appearancepage::fill(ui);
            keyspage::fill(ui);
        }
        _ => {}
    }
}

/// Розділ «Звук»: велика картка, список пресетів, швидке перемикання, стан рушія й пристроїв.
fn fill_sound(ui: &MainWindow, settings: &opti_core::settings::Settings) {
    let app = state::app();
    let engine = app.engine();
    let current = app.sound_view().preset;
    let current = current.as_deref();
    let favorites = app.favorites();
    let is_favorite = |id: &str| favorites.iter().any(|f| f == id);

    let sound = ui.global::<Sound>();
    let tab = sound.get_tab().to_string();
    let input = tab == TAB_INPUT;
    // Що грає на вкладці: на «Ввід» — пресет мікрофона (систему питаємо, лише коли його показують).
    let mut mic = if SCREENSHOT_MIC.with(|m| m.get()) {
        screenshot_mic(settings)
    } else if input {
        app.mic_view()
    } else {
        state::MicView::default()
    };
    // Поки редагують чернетку мікрофона, у конфігу може бути вона (її ще немає в бібліотеці):
    // показуємо те, що грало до редагування і куди повернуть «Скасувати».
    if let Some(before) = editor::mic_before() {
        mic.preset = before;
    }
    let shown = if input { mic.preset.as_deref() } else { current };
    let remembered = if input { Some(settings.sound.mic.preset.clone()) } else { settings.sound.last_preset.clone() };

    // Що показує велика картка: розглянутий пресет вкладки, інакше активний, інакше останній.
    let on_tab = |id: &str| app.preset(id).filter(|p| state::listed(&tab, p));
    let Some(viewed) = VIEWED
        .with(|v| v.borrow().clone())
        .and_then(|id| on_tab(&id))
        .or_else(|| shown.and_then(on_tab))
        .or_else(|| remembered.as_deref().and_then(on_tab))
        .or_else(|| app.preset(FLAT))
    else {
        return;
    };
    let viewed = &viewed;
    set_curve(&sound, &viewed.filters);
    sound.set_view_custom(!viewed.builtin);
    sound.set_view_id(viewed.id.as_str().into());
    sound.set_view_name(app.preset_name(viewed).into());
    sound.set_view_desc(app.preset_desc(viewed).into());
    sound.set_view_category(i18n::t(&format!("cat.{}", viewed.category.id())).into());
    sound.set_view_active(shown == Some(viewed.id.as_str()));
    sound.set_preamp(format!("{}  {} {}", i18n::t("sound.preamp"), signed(viewed.preamp()), i18n::t("unit.db")).into());
    sound.set_view_gain(gain_label(viewed.gain).into());
    sound.set_filters_label(format!("{}  {}", i18n::t("sound.filters"), viewed.filters.len()).into());
    let status = STATUS.with(|s| s.borrow().clone());
    sound.set_status(status.as_ref().map(Status::text).unwrap_or_default().into());
    sound.set_status_ok(status.is_some_and(|s| s.tone));

    // Список із фільтром за категорією та пошуком.
    let category = sound.get_category().to_string();
    let query = sound.get_query().trim().to_lowercase();
    let library = app.library();
    let rows: Vec<PresetRow> = library
        .all()
        .iter()
        .filter(|p| state::listed(&tab, p) && (category == "all" || p.category.id() == category))
        .filter(|p| {
            query.is_empty()
                || app.preset_name(p).to_lowercase().contains(&query)
                || app.preset_desc(p).to_lowercase().contains(&query)
        })
        .map(|p| row(p, is_favorite(&p.id), shown == Some(p.id.as_str()), p.id == viewed.id))
        .collect();
    drop(library);
    sound.set_active_id(rows.iter().find(|r| r.active).map(|r| r.id.clone()).unwrap_or_default());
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
    sound.set_engine_writable(engine.as_ref().is_some_and(writable));
    let row = app.device_row();
    sound.set_device_id(row.id.into());
    sound.set_device_text(row.text.into());
    sound.set_device_pinned(row.pinned);
    sound.set_device_can_pin(row.can_pin);
    sound.set_devices_note(row.any_pinned);
    fxdialog::fill(&sound);
    sound.set_mic_apo(mic.apo);
    if input {
        fill_mic(&sound, &mic, settings);
    }
    sound.set_managed(current.is_some());
    sound.set_bypassed(current == Some(FLAT));
}

/// Чи можна писати в теку рушія. Проба створює й видаляє файл, тож відповідь пам'ятаємо, доки не
/// зміниться тека або не скинуть `WRITABLE` (відкриття сторінки, «Надати доступ», відмова в записі).
fn writable(engine: &Engine) -> bool {
    WRITABLE.with_borrow_mut(|known| match known {
        Some((dir, ok)) if dir == engine.dir() => *ok,
        _ => {
            let ok = engine.writable();
            *known = Some((engine.dir().to_path_buf(), ok));
            ok
        }
    })
}

/// Картка «Мікрофон»: мікрофони, що грає, шумоприглушення.
fn fill_mic(sound: &Sound, mic: &state::MicView, settings: &opti_core::settings::Settings) {
    let app = state::app();
    sound.set_mic_name(state::mic_names(&mic.devices).into());
    // Секції мікрофона в конфігу ще немає (конфіг не Opti) — пресет невідомий.
    sound.set_mic_preset_name(mic.preset.as_deref().map_or_else(|| "—".into(), |id| app.name_of(id)).into());
    sound.set_mic_bypassed(mic.preset.as_deref() == Some(FLAT));
    let level = LEVELS.iter().position(|l| *l == settings.sound.mic.denoise).unwrap_or(0);
    sound.set_denoise_level(level as i32);
    sound.set_denoise_ready(denoiseplugin::installed());
    let (busy, status) = DENOISE.with(|d| d.borrow().clone());
    sound.set_denoise_busy(busy);
    sound.set_denoise_status(status.into());
    sound.set_mic_rate_warning(state::rate_warning(&mic.devices));
    sound.set_mic_effects_off(state::effects_warning(&mic.devices));
    // OPTI_SCREENSHOT_DISCORD=1 — лише для знімків: ніби в Discord увімкнено обхід обробки.
    let discord = std::env::var_os("OPTI_SCREENSHOT_DISCORD").is_some() || discord::bypasses();
    sound.set_mic_discord_bypass(discord);
}

/// Мікрофон для знімків (`OPTI_SCREENSHOT_MIC=1`): справжні назви мікрофонів, ніби на першому
/// стоїть Equalizer APO; `OPTI_SCREENSHOT_MIC_RATE=<Гц>` — ще й інша частота формату,
/// `OPTI_SCREENSHOT_MIC_EFFECTS_OFF=1` — ще й вимкнені в Windows ефекти.
fn screenshot_mic(settings: &opti_core::settings::Settings) -> state::MicView {
    let mut first = opti_win::devices::list_flow(Flow::Capture).into_iter().next().unwrap_or_else(|| {
        opti_win::devices::FlowDevice {
            guid: "{screenshot}".into(),
            name: "Microphone".into(),
            flow: Flow::Capture,
            apo: true,
            partial: false,
            effects_off: false,
            sample_rate: Some(48_000),
        }
    });
    first.apo = true;
    first.effects_off = std::env::var_os("OPTI_SCREENSHOT_MIC_EFFECTS_OFF").is_some();
    if let Some(rate) = std::env::var("OPTI_SCREENSHOT_MIC_RATE").ok().and_then(|v| v.parse().ok()) {
        first.sample_rate = Some(rate);
    }
    // У чужому конфігу секції мікрофона немає — як у `App::mic_view`.
    let preset = mic_allowed().then(|| settings.sound.mic.preset.clone());
    state::MicView { apo: true, preset, devices: vec![first] }
}

/// Службовий режим `--screenshot <файл.png>`: показує вікно, зберігає його знімок і виходить.
/// `OPTI_SCREENSHOT_EDIT=<id>` — перед знімком відкрити редактор для цього пресета
/// (`new` — новий пресет), щоб перевіряти вигляд редактора.
pub fn screenshot(path: &str) -> Result<(), Box<dyn std::error::Error>> {
    SCREENSHOT.set(true);
    // OPTI_SCREENSHOT_BUILTIN=1 — every built-in program on "Programs" (read before the page opens).
    appspage::screenshot_builtin();
    // «Стан ПК» — з даними одразу, без фонового збору (див. `healthpage::screenshot_load`).
    if page() == "health" {
        healthpage::screenshot_load();
    }
    // OPTI_SCREENSHOT_SPLASH=<ms> — the launch screen at this moment, as if the PC had been ready at once. The
    // PC comes from another thread, so the frame is drawn again and again. `run` — the whole launch as it goes.
    let moment = std::env::var("OPTI_SCREENSHOT_SPLASH").unwrap_or_default();
    launch(moment == "run");
    let moment = moment.parse().ok();
    let again = slint::Timer::default();
    if let Some(ms) = moment {
        crate::livepc::splash::begin();
        again.start(slint::TimerMode::Repeated, Duration::from_millis(100), move || {
            if let Some(ui) = window() {
                apply_splash(&ui, ms, crate::livepc::splash::ready_at(ms).map(|_| 0));
            }
        });
    }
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
    // OPTI_SCREENSHOT_TAB=input — вкладка «Ввід»; OPTI_SCREENSHOT_DEVICES=output|input — ще й
    // відкрите вікно «Пристрої» для пристроїв цієї вкладки; OPTI_SCREENSHOT_MIC=1 — вкладка «Ввід»
    // зі списком пресетів, навіть коли справжній мікрофон не має Equalizer APO (лише показ).
    // Поки мікрофон вимкнено (`state::MIC`), вкладки «Ввід» немає: усі три показують «Вивід».
    SCREENSHOT_MIC.with(|m| m.set(std::env::var_os("OPTI_SCREENSHOT_MIC").is_some_and(|v| v == "1")));
    // OPTI_SCREENSHOT_APO=busy|error — Equalizer APO install buttons mid-download or after a failure.
    if let Ok(kind) = std::env::var("OPTI_SCREENSHOT_APO") {
        apoinstall::pretend(&kind);
    }
    // OPTI_SCREENSHOT_DENOISE=busy|error — картка «Мікрофон» посеред завантаження плагіна чи після збою.
    match std::env::var("OPTI_SCREENSHOT_DENOISE").as_deref() {
        Ok("busy") => DENOISE.with(|d| *d.borrow_mut() = (true, i18n::t("mic.dn.working"))),
        Ok("error") => {
            let text = i18n::t(denoiseplugin::Fail::Download.message_key());
            DENOISE.with(|d| *d.borrow_mut() = (false, text));
        }
        _ => {}
    }
    let devices = std::env::var("OPTI_SCREENSHOT_DEVICES").ok();
    if let Some(tab) = std::env::var("OPTI_SCREENSHOT_TAB").ok().or_else(|| devices.clone()) {
        if let Some(ui) = window() {
            let input = state::MIC && tab == TAB_INPUT;
            ui.global::<Sound>().set_tab(if input { TAB_INPUT } else { TAB_OUTPUT }.into());
            refresh();
        }
    }
    if let Some(flow) = devices {
        fxdialog::open(if state::MIC && flow == TAB_INPUT { Flow::Capture } else { Flow::Render });
        // OPTI_SCREENSHOT_FX=ok|error — ще й позначений пристрій і підсумок під списком.
        if let Ok(kind) = std::env::var("OPTI_SCREENSHOT_FX") {
            fxdialog::screenshot_state(&kind);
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
    // OPTI_SCREENSHOT_APPS=builtin — the "Built-in" tab of "Programs".
    if std::env::var("OPTI_SCREENSHOT_APPS").is_ok_and(|v| v == "builtin") {
        if let Some(ui) = window() {
            ui.global::<crate::Apps>().set_tab("builtin".into());
            ui.global::<crate::Apps>().invoke_tab_changed();
        }
    }
    // OPTI_SCREENSHOT_SELECT=<n>, OPTI_SCREENSHOT_CANT=<id> — selected rows / a "can't update" row of "Programs".
    appspage::screenshot_state();
    // OPTI_SCREENSHOT_SCENE=<id> — the scene editor of that scene ("Games and scenes").
    if let Ok(id) = std::env::var("OPTI_SCREENSHOT_SCENE") {
        if let Some(ui) = window() {
            ui.global::<crate::Play>().invoke_edit_scene(id.into());
        }
    }
    // OPTI_SCREENSHOT_DIAL=<id>[;…] — "Games and scenes": these scenes one after another, 2.5 s each, shown
    // only: with it set neither the knob nor a click switches anything on this PC. Empty — no scene.
    for (n, id) in (0u64..).zip(std::env::var("OPTI_SCREENSHOT_DIAL").unwrap_or_default().split(';').map(String::from))
    {
        slint::Timer::single_shot(Duration::from_millis(300 + n * 2500), move || {
            if !id.is_empty() {
                crate::playpage::choose(Some(id));
            }
        });
    }
    // OPTI_SCREENSHOT_HOTKEYS=1 — the hotkeys window (settings); OPTI_SCREENSHOT_RULES=1 — the
    // per-app sound rules ("Games and scenes").
    if let Some(ui) = window() {
        if std::env::var_os("OPTI_SCREENSHOT_HOTKEYS").is_some_and(|v| v == "1") {
            ui.global::<crate::Keys>().invoke_show();
        }
        if std::env::var_os("OPTI_SCREENSHOT_RULES").is_some_and(|v| v == "1") {
            ui.global::<crate::Play>().invoke_open_rules();
        }
    }
    // OPTI_SCREENSHOT_WARN=<risk> — the warning before turning off an advanced startup entry, with
    // that risk's text ("Startup"); shown only, nothing waits on it.
    if let Ok(risk) = std::env::var("OPTI_SCREENSHOT_WARN") {
        crate::autorunpage::screenshot_warning(&risk);
    }
    // OPTI_SCREENSHOT_NAV=<розділ> — підказка бічної панелі, ніби курсор на кнопці цього розділу.
    if let Ok(page) = std::env::var("OPTI_SCREENSHOT_NAV") {
        if let Some(ui) = window() {
            ui.global::<Shell>().set_nav_hover(page.into());
        }
    }
    // OPTI_SCREENSHOT_NAV_EXPANDED=1 — the expanded menu: docked in a window at least 1180 px wide,
    // over the page in a narrower one. Later than the window size (OPTI_SCREENSHOT_SIZE), which
    // closes a menu opened over the page; the motion is over before the snapshot.
    if std::env::var_os("OPTI_SCREENSHOT_NAV_EXPANDED").is_some_and(|v| v == "1") {
        slint::Timer::single_shot(Duration::from_millis(300), || {
            SCREENSHOT_NAV.set(true);
            if let Some(ui) = window() {
                ui.global::<Shell>().set_nav_open(true);
            }
            refresh();
        });
    }
    // OPTI_SCREENSHOT_KEYS=<keys> — keys pressed in the window before the snapshot (Slint events
    // sent to this window only, not desktop input), comma-separated: `ctrl+<key>`, `esc`, `enter`,
    // `tab`, `space`, or text typed as is. `ctrl+f,chrome` — the search of the page with "chrome" in it.
    // OPTI_SCREENSHOT_KEYS_AFTER=<мс> — натиснути їх пізніше (типово 300), коли список уже прочитано.
    if let Ok(keys) = std::env::var("OPTI_SCREENSHOT_KEYS") {
        let after = std::env::var("OPTI_SCREENSHOT_KEYS_AFTER").ok().and_then(|v| v.parse().ok()).unwrap_or(300);
        slint::Timer::single_shot(Duration::from_millis(after), move || {
            if let Some(ui) = window() {
                press_keys(ui.window(), &keys);
            }
        });
    }
    // OPTI_SCREENSHOT_CLICK=<x>,<y>[,<мс>][;…] — клік лівою кнопкою в цю точку вікна (логічні
    // пікселі) через <мс> після показу (типово 300); кілька кліків — через `;`. Події Slint лише
    // цьому вікну, не курсор робочого столу. Ще два числа — потягти до цієї точки й не відпускати.
    for click in std::env::var("OPTI_SCREENSHOT_CLICK").unwrap_or_default().split(';') {
        let parts: Vec<f32> = click.split(',').filter_map(|p| p.trim().parse().ok()).collect();
        if let &[x, y, ref rest @ ..] = parts.as_slice() {
            let after = rest.first().map_or(300, |ms| *ms as u64);
            let to = rest.get(1).zip(rest.get(2)).map(|(x, y)| slint::LogicalPosition::new(*x, *y));
            slint::Timer::single_shot(Duration::from_millis(after), move || {
                if let Some(ui) = window() {
                    use slint::platform::{PointerEventButton, WindowEvent as Event};
                    let position = slint::LogicalPosition::new(x, y);
                    let button = PointerEventButton::Left;
                    ui.window().dispatch_event(Event::PointerMoved { position });
                    ui.window().dispatch_event(Event::PointerPressed { position, button });
                    match to {
                        Some(position) => ui.window().dispatch_event(Event::PointerMoved { position }),
                        None => ui.window().dispatch_event(Event::PointerReleased { position, button }),
                    }
                }
            });
        }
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

/// Presses `keys` (see `OPTI_SCREENSHOT_KEYS`) in `window`.
fn press_keys(window: &slint::Window, keys: &str) {
    use slint::platform::{Key, WindowEvent as Event};
    let press = |text: SharedString| {
        window.dispatch_event(Event::KeyPressed { text: text.clone() });
        window.dispatch_event(Event::KeyReleased { text });
    };
    for token in keys.split(',') {
        match (token, token.strip_prefix("ctrl+")) {
            ("esc", _) => press(Key::Escape.into()),
            ("enter", _) => press(Key::Return.into()),
            ("tab", _) => press(Key::Tab.into()),
            ("space", _) => press(" ".into()),
            ("right", _) => press(Key::RightArrow.into()),
            ("left", _) => press(Key::LeftArrow.into()),
            (_, Some(key)) => {
                window.dispatch_event(Event::KeyPressed { text: Key::Control.into() });
                press(key.into());
                window.dispatch_event(Event::KeyReleased { text: Key::Control.into() });
            }
            _ => token.chars().for_each(|c| press(c.into())),
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_beat_is_ready_half_a_refresh_before_the_one_it_is_for() {
        let sixty = Duration::from_micros(16_666);
        // The monitor, mHz, and how many of its refreshes a frame takes.
        for (rate, count) in
            [(60_000, 1), (59_940, 1), (75_000, 1), (120_000, 2), (144_000, 2), (170_000, 3), (240_000, 4)]
        {
            let refresh = 1000.0 / f64::from(rate);
            let beat = beat_at(rate, sixty).as_secs_f64() / refresh;
            assert!((beat - (f64::from(count) - 0.5)).abs() < 0.001, "{rate}: {beat}");
        }
        assert!((beat_at(170_000, sixty * 2).as_secs_f64() * 170.0 - 5.5).abs() < 0.001);
    }

    #[test]
    fn the_folder_is_probed_again_only_after_it_or_the_rights_change() {
        let temp = crate::tweakstate::tests::TempDir::new("ui-writable");
        let engine = Engine::new(temp.folder("config"));
        assert!(writable(&engine));
        // Теки вже немає: без нової проби відповідь лишається старою.
        std::fs::remove_dir(engine.dir()).expect("видалення");
        assert!(writable(&engine));
        assert!(!writable(&Engine::new(temp.0.join("other"))), "інша тека — нова проба");
        std::fs::create_dir(engine.dir()).expect("тека");
        assert!(writable(&engine));
        std::fs::remove_dir(engine.dir()).expect("видалення");
        WRITABLE.take();
        assert!(!writable(&engine), "після скидання — нова проба");
    }

    #[test]
    fn gain_is_shown_only_when_the_preset_has_it() {
        assert_eq!(gain_label(0.0), "");
        let (volume, db) = (i18n::t("edit.volume"), i18n::t("unit.db"));
        assert_eq!(gain_label(6.0), format!("{volume}  +6 {db}"));
        assert_eq!(gain_label(-3.0), format!("{volume}  −3 {db}"));
    }
}
