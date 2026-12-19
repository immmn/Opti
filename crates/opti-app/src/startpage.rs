//! Сторінка «Автозапуск»: список програм, що стартують із Windows, і їх перемикання.

use crate::models::bind;
use crate::{adminops, state, MainWindow, Startup, StartupRow};
use opti_core::{i18n, listview};
use opti_win::startup::{self, Item};
use opti_win::system;
use slint::{ComponentHandle, VecModel};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

thread_local! {
    static ITEMS: RefCell<Vec<Item>> = const { RefCell::new(Vec::new()) };
    static STATUS: RefCell<String> = const { RefCell::new(String::new()) };
    static ROWS: Rc<VecModel<StartupRow>> = Rc::new(VecModel::default());
    /// A change waits for the helper with administrator rights: the switches wait too.
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

/// Код помилки Windows «Відмовлено в доступі».
const ERROR_ACCESS_DENIED: u32 = 5;

pub(crate) fn reload() {
    let mut items = startup::list();
    // Увімкнені — вгорі; далі за назвою.
    items.sort_by(|a, b| b.enabled.cmp(&a.enabled).then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())));
    ITEMS.with(|i| *i.borrow_mut() = items);
}

/// Викликається при відкритті сторінки: реєстр читається за мілісекунди, тож щоразу свіжий.
pub fn open() {
    STATUS.with(|s| s.borrow_mut().clear());
    reload();
    let extended = state::app().settings().startup_extended;
    if let Some(ui) = crate::ui::window() {
        ui.global::<Startup>().set_extended(extended);
    }
    if extended {
        crate::autorunpage::enter();
    }
}

pub fn connect(g: &Startup) {
    g.on_toggle(toggle);
    g.on_tab_changed(|| {
        let extended = crate::ui::window().is_some_and(|ui| ui.global::<Startup>().get_extended());
        state::app().update_settings(|s| s.startup_extended = extended);
        if extended {
            crate::autorunpage::enter();
        } else {
            crate::autorunpage::leave();
            reload();
        }
        crate::ui::refresh();
    });
    g.on_filter_changed(crate::ui::refresh);
    g.on_ext_toggle(crate::autorunpage::toggle);
    g.on_warn_answer(crate::autorunpage::answer);
    g.on_ext_open_folder(crate::autorunpage::open_folder);
    g.on_ext_copy_path(crate::autorunpage::copy_path);
}

/// The page is left: the search starts empty next time (the query is never saved).
pub fn leave() {
    if let Some(ui) = crate::ui::window() {
        ui.global::<Startup>().set_query("".into());
    }
    crate::autorunpage::leave();
}

pub fn toggle(id: i32, on: bool) {
    if BUSY.get() {
        return;
    }
    let Some(item) = ITEMS.with(|i| i.borrow().get(id.max(0) as usize).cloned()) else { return };
    // An entry "for all users" without rights: one UAC prompt for this change, in the background.
    if item.source.needs_admin() && !system::is_admin() {
        BUSY.set(true);
        STATUS.with(|s| s.borrow_mut().clear());
        crate::ui::refresh();
        let task = adminops::Task::Startup { source: adminops::source_id(&item), name: item.name.clone(), enable: on };
        std::thread::spawn(move || {
            let outcome = adminops::run(task);
            let _ = slint::invoke_from_event_loop(move || {
                BUSY.set(false);
                let status = if outcome.cancelled {
                    i18n::t("startup.cancelled")
                } else if outcome.failed || outcome.startup_error.is_some() {
                    state::log(&format!("startup: {} -> {on} via helper failed: {outcome:?}", item.name));
                    i18n::t("startup.err.other")
                } else {
                    state::log(&format!("startup: {} -> {on} via helper", item.name));
                    String::new()
                };
                finish(status);
            });
        });
        return;
    }
    let status = match startup::set_enabled(&item, on) {
        Ok(()) => {
            state::log(&format!("startup: {} -> {on}", item.name));
            String::new()
        }
        Err(ERROR_ACCESS_DENIED) => i18n::t("startup.err.admin"),
        Err(code) => {
            state::log(&format!("startup: {} -> {on} failed with {code}", item.name));
            i18n::t("startup.err.other")
        }
    };
    finish(status);
}

/// After a change: the status line and the fresh state of every row.
fn finish(status: String) {
    STATUS.with(|s| *s.borrow_mut() = status);
    // Порядок лишаємо тим самим, щоб рядок не «втік» з-під курсора; лише оновлюємо стан.
    let fresh = startup::list();
    ITEMS.with(|items| {
        for it in items.borrow_mut().iter_mut() {
            if let Some(f) = fresh.iter().find(|f| f.name == it.name && f.source == it.source) {
                it.enabled = f.enabled;
            }
        }
    });
    if crate::ui::window().is_some_and(|ui| ui.global::<Startup>().get_extended()) {
        crate::autorunpage::open();
    }
    crate::home::mark_stale();
    crate::ui::refresh();
}

pub fn fill(ui: &MainWindow) {
    let g = ui.global::<Startup>();
    let admin = system::is_admin();
    let query = g.get_query().to_string();
    ITEMS.with(|items| {
        let items = items.borrow();
        let rows: Vec<StartupRow> = items
            .iter()
            .enumerate()
            .filter(|(_, it)| listview::matches(&query, &[it.title.as_str(), it.command.as_str()]))
            .map(|(i, it)| StartupRow {
                id: i as i32,
                letter: it
                    .title
                    .chars()
                    .next()
                    .map(|c| c.to_uppercase().collect::<String>())
                    .unwrap_or_default()
                    .into(),
                title: it.title.clone().into(),
                path: if it.exe.is_empty() { it.command.clone().into() } else { it.exe.clone().into() },
                source: i18n::t(it.source.key()).into(),
                enabled: it.enabled,
                missing: !it.exists,
                locked: it.source.needs_admin() && !admin,
            })
            .collect();
        let enabled = items.iter().filter(|i| i.enabled).count();
        let searching = !query.trim().is_empty();
        g.set_not_found(
            if searching && rows.is_empty() { crate::appspage::not_found(&query) } else { String::new() }.into(),
        );
        g.set_has_locked(rows.iter().any(|r| r.locked));
        g.set_busy(BUSY.get());
        ROWS.with(|m| bind(m, rows, || g.get_rows(), |v| g.set_rows(v)));
        g.set_enabled_count(enabled as i32);
        g.set_total_count(items.len() as i32);
        let (key, level) = match enabled {
            0..=5 => ("startup.v.few", 0),
            6..=10 => ("startup.v.some", 1),
            _ => ("startup.v.many", 2),
        };
        g.set_verdict(i18n::t(key).into());
        g.set_level(level);
    });
    g.set_status(STATUS.with(|s| s.borrow().clone()).into());
    // The advanced tab has its own rows and its own "nothing found".
    if g.get_extended() {
        crate::autorunpage::fill(ui);
    }
}
