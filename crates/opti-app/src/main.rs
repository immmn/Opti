//! Opti 3.
//!
//!     Opti.exe                  — вікно програми
//!     Opti.exe --tray           — запуск у треї, без вікна (для автозапуску)
//!     Opti.exe --preset <назва> — увімкнути пресет і вийти; назва — ідентифікатор
//!                                 пресета або next / prev / bypass / compare / off
//!     Opti.exe --quit           — завершити запущену копію
//!     Opti.exe --page sound     — відкрити одразу розділ (home, sound, play, clean, tweaks, startup, health, apps,
//!                                 appearance);
//!                                 без Equalizer APO «sound» відкриває Головну
//!
//! Якщо Opti вже запущено, другий запуск лише показує вікно першої копії.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod adminops;
mod apoinstall;
mod appearancepage;
mod apps;
mod appspage;
mod autorunpage;
mod backdrop;
mod chart;
mod cleanpage;
mod curve;
mod denoiseplugin;
mod dial;
mod discord;
mod editor;
pub mod eyes;
mod fxdevices;
mod fxdialog;
mod glass;
mod healthpage;
mod helper;
mod helperfile;
mod home;
mod keycapture;
mod keyspage;
mod livepc;
mod loadconfig;
mod models;
mod motion;
mod pin;
mod play;
mod playpage;
mod previews;
mod startpage;
mod state;
mod status;
mod tweakpage;
mod tweakstate;
mod ui;

/// Код, який Slint генерує з розмітки. Правила clippy для нього не наші.
#[allow(clippy::unwrap_used)]
mod generated {
    slint::include_modules!();
}
pub use generated::*;

use opti_core::i18n;
use opti_core::tray::Command;
use opti_win::bg::{self, Event};
use opti_win::system;
use state::Action;

/// Значки програми: світла й темна плитка ока (див. `opti_win::winicon::for_theme`).
const ICONS: [&[u8]; 2] =
    [include_bytes!("../assets/eye-tile-light.ico"), include_bytes!("../assets/eye-tile-dark.ico")];
