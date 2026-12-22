//! Сторінка «Автозапуск»: список програм, що стартують із Windows, і їх перемикання.

use crate::models::bind;
use crate::{adminops, state, MainWindow, Startup, StartupRow};
use opti_core::{i18n, listview};
use opti_win::startup::{self, Item, Source};
use opti_win::system;
use slint::{ComponentHandle, VecModel};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Список і його читання у фоні: файли й теки записів можуть лежати на мережевому диску, який
/// відповідає довго або ніколи.
struct List {
    /// `None` — ще жодного разу не прочитано.
    items: Option<Vec<Item>>,
    /// Номер останнього читання: старіша відповідь не скасовує новішого перемикання.
    asked: u64,
    /// Читання, що триває, має скласти список заново, а не лише оновити стан рядків.
    whole: bool,
}

impl List {
    const fn new() -> List {
        List { items: None, asked: 0, whole: false }
    }

    fn items(&self) -> &[Item] {
        self.items.as_deref().unwrap_or_default()
    }

    /// Починає читання й дає його номер. Якщо попереднє, повне, ще триває, це його замінює.
    fn ask(&mut self, whole: bool) -> u64 {
        self.asked += 1;
        self.whole |= whole;
        self.asked
    }

    /// Запис щойно перемкнули: новий стан видно, не чекаючи на читання.
    fn set_enabled(&mut self, item: &Item, on: bool) {
        for it in self.items.iter_mut().flatten().filter(|it| it.name == item.name && it.source == item.source) {
            it.enabled = on;
        }
    }

    /// Прочитаний список; `false` — відповідь застаріла.
    fn answer(&mut self, asked: u64, mut fresh: Vec<Item>) -> bool {
        if asked != self.asked {
            return false;
        }
        match &mut self.items {
            // Порядок лишаємо тим самим, щоб рядок не «втік» з-під курсора; лише оновлюємо стан.
            Some(items) if !self.whole => {
                for it in items {
                    if let Some(f) = fresh.iter().find(|f| f.name == it.name && f.source == it.source) {
                        it.enabled = f.enabled;
                    }
                }
            }
            _ => {
                // Увімкнені — вгорі; далі за назвою.
                fresh.sort_by(|a, b| {
                    b.enabled.cmp(&a.enabled).then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
                });
                self.items = Some(fresh);
            }
        }
        self.whole = false;
        true
    }
}

thread_local! {
    static LIST: RefCell<List> = const { RefCell::new(List::new()) };
    static STATUS: RefCell<String> = const { RefCell::new(String::new()) };
    static ROWS: Rc<VecModel<StartupRow>> = Rc::new(VecModel::default());
    /// A change waits for the helper with administrator rights: the switches wait too.
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

/// Код помилки Windows «Відмовлено в доступі».
const ERROR_ACCESS_DENIED: u32 = 5;

/// Свіжий список у фоні; доти видно попередній.
pub(crate) fn reload() {
    read(true);
}

fn read(whole: bool) {
    let asked = LIST.with_borrow_mut(|l| l.ask(whole));
    std::thread::spawn(move || {
        let fresh = startup::list();
        let _ = slint::invoke_from_event_loop(move || {
            if LIST.with_borrow_mut(|l| l.answer(asked, fresh)) {
                crate::ui::refresh();
            }
        });
    });
}

/// Викликається при відкритті сторінки: список щоразу читається заново.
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
    let Some(item) = LIST.with_borrow(|l| l.items().get(id.max(0) as usize).cloned()) else { return };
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
                    LIST.with_borrow_mut(|l| l.set_enabled(&item, on));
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
            LIST.with_borrow_mut(|l| l.set_enabled(&item, on));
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
    read(false);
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
    LIST.with_borrow(|list| {
        let items = list.items();
        let loading = list.items.is_none();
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
                fixed: it.source == Source::StorePolicy,
            })
            .collect();
        let enabled = items.iter().filter(|i| i.enabled).count();
        let searching = !query.trim().is_empty();
        g.set_loading(loading);
        g.set_not_found(
            if searching && !loading && rows.is_empty() { crate::appspage::not_found(&query) } else { String::new() }
                .into(),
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
        g.set_verdict(if loading { String::new() } else { i18n::t(key) }.into());
        g.set_level(level);
    });
    g.set_status(STATUS.with(|s| s.borrow().clone()).into());
    // The advanced tab has its own rows and its own "nothing found".
    if g.get_extended() {
        crate::autorunpage::fill(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, enabled: bool) -> Item {
        Item {
            name: name.into(),
            title: name.into(),
            command: name.into(),
            exe: name.into(),
            exists: true,
            source: Source::RunUser,
            enabled,
        }
    }

    fn shown(list: &List) -> Vec<(&str, bool)> {
        list.items().iter().map(|i| (i.name.as_str(), i.enabled)).collect()
    }

    #[test]
    fn an_old_answer_does_not_undo_a_newer_toggle() {
        let mut list = List::new();
        let first = list.ask(true);
        assert!(list.answer(first, vec![item("b", true), item("c", false), item("a", true)]));
        assert_eq!(shown(&list), [("a", true), ("b", true), ("c", false)]);

        // Сторінку відкрили знову, і поки список читався, «a» вимкнули.
        let reopened = list.ask(true);
        assert_eq!(shown(&list).len(), 3, "попередній список видно й під час читання");
        list.set_enabled(&item("a", true), false);
        assert_eq!(shown(&list)[0], ("a", false));
        let toggled = list.ask(false);
        assert!(!list.answer(reopened, vec![item("a", true), item("b", true), item("c", false)]));
        assert_eq!(shown(&list)[0], ("a", false));

        // Повне читання, яке замінила нова відповідь, не губиться: новий запис «d» з'являється.
        assert!(list.answer(toggled, vec![item("a", false), item("b", true), item("d", true)]));
        assert_eq!(shown(&list), [("b", true), ("d", true), ("a", false)]);
    }

    #[test]
    fn after_a_toggle_the_rows_keep_their_order() {
        let mut list = List::new();
        let asked = list.ask(true);
        assert!(list.answer(asked, vec![item("a", true), item("b", true)]));
        let asked = list.ask(false);
        assert!(list.answer(asked, vec![item("b", true), item("a", false)]));
        assert_eq!(shown(&list), [("a", false), ("b", true)]);
    }
}
