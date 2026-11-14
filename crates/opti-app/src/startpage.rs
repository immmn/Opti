//! Сторінка «Автозапуск»: список програм, що стартують із Windows, і їх перемикання.

use crate::models::bind;
use crate::{state, MainWindow, Startup, StartupRow};
use opti_core::i18n;
use opti_win::startup::{self, Item};
use opti_win::system;
use slint::{ComponentHandle, VecModel};
use std::cell::RefCell;
use std::rc::Rc;

thread_local! {
    static ITEMS: RefCell<Vec<Item>> = const { RefCell::new(Vec::new()) };
    static STATUS: RefCell<String> = const { RefCell::new(String::new()) };
    static ROWS: Rc<VecModel<StartupRow>> = Rc::new(VecModel::default());
}

/// Код помилки Windows «Відмовлено в доступі».
const ERROR_ACCESS_DENIED: u32 = 5;

fn reload() {
    let mut items = startup::list();
    // Увімкнені — вгорі; далі за назвою.
    items.sort_by(|a, b| b.enabled.cmp(&a.enabled).then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())));
    ITEMS.with(|i| *i.borrow_mut() = items);
}

/// Викликається при відкритті сторінки: реєстр читається за мілісекунди, тож щоразу свіжий.
pub fn open() {
    STATUS.with(|s| s.borrow_mut().clear());
    reload();
}

pub fn toggle(id: i32, on: bool) {
    let Some(item) = ITEMS.with(|i| i.borrow().get(id.max(0) as usize).cloned()) else { return };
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
    crate::home::mark_stale();
    crate::ui::refresh();
}

pub fn fill(ui: &MainWindow) {
    let g = ui.global::<Startup>();
    let admin = system::is_admin();
    ITEMS.with(|items| {
        let items = items.borrow();
        let rows: Vec<StartupRow> = items
            .iter()
            .enumerate()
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
        g.set_has_locked(rows.iter().any(|r| r.locked));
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
}