const INSTANCE_NAME: &str = "Local\\Opti3.SingleInstance";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    system::restrict_dll_search();
    if let Some(host) = system::wow64_host() {
        system::message_box(
            "Opti",
            &format!(
                "Це Opti для 32-бітної Windows, а на цьому комп'ютері 64-бітна ({host}). Завантажте Opti для {host}.\n\n\
                 This is Opti for 32-bit Windows, and this PC runs 64-bit Windows ({host}). Download Opti for {host}."
            ),
        );
        return Ok(());
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value_of = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();

    // Допоміжний процес лічильників: ні вікна, ні налаштувань, ні перевірки другої копії.
    if args.first().map(String::as_str) == Some(helper::FLAG) {
        helper::run(args.get(1).map_or("1000", String::as_str));
        return Ok(());
    }
    // Виконавці з правами (через UAC) працюють лише на запит самої Opti: їх батько — цей самий exe.
    // Інакше будь-яка програма користувача могла б запустити виконавця зі своїм запитом.
    let elevated = [tweakstate::FLAG, adminops::FLAG, fxdevices::FLAG, healthpage::FLAG];
    if let Some(flag) = args.first().filter(|a| elevated.contains(&a.as_str())) {
        if !opti_win::procs::started_by_same_exe() {
            state::log(&format!("{flag}: refused, not started by Opti"));
            return Ok(());
        }
    }
    // Виконавець оптимізацій, запущений через UAC: застосовує запит і завершується.
    if args.first().map(String::as_str) == Some(tweakstate::FLAG) {
        if let (Some(result), Some(request)) = (args.get(1), args.get(2)) {
            tweakstate::run_helper(result, request)?;
        }
        return Ok(());
    }
    // Cleanup and startup changes that need administrator rights, started through UAC.
    if args.first().map(String::as_str) == Some(adminops::FLAG) {
        if let (Some(result), Some(request)) = (args.get(1), args.get(2)) {
            adminops::run_helper(result, request)?;
        }
        return Ok(());
    }
    // Виконавець змін Equalizer APO на пристроях, запущений через UAC.
    if args.first().map(String::as_str) == Some(fxdevices::FLAG) {
        if let (Some(result), Some(request)) = (args.get(1), args.get(2)) {
            fxdevices::run_helper(result, request)?;
        }
        return Ok(());
    }
    // «Стан ПК»: детальне (і, за потреби, точка відновлення), запущене через UAC.
    if args.first().map(String::as_str) == Some(healthpage::FLAG) {
        if let Some(file) = args.get(1) {
            healthpage::run_helper(file, args.iter().any(|a| a == healthpage::RESTORE_POINT))?;
        }
        return Ok(());
    }

    system::init_dpi();
    let app = state::init();
    if !args.iter().any(|a| a == "--screenshot" || a == "--quit") {
        follow_windows_at_first();
    }

    if let Some(target) = value_of("--preset") {
        // Дві копії, що пишуть settings.json, затирали б зміни одна одної: перемикає запущена.
        // Тестова копія зі своєю текою даних справжньої не чіпає.
        if std::env::var_os("OPTI_DATA_DIR").is_none() && bg::post_preset(&target) {
            return Ok(());
        }
        let outcome = app.perform(preset_action(&target));
        // Запущена копія покаже підказку й оновить вікно.
        bg::post_to_running(bg::EXTERNAL_REFRESH);
        std::process::exit(if outcome.is_ok() { 0 } else { 1 });
    }

    if args.iter().any(|a| a == "--quit") {
        bg::post_to_running(bg::EXTERNAL_QUIT);
        return Ok(());
    }

    if let Some(page) = value_of("--page") {
        ui::set_start_page(&page);
    }
    let screenshot = value_of("--screenshot");
    if screenshot.is_none() && !system::single_instance(INSTANCE_NAME) {
        bg::post_to_running(bg::EXTERNAL_SHOW);
        return Ok(());
    }

    // Лише програмний рендерер, свідомо. Заміри на цьому інтерфейсі (13.11.2026):
    // програмний — вікно за 59 мс, 7,6 МБ, 4 МБ у треї, 0 % CPU у спокої;
    // GPU (femtovg) — 302 мс, 82 МБ, не звільняє пам'ять у треї й падав після
    // вивантаження вікна. До того ж програмний не залежить від відеодрайвера.
    slint::BackendSelector::new().renderer_name("software".into()).select()?;

    let screenshot_mode = screenshot.is_some();
    if let Some(path) = screenshot {
        return ui::screenshot(&path);
    }

    // Окремий `let`: захисник `settings()` не має дожити до `spawn`.
    let light = ui::start_mode();
    // Ярлики користувача на цей exe — до поточної теми (у фоні, запуск не гальмує).
    opti_win::shortcut::retheme_in_background(light);
    // The exe was renamed or moved: autostart follows it (test runs on their own data do not).
    if std::env::var_os("OPTI_DATA_DIR").is_none() {
        if let Ok(exe) = std::env::current_exe() {
            if opti_win::startup::repair_self(&exe.to_string_lossy()) {
                state::log("autostart: the old exe is gone, the entry starts this one now");
            }
        }
    }
    rotate_log(&state::data_dir());
    app.restore_library_sound();
    let icon = eyes::icon(&app.settings().eye, !light);
    let service = bg::spawn(icon, "Opti", on_event, || state::app().tray_menu());
    state::log(&format!(
        "start: service={} engine={:?}",
        service.is_some(),
        app.engine().map(|e| e.dir().to_path_buf())
    ));
    if let Some(handle) = service.clone() {
        app.attach_bg(handle);
        app.register_hotkeys();
        let current = app.sound_view().preset;
        app.announce(&Ok(current), false);
    }
    // Ігровий режим і сцени: повернути залишки попереднього сеансу, за потреби — стежити.
    play::init();
    // Program updates are checked once a day in the background (advice on Home).
    apps::start_daily();

    let tray = args.iter().any(|a| a == "--tray");
    if tray {
        // Запуск у треї: після старту віддаємо системі все, що знадобилося лише для ініціалізації.
        slint::Timer::single_shot(std::time::Duration::from_secs(2), system::trim_memory);
    } else {
        ui::launch(opti_core::splash::wanted(tray, screenshot_mode, ui::splash_on()));
    }
    slint::run_event_loop_until_quit()?;
    finish();
    if let Some(handle) = service {
        handle.shutdown();
    }
    // Тема могла змінитись перед самим виходом — ярлик, що саме пишеться, дописуємо.
    opti_win::shortcut::wait_idle(std::time::Duration::from_secs(1));
    Ok(())
}

/// The last things before Opti ends, on the UI thread: on "Quit" and when the Windows session ends.
fn finish() {
    // Quit from the tray or `--quit` leaves the window as it was: its place is saved here.
    ui::save_place();

    // Вихід з трею чи `--quit` не закриває вікно: незбережену чернетку редактора теж скасовуємо,
    // інакше в Equalizer APO лишився б незбережений пресет.
    editor::cancel();
    // Opti закривають посеред гри — повертаємо пріоритети й живлення одразу.
    play::shutdown();
    // Without Opti nothing could release the windows it pinned.
    pin::release_all();
}

/// How long the end of the Windows session waits for `finish`: Windows gives a program about 5 s.
const SESSION_END_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// The first start, before there are settings: the language of Windows and its light or dark mode.
fn follow_windows_at_first() {
    if !matches!(state::data_dir().join("settings.json").try_exists(), Ok(false)) {
        return;
    }
    let language = i18n::for_windows(system::ui_language());
    i18n::set_language(language);
    state::app().update_settings(|s| {
        s.language = language.into();
        s.theme = "auto".into();
    });
}

/// Keeps the log small: past 1 MB it becomes `opti.old.log` (the one before is dropped) and a new
/// one is begun.
fn rotate_log(dir: &std::path::Path) {
    const LIMIT: u64 = 1024 * 1024;
    let log = dir.join("opti.log");
    if std::fs::metadata(&log).is_ok_and(|m| m.len() > LIMIT) {
        let _ = std::fs::rename(&log, dir.join("opti.old.log"));
    }
}

/// Дія за значенням `--preset`.
fn preset_action(target: &str) -> Action {
    match target {
        "next" => Action::Step(1),
        "prev" => Action::Step(-1),
        "bypass" => Action::Bypass,
        "compare" => Action::Compare,
        "off" => Action::Detach,
        id => Action::Apply(id.to_string()),
    }
}

/// Події трея й гарячих клавіш. Викликається в потоці фонової служби.
fn on_event(event: Event) {
    let app = state::app();
    let act = |action: Action| {
        let outcome = app.perform(action);
        app.announce(&outcome, true);
        ui::request_refresh();
    };
    let quit = || {
        let _ = slint::quit_event_loop();
    };
    match event {
        Event::TrayClick => ui::request_toggle(),
        Event::External(bg::EXTERNAL_SHOW) => ui::request_show(),
        Event::Preset(atom) => {
            if let Some(target) = bg::take_text(atom) {
                act(preset_action(&target));
            }
        }
        Event::Hotkey(state::HOTKEY_NEXT) => act(Action::Step(1)),
        Event::Hotkey(state::HOTKEY_PREV) => act(Action::Step(-1)),
        Event::Hotkey(state::HOTKEY_BYPASS) => act(Action::Bypass),
        Event::Hotkey(state::HOTKEY_COMPARE) => act(Action::Compare),
        Event::Hotkey(state::HOTKEY_PIN) => pin::toggle(),
        // Комбінація сцени: як клік по ній — увімкнути або повернути як було.
        Event::Hotkey(id) => {
            let scene =
                state::scene_of_hotkey(id).and_then(|index| app.settings().scenes.get(index).map(|s| s.id.clone()));
            if let Some(id) = scene {
                play::toggle_scene(&id);
                ui::request_refresh();
            }
        }
        Event::External(bg::EXTERNAL_QUIT) => quit(),
        Event::Menu(id) => match Command::from_id(id) {
            Some(Command::Open) => ui::request_show(),
            Some(Command::Quit) => quit(),
            Some(Command::Next) => act(Action::Step(1)),
            Some(Command::Prev) => act(Action::Step(-1)),
            Some(Command::Bypass) => act(Action::Bypass),
            Some(Command::Compare) => act(Action::Compare),
            Some(Command::Favorite(index)) => {
                if let Some(preset) = app.favorites().get(index) {
                    act(Action::Apply(preset.clone()));
                }
            }
            Some(Command::Splash) => {
                app.update_settings(|s| s.splash = !s.splash);
                // The same setting is a toggle on the settings page.
                ui::request_fill();
            }
            Some(Command::Unpin(index)) => pin::release(index),
            Some(Command::PinnedTitle) => {}
            Some(Command::Scene(index)) => {
                let scene = app.settings().scenes.get(index).map(|s| s.id.clone());
                if let Some(id) = scene {
                    play::toggle_scene(&id);
                }
            }
            None => {}
        },
        Event::External(bg::EXTERNAL_REFRESH) => {
            app.reload_settings();
            let current = app.sound_view().preset;
            app.announce(&Ok(current), true);
            ui::request_refresh();
        }
        Event::DisplayChanged => {
            // The low refresh rate advice of the Home page reads the monitors again.
            let _ = slint::invoke_from_event_loop(home::mark_stale);
        }
        Event::SettingChanged => {
            let _ = slint::invoke_from_event_loop(ui::setting_changed);
        }
        Event::SessionEnding => {
            // Windows ends the process once this returns: wait for the UI thread, but not for ever.
            let (done, finished) = std::sync::mpsc::channel();
            let _ = slint::invoke_from_event_loop(move || {
                finish();
                let _ = done.send(());
            });
            let ok = finished.recv_timeout(SESSION_END_WAIT).is_ok();
            state::log(&format!("session end: finished={ok}"));
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_big_log_makes_room_for_a_new_one() {
        let dir = tweakstate::tests::TempDir::new("log-rotation");
        let (log, old) = (dir.0.join("opti.log"), dir.0.join("opti.old.log"));
        std::fs::write(&log, "short").expect("write");
        rotate_log(&dir.0);
        assert!(log.exists() && !old.exists());
        std::fs::write(&old, "older").expect("write");
        std::fs::write(&log, vec![b'x'; 1024 * 1024 + 1]).expect("write");
        rotate_log(&dir.0);
        assert!(!log.exists());
        assert_eq!(std::fs::metadata(&old).expect("the old log").len(), 1024 * 1024 + 1);
    }

    #[test]
    fn the_exe_resource_has_the_version_of_the_program() {
        let version = env!("CARGO_PKG_VERSION").split('-').next().unwrap_or_default();
        let resource = include_str!("../assets/opti.rc");
        assert!(resource.contains(&format!("\"ProductVersion\", \"{version}\"")));
        assert!(resource.contains(&format!("PRODUCTVERSION {},0", version.replace('.', ","))));
    }
}
