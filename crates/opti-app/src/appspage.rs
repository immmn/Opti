//! "Programs" page: updates found by winget (one by one or all, "do not update") and removal of
//! built-in Windows programs.

use crate::apps::{self, CheckError};
use crate::models::bind;
use crate::{adminops, state, Apps, BuiltinRow, MainWindow, UpdateRow};
use opti_core::apps::builtin::{self, Builtin};
use opti_core::apps::upgrades::{self, Checked, Outcome, Upgrade};
use opti_core::i18n;
use opti_core::listview;
use opti_core::system::format;
use opti_win::{appx, system};
use slint::{ComponentHandle, Model, VecModel};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

/// Screenshots only: list every built-in program (see `screenshot_builtin`).
static ALL_BUILTIN: AtomicBool = AtomicBool::new(false);

/// App Installer in the Store: it brings winget.
const APP_INSTALLER: &str = "ms-windows-store://pdp/?productid=9NBLGGH4NNS1";

/// `Settings.sorts` key of the "Built-in" list.
const SORT_KEY: &str = "apps.builtin";
/// Sorts of the "Built-in" list, the default first. "Updates" has one sort (by name), no choice.
const BUILTIN_SORTS: [&str; 2] = ["recommended", "name"];
/// The "nothing found" line shows at most this many characters of the query.
const SHOWN_QUERY: usize = 40;

/// Updates: shared with the worker threads.
#[derive(Default)]
struct Work {
    /// The last check; `None` — not read yet.
    checked: Option<Checked>,
    checking: bool,
    missing: bool,
    queue: VecDeque<String>,
    current: Option<String>,
    running: bool,
    cancel: bool,
    failed: HashMap<String, Outcome>,
    /// Updated in this run of the queue.
    done: u32,
    run_failed: u32,
    status: Status,
}

fn work() -> MutexGuard<'static, Work> {
    static WORK: OnceLock<Mutex<Work>> = OnceLock::new();
    WORK.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// A status line kept as a translation key (and a count), so it follows a language switch.
#[derive(Clone, Default)]
struct Status {
    key: &'static str,
    count: u32,
    ok: bool,
}

impl Status {
    fn new(key: &'static str, count: u32, ok: bool) -> Status {
        Status { key, count, ok }
    }

    fn text(&self) -> String {
        if self.key.is_empty() {
            String::new()
        } else {
            i18n::tv(self.key, &[("count", &self.count.to_string())])
        }
    }
}

/// A built-in program found on this PC.
#[derive(Clone)]
struct Found {
    entry: &'static Builtin,
    /// Package names (one entry may match several, e.g. two Candy Crush games).
    names: Vec<String>,
    /// Повні назви пакетів користувача на випадок збою виконавця.
    mine: Vec<String>,
    checked: bool,
}

#[derive(Default)]
struct Removal {
    loaded: bool,
    incomplete: bool,
    loading: bool,
    removing: bool,
    found: Vec<Found>,
    status: Status,
}

fn removal() -> MutexGuard<'static, Removal> {
    static REMOVAL: OnceLock<Mutex<Removal>> = OnceLock::new();
    REMOVAL.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner())
}

thread_local! {
    static UPDATES: Rc<VecModel<UpdateRow>> = Rc::new(VecModel::default());
    static SKIPPED: Rc<VecModel<UpdateRow>> = Rc::new(VecModel::default());
    static BUILTIN: Rc<VecModel<BuiltinRow>> = Rc::new(VecModel::default());
    /// Winget ids picked in the "Updates" list (by a click on the row). Never saved; only the UI
    /// thread touches it.
    static SELECTED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

fn refresh_later() {
    let _ = slint::invoke_from_event_loop(crate::ui::refresh);
}

/// The page opens: a fresh check if the last one is older than a few minutes; the built-in programs
/// are read again too (Opti sits in the tray for weeks, they come and go without it).
pub fn open() {
    let stale = {
        let mut w = work();
        let checked = w.checked.get_or_insert_with(apps::load);
        crate::play::now().saturating_sub(checked.at) > upgrades::PAGE_FRESH
    };
    if stale {
        check();
    }
    removal().loaded = false;
    if crate::ui::window().is_some_and(|ui| ui.global::<Apps>().get_tab() == "builtin") {
        load_builtin();
    }
}

pub fn connect(ui: &MainWindow) {
    let g = ui.global::<Apps>();
    g.on_tab_changed(|| {
        if crate::ui::window().is_some_and(|ui| ui.global::<Apps>().get_tab() == "builtin") {
            load_builtin();
        }
        crate::ui::refresh();
    });
    g.on_filter_changed(crate::ui::refresh);
    g.on_sort_picked(|id| {
        if BUILTIN_SORTS.contains(&id.as_str()) {
            state::app().update_settings(|s| {
                s.sorts.insert(SORT_KEY.into(), id.to_string());
            });
            crate::ui::refresh();
        }
    });
    g.on_check(check);
    g.on_update(|id| enqueue(vec![id.to_string()]));
    g.on_update_all(|| {
        // While searching, "Update found" takes only the rows the search shows; in the list's order.
        let query = crate::ui::window().map(|ui| ui.global::<Apps>().get_query().to_string()).unwrap_or_default();
        let ids: Vec<String> = {
            let skip = state::app().settings().apps_skip.clone();
            let w = work();
            w.checked.as_ref().map(|c| found_ids(c.pending(&skip).collect(), &query)).unwrap_or_default()
        };
        enqueue(ids);
    });
    g.on_toggle_select(|id| {
        let skip = state::app().settings().apps_skip.clone();
        let state = {
            let mut w = work();
            let checked = w.checked.get_or_insert_with(apps::load).clone();
            checked
                .items
                .iter()
                .find(|u| u.id == id.as_str() && !upgrades::skipped(&skip, &u.id))
                .map(|u| row_state(u, &w))
        };
        if let Some(state) = state {
            SELECTED.with_borrow_mut(|sel| toggle_selected(sel, id.as_str(), state));
            crate::ui::refresh();
        }
    });
    g.on_clear_select(|| {
        SELECTED.with_borrow_mut(HashSet::clear);
        crate::ui::refresh();
    });
    g.on_update_selected(|| {
        let skip = state::app().settings().apps_skip.clone();
        let ids = {
            let mut w = work();
            let checked = w.checked.get_or_insert_with(apps::load).clone();
            let rows = list_order(checked.pending(&skip).collect());
            let states: Vec<(&str, i32)> = rows.iter().map(|u| (u.id.as_str(), row_state(u, &w))).collect();
            SELECTED.with_borrow_mut(|sel| take_selected(sel, &states))
        };
        enqueue(ids);
    });
    g.on_cancel(|| {
        let mut w = work();
        w.cancel = true;
        w.queue.clear();
        drop(w);
        crate::ui::refresh();
    });
    g.on_skip(|id| set_skipped(&id, true));
    g.on_unskip(|id| set_skipped(&id, false));
    g.on_get_installer(|| {
        system::open(APP_INSTALLER);
    });
    g.on_toggle(|key| {
        if let Some(f) = removal().found.iter_mut().find(|f| f.entry.key == key.as_str()) {
            f.checked = !f.checked;
        }
        crate::ui::refresh();
    });
    g.on_remove(remove);
}

// ---------------------------------------------------------------- updates

pub fn checked(checked: Checked) {
    accept_check(&mut work(), checked);
}

fn accept_check(w: &mut Work, checked: Checked) {
    if w.checked.as_ref().is_some_and(|c| c.at > checked.at) {
        return;
    }
    w.missing = false;
    let old = w.checked.take().unwrap_or_default();
    w.failed = kept_after_check(std::mem::take(&mut w.failed), &old.items, &checked.items);
    // Programs no longer listed leave the queue that waited for this check.
    w.queue.retain(|id| checked.items.iter().any(|u| &u.id == id));
    w.checked = Some(checked);
}

fn add_updates(w: &mut Work, ids: Vec<String>) {
    if w.running && w.cancel {
        return;
    }
    for id in ids {
        if w.current.as_deref() != Some(id.as_str()) && !w.queue.contains(&id) {
            w.failed.remove(&id);
            w.queue.push_back(id);
        }
    }
}

fn summarize(w: &mut Work) {
    w.status = match (w.done, w.run_failed) {
        (0, 0) => Status::default(),
        (done, 0) => Status::new("apps.done", done, true),
        (_, failed) => Status::new("apps.failed", failed, false),
    };
}

fn check() {
    {
        let mut w = work();
        if w.checking || w.running {
            return;
        }
        w.checking = true;
        w.status = Status::default();
    }
    crate::ui::refresh();
    std::thread::spawn(|| {
        let result = apps::check();
        {
            let mut w = work();
            w.checking = false;
            match result {
                Ok(()) => {}
                Err(CheckError::Missing) => {
                    w.missing = true;
                    w.queue.clear();
                }
                Err(CheckError::Failed) => w.status = Status::new("apps.check_failed", 0, false),
            }
            if start_queue(&mut w) {
                std::thread::spawn(run_queue);
            }
        }
        crate::home::mark_stale();
        refresh_later();
    });
}

/// Starts the queue unless it is running or a check is on (then it starts when the check ends,
/// with the fresh list). `true` — the caller spawns `run_queue`.
fn start_queue(w: &mut Work) -> bool {
    let start = !w.running && !w.checking && !w.queue.is_empty();
    if start {
        w.running = true;
        w.cancel = false;
        w.done = 0;
        w.run_failed = 0;
        w.status = Status::default();
    }
    start
}

fn enqueue(ids: Vec<String>) {
    let start = {
        // During a check the programs wait in the queue; it starts when the check ends.
        let mut w = work();
        add_updates(&mut w, ids);
        start_queue(&mut w)
    };
    crate::ui::refresh();
    if start {
        std::thread::spawn(run_queue);
    }
}

/// Updates the queue one program at a time; "Cancel" stops after the current one.
fn run_queue() {
    loop {
        let id = {
            let mut w = work();
            match if w.cancel { None } else { w.queue.pop_front() } {
                Some(id) => {
                    w.current = Some(id.clone());
                    id
                }
                None => {
                    w.current = None;
                    w.running = false;
                    summarize(&mut w);
                    break;
                }
            }
        };
        refresh_later();
        let outcome = apps::update(&id);
        let mut w = work();
        w.current = None;
        if outcome.updated() {
            w.done += 1;
            if let Some(c) = w.checked.as_mut() {
                c.items.retain(|u| u.id != id);
            }
        } else {
            w.run_failed += 1;
            w.failed.insert(id, outcome);
        }
    }
    crate::home::mark_stale();
    refresh_later();
}

fn set_skipped(id: &str, skip: bool) {
    state::app().update_settings(|s| {
        s.apps_skip.retain(|x| !x.eq_ignore_ascii_case(id));
        if skip {
            s.apps_skip.push(id.to_string());
        }
    });
    crate::home::mark_stale();
    crate::ui::refresh();
}

fn letter(name: &str) -> String {
    name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into())
}

/// The page is left: the search starts empty next time (the query is never saved).
pub fn leave() {
    if let Some(ui) = crate::ui::window() {
        ui.global::<Apps>().set_query("".into());
    }
}

/// Rows of the "Updates" list that match the search (name, winget id), by name.
fn view_updates(mut rows: Vec<UpdateRow>, query: &str) -> Vec<UpdateRow> {
    let query = listview::Query::new(query);
    rows.retain(|r| query.matches(&[r.name.as_str(), r.id.as_str()]));
    rows.sort_by_cached_key(|r| listview::name_key(&r.name));
    rows
}

/// Rows of the "Built-in" list that match the search (name, description), in the order of `sort`:
/// "recommended" puts the advised ones first (the list's own order inside each group), "name" is alphabetical.
fn view_builtin(mut rows: Vec<BuiltinRow>, query: &str, sort: &str) -> Vec<BuiltinRow> {
    let query = listview::Query::new(query);
    rows.retain(|r| query.matches(&[r.name.as_str(), r.desc.as_str()]));
    match sort {
        "name" => rows.sort_by_cached_key(|r| listview::name_key(&r.name)),
        _ => rows.sort_by_key(|r| !r.recommended),
    }
    rows
}

/// "Nothing found for «query»", the query cut to a sane length.
pub fn not_found(query: &str) -> String {
    let query = query.trim();
    let shown = match query.char_indices().nth(SHOWN_QUERY) {
        Some((end, _)) => format!("{}…", &query[..end]),
        None => query.to_string(),
    };
    i18n::tv("list.not_found", &[("query", &shown)])
}

/// The order of the "Updates" list: by name (the same sort as `view_updates`).
fn list_order(mut items: Vec<&Upgrade>) -> Vec<&Upgrade> {
    items.sort_by_cached_key(|u| listview::name_key(&u.name));
    items
}

/// Ids of the rows the search shows, in the list's order ("Update all" / "Update found").
fn found_ids(items: Vec<&Upgrade>, query: &str) -> Vec<String> {
    let query = listview::Query::new(query);
    list_order(items)
        .into_iter()
        .filter(|u| query.matches(&[u.name.as_str(), u.id.as_str()]))
        .map(|u| u.id.clone())
        .collect()
}

/// Results that outlive a new check: "winget can't update" stays while the program is still
/// listed with the same versions (otherwise the row looked like an ordinary update again and
/// failed the same way). Everything else starts afresh.
fn kept_after_check(failed: HashMap<String, Outcome>, old: &[Upgrade], new: &[Upgrade]) -> HashMap<String, Outcome> {
    let same = |id: &str| {
        let pair =
            |items: &[Upgrade]| items.iter().find(|u| u.id == id).map(|u| (u.version.clone(), u.available.clone()));
        pair(old).is_some_and(|p| Some(p) == pair(new))
    };
    failed.into_iter().filter(|(id, o)| *o == Outcome::CantUpdate && same(id)).collect()
}

/// `UpdateRow.state`: 0 - waits for a click, 1 - queued, 2 - updating, 3 - failed.
fn row_state(u: &Upgrade, w: &Work) -> i32 {
    if w.current.as_deref() == Some(u.id.as_str()) {
        2
    } else if w.queue.contains(&u.id) {
        1
    } else if w.failed.contains_key(&u.id) {
        3
    } else {
        0
    }
}

/// Rows in the queue or updating cannot be selected.
fn selectable(state: i32) -> bool {
    state == 0 || state == 3
}

/// A click on a row: selects it or takes the selection off. Rows that cannot be selected stay as they are.
fn toggle_selected(sel: &mut HashSet<String>, id: &str, state: i32) {
    if !selectable(state) {
        return;
    }
    if !sel.remove(id) {
        sel.insert(id.to_string());
    }
}

/// Drops ids that left the list (updated, skipped, gone after a check) or went into the queue.
/// `rows` are (id, state) of all pending rows, so rows hidden by the search keep their mark.
fn prune_selected(sel: &mut HashSet<String>, rows: &[(&str, i32)]) {
    sel.retain(|id| rows.iter().any(|(r, state)| r == id && selectable(*state)));
}

/// "Update selected": the selected ids in the order of `rows` (the list's order); the selection
/// is cleared. Ids that are no longer selectable are not taken.
fn take_selected(sel: &mut HashSet<String>, rows: &[(&str, i32)]) -> Vec<String> {
    let ids = rows
        .iter()
        .filter(|(id, state)| selectable(*state) && sel.contains(*id))
        .map(|(id, _)| id.to_string())
        .collect();
    sel.clear();
    ids
}

fn update_row(u: &Upgrade, w: &Work, selected: bool) -> UpdateRow {
    let failed = w.failed.get(&u.id);
    let state = row_state(u, w);
    UpdateRow {
        selected,
        id: u.id.as_str().into(),
        name: u.name.as_str().into(),
        letter: letter(&u.name).into(),
        versions: format!("{} → {}", u.version, u.available).into(),
        state,
        note: failed.map(|o| i18n::t(o.key())).unwrap_or_default().into(),
    }
}

// ---------------------------------------------------------------- built-in programs

fn load_builtin() {
    {
        let mut r = removal();
        if r.loaded || r.loading || r.removing {
            return;
        }
        r.loading = true;
    }
    crate::ui::refresh();
    std::thread::spawn(|| {
        let (found, incomplete) = find_builtin();
        {
            let mut r = removal();
            r.incomplete = incomplete;
            r.found = keep_marks(&r.found, found);
            r.loaded = true;
            r.loading = false;
        }
        refresh_later();
    });
}

/// Rows that stay keep the user's marks.
fn keep_marks(old: &[Found], new: Vec<Found>) -> Vec<Found> {
    let mark = |f: &Found| old.iter().find(|o| o.entry.key == f.entry.key).map_or(f.checked, |o| o.checked);
    new.into_iter().map(|f| Found { checked: mark(&f), ..f }).collect()
}

/// The list entries present on this PC: for this user or in the system image.
fn find_builtin() -> (Vec<Found>, bool) {
    // Screenshots only (`OPTI_SCREENSHOT_BUILTIN=1`, see `screenshot_builtin`): the whole list,
    // as if every program were here.
    if ALL_BUILTIN.load(Ordering::Relaxed) {
        let all = |entry: &'static Builtin| Found {
            entry,
            names: vec![entry.key.into()],
            mine: Vec::new(),
            checked: entry.recommended,
        };
        return (builtin::LIST.iter().map(all).collect(), false);
    }
    builtin_packages(appx::packages(appx::Scope::User), appx::packages(appx::Scope::Provisioned))
}

/// Без прав адміністратора Windows не показує програм самого образу — це звичайна річ, а не збій.
const ACCESS_DENIED: i32 = 0x8007_0005_u32 as i32;

fn builtin_packages(
    mine: Result<Vec<appx::Package>, i32>,
    image: Result<Vec<appx::Package>, i32>,
) -> (Vec<Found>, bool) {
    let incomplete = mine.is_err() || image.as_ref().is_err_and(|&e| e != ACCESS_DENIED);
    let (mine, image) = (mine.unwrap_or_default(), image.unwrap_or_default());
    let found = builtin::LIST
        .iter()
        .filter_map(|entry| {
            let fits = |name: &str| builtin::find(name).is_some_and(|b| b.key == entry.key);
            let mut names: Vec<String> =
                mine.iter().chain(&image).filter(|p| fits(&p.name)).map(|p| p.name.clone()).collect();
            names.sort();
            names.dedup();
            let own: Vec<String> = mine.iter().filter(|p| fits(&p.name)).map(|p| p.full.clone()).collect();
            (!names.is_empty()).then_some(Found { entry, names, mine: own, checked: entry.recommended })
        })
        .collect();
    (found, incomplete)
}

fn removal_status(outcome: adminops::Outcome, remove_mine: impl FnOnce() -> u32) -> Status {
    if outcome.cancelled {
        Status::new("apps.res.cancelled", 0, false)
    } else if outcome.failed {
        let removed = remove_mine();
        state::log(&format!("apps: helper failed ({outcome:?}), removed {removed} for this user"));
        Status::new("apps.builtin.only_you", removed, false)
    } else if outcome.appx_incomplete {
        Status::new("apps.builtin.unverified", outcome.appx_removed, false)
    } else if outcome.appx_failed > 0 {
        Status::new("apps.builtin.partly", outcome.appx_failed, false)
    } else {
        Status::new("apps.builtin.done", outcome.appx_removed, true)
    }
}

fn remove() {
    // While searching, only the marked rows the search shows (the card counts the same rows).
    let query = crate::ui::window().map(|ui| ui.global::<Apps>().get_query().to_string()).unwrap_or_default();
    let query = listview::Query::new(&query);
    let shown: Vec<String> = crate::ui::window()
        .map(|ui| ui.global::<Apps>().get_builtin().iter().map(|row| row.key.to_string()).collect())
        .unwrap_or_default();
    let chosen: Vec<Found> = {
        let mut r = removal();
        if r.removing {
            return;
        }
        let chosen = chosen(&r.found, &query, &shown);
        if chosen.is_empty() {
            return;
        }
        r.removing = true;
        r.status = Status::default();
        chosen
    };
    crate::ui::refresh();
    std::thread::spawn(move || {
        let names: Vec<String> = chosen.iter().flat_map(|f| f.names.clone()).collect();
        let outcome = adminops::run(adminops::Task::RemoveAppx(names));
        let status = removal_status(outcome, || {
            let mine: Vec<&String> = chosen.iter().flat_map(|f| &f.mine).collect();
            mine.iter().filter(|full| appx::remove_for_user(full).is_ok()).count() as u32
        });
        let (found, incomplete) = find_builtin();
        {
            let mut r = removal();
            r.incomplete = incomplete;
            r.found = keep_marks(&r.found, found);
            r.loaded = true;
            r.removing = false;
            r.status = status;
        }
        refresh_later();
    });
}

/// What "Remove" takes: the marked programs the search shows, of those whose rows (`shown` — their
/// keys) are in the window now. The list may have been read again since the window was drawn, and a
/// new recommended program comes marked: the user has not seen it yet.
fn chosen(found: &[Found], query: &listview::Query, shown: &[String]) -> Vec<Found> {
    let in_window = |f: &Found| shown.iter().any(|key| key == f.entry.key);
    found.iter().filter(|f| f.checked && in_window(f) && builtin_shown(f, query)).cloned().collect()
}

/// Whether the search shows this built-in program (the same fields as `view_builtin`).
fn builtin_shown(f: &Found, query: &listview::Query) -> bool {
    let row = builtin_row(f);
    query.matches(&[row.name.as_str(), row.desc.as_str()])
}

fn builtin_row(f: &Found) -> BuiltinRow {
    let name = i18n::t(&format!("appx.{}", f.entry.key));
    BuiltinRow {
        key: f.entry.key.into(),
        letter: letter(&name).into(),
        name: name.into(),
        desc: if f.entry.desc { i18n::t(&format!("appx.{}.d", f.entry.key)) } else { String::new() }.into(),
        checked: f.checked,
        recommended: f.entry.recommended,
    }
}

// ---------------------------------------------------------------- show

pub fn fill(ui: &MainWindow) {
    let g = ui.global::<Apps>();
    let skip = state::app().settings().apps_skip.clone();
    let stored = state::app().settings().sorts.get(SORT_KEY).cloned();
    let sort = listview::sort_or_default(stored.as_deref(), &BUILTIN_SORTS);
    let query = g.get_query().to_string();
    let searching = !query.trim().is_empty();
    let mut missing_text = String::new();
    {
        let mut w = work();
        let checked = w.checked.get_or_insert_with(apps::load).clone();
        let (pending, skipped): (Vec<&Upgrade>, Vec<&Upgrade>) =
            checked.items.iter().partition(|u| !upgrades::skipped(&skip, &u.id));
        let states: Vec<(&str, i32)> = pending.iter().map(|u| (u.id.as_str(), row_state(u, &w))).collect();
        let marked = SELECTED.with_borrow_mut(|sel| {
            prune_selected(sel, &states);
            sel.clone()
        });
        g.set_updates_selected(marked.len() as i32);
        let rows: Vec<UpdateRow> = pending.iter().map(|u| update_row(u, &w, marked.contains(&u.id))).collect();
        let skipped_rows: Vec<UpdateRow> = skipped.iter().map(|u| update_row(u, &w, false)).collect();
        let (rows, skipped_rows) = (view_updates(rows, &query), view_updates(skipped_rows, &query));
        let listed = !pending.is_empty() || !skipped.is_empty();
        if searching && g.get_tab() == "updates" && !w.checking && listed && rows.is_empty() && skipped_rows.is_empty()
        {
            missing_text = not_found(&query);
        }
        UPDATES.with(|m| bind(m, rows, || g.get_updates(), |v| g.set_updates(v)));
        SKIPPED.with(|m| bind(m, skipped_rows, || g.get_skipped(), |v| g.set_skipped(v)));
        g.set_updates_total(pending.len() as i32);
        g.set_updates_found(found_ids(pending.clone(), &query).len() as i32);
        g.set_checking(w.checking);
        g.set_updating(w.running);
        g.set_waiting(!w.running && !w.queue.is_empty());
        g.set_stopping(w.running && w.cancel);
        g.set_missing(w.missing);
        let at = if checked.at == 0 {
            i18n::t("apps.checked.never")
        } else {
            i18n::tv("apps.checked", &[("ago", &format::ago(crate::play::now().saturating_sub(checked.at)))])
        };
        g.set_checked_at(at.into());
        g.set_status(w.status.text().into());
        g.set_status_ok(w.status.ok);
    }
    let r = removal();
    let rows: Vec<BuiltinRow> = r.found.iter().map(builtin_row).collect();
    let total = rows.len();
    let rows = view_builtin(rows, &query, sort);
    if searching && g.get_tab() == "builtin" && !r.loading && total > 0 && rows.is_empty() {
        missing_text = not_found(&query);
    }
    // While searching, the card counts the rows the search shows: "Remove" takes exactly those.
    let folded = listview::Query::new(&query);
    let shown: Vec<&Found> = r.found.iter().filter(|f| builtin_shown(f, &folded)).collect();
    g.set_builtin_total(shown.len() as i32);
    g.set_sort(sort.into());
    g.set_not_found(missing_text.into());
    BUILTIN.with(|m| bind(m, rows, || g.get_builtin(), |v| g.set_builtin(v)));
    // Read again: the rows from the last time stay on screen meanwhile.
    g.set_builtin_loading((r.loading || !r.loaded) && total == 0);
    g.set_removing(r.removing);
    g.set_builtin_incomplete(r.incomplete);
    g.set_builtin_status(r.status.text().into());
    g.set_builtin_ok(r.status.ok);
    g.set_selected_count(shown.iter().filter(|f| f.checked).count() as i32);
}

/// Screenshot mode only (set before the page opens): `OPTI_SCREENSHOT_BUILTIN=1` lists every
/// built-in program, as if all were on this PC. A normal run never reads the variable.
pub fn screenshot_builtin() {
    ALL_BUILTIN.store(std::env::var_os("OPTI_SCREENSHOT_BUILTIN").is_some_and(|v| v == "1"), Ordering::Relaxed);
}

/// Screenshots only. `OPTI_SCREENSHOT_SELECT=<n>` selects the first n rows of the "Updates" list;
/// `OPTI_SCREENSHOT_CANT=<winget id>` shows that row as one winget cannot update.
pub fn screenshot_state() {
    let n: usize = std::env::var("OPTI_SCREENSHOT_SELECT").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let cant = std::env::var("OPTI_SCREENSHOT_CANT").ok();
    if n == 0 && cant.is_none() {
        return;
    }
    let skip = state::app().settings().apps_skip.clone();
    let mut w = work();
    let checked = w.checked.get_or_insert_with(apps::load).clone();
    if let Some(id) = cant {
        w.failed.insert(id, Outcome::CantUpdate);
    }
    let first: Vec<String> =
        list_order(checked.pending(&skip).collect()).iter().take(n).map(|u| u.id.clone()).collect();
    drop(w);
    SELECTED.with_borrow_mut(|sel| sel.extend(first));
    crate::ui::refresh();
}

/// For the Home page: updates waiting, if the last check is fresh.
pub fn advice_count() -> Option<u32> {
    let skip = state::app().settings().apps_skip.clone();
    work().checked.get_or_insert_with(apps::load).advice_count(&skip, crate::play::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update(name: &str, id: &str) -> UpdateRow {
        UpdateRow { name: name.into(), id: id.into(), ..Default::default() }
    }

    fn builtin(name: &str, desc: &str, recommended: bool) -> BuiltinRow {
        BuiltinRow { name: name.into(), desc: desc.into(), recommended, ..Default::default() }
    }

    fn names<T>(rows: &[T], name: impl Fn(&T) -> &str) -> Vec<String> {
        rows.iter().map(|r| name(r).to_string()).collect()
    }

    fn updates() -> Vec<UpdateRow> {
        vec![
            update("Telegram Desktop", "Telegram.TelegramDesktop"),
            update("Блокнот++", "Notepad++.Notepad++"),
            update("7-Zip", "7zip.7zip"),
            update("Google Chrome", "Google.Chrome"),
        ]
    }

    fn upgrade(name: &str, id: &str, available: &str) -> Upgrade {
        Upgrade { name: name.into(), id: id.into(), version: "1.0".into(), available: available.into() }
    }

    #[test]
    fn cancelling_removal_never_removes_for_the_current_user() {
        let cancelled = adminops::Outcome { cancelled: true, ..Default::default() };
        let status = removal_status(cancelled, || panic!("видалення після відмови в UAC"));
        assert_eq!(status.key, "apps.res.cancelled");
        assert!(!status.ok);

        let failed = adminops::Outcome { failed: true, ..Default::default() };
        let status = removal_status(failed, || 2);
        assert_eq!((status.key, status.count), ("apps.builtin.only_you", 2));
    }

    #[test]
    fn update_all_takes_the_found_rows_in_the_list_order() {
        let items = [
            upgrade("Viber", "Rakuten.Viber", "2"),
            upgrade("7-Zip", "7zip.7zip", "2"),
            upgrade("Блокнот++", "N", "2"),
        ];
        assert_eq!(found_ids(items.iter().collect(), ""), ["7zip.7zip", "Rakuten.Viber", "N"]);
        assert_eq!(found_ids(items.iter().collect(), "VIB"), ["Rakuten.Viber"]);
    }

    #[test]
    fn stopping_rejects_additions_until_the_next_run() {
        let mut w = Work { running: true, current: Some("A".into()), cancel: true, ..Work::default() };
        add_updates(&mut w, vec!["B".into(), "C".into()]);
        w.running = false;
        w.current = None;
        add_updates(&mut w, vec!["D".into()]);
        assert!(start_queue(&mut w));
        assert_eq!(w.queue, ["D"]);
    }

    #[test]
    fn summary_ignores_failures_from_previous_runs() {
        let mut w = Work::default();
        w.failed.insert("A".into(), Outcome::Network);
        add_updates(&mut w, vec!["B".into()]);
        assert!(start_queue(&mut w));
        w.done = 1;
        summarize(&mut w);
        assert!(w.status.ok);
        assert_eq!(w.status.count, 1);
        assert!(w.failed.contains_key("A"));
    }

    #[test]
    fn a_late_check_does_not_replace_the_newer_list() {
        let mut w = Work::default();
        let new = Checked { at: 12, items: vec![upgrade("B", "B", "2")] };
        accept_check(&mut w, new.clone());
        accept_check(&mut w, Checked { at: 11, items: vec![] });
        assert_eq!(w.checked, Some(new));
    }

    #[test]
    fn package_query_errors_leave_the_other_list_visible() {
        let news = appx::Package { name: "Microsoft.BingNews".into(), full: "news".into(), family: "family".into() };
        let (found, partial) = builtin_packages(Ok(vec![news.clone()]), Err(-1));
        assert!(partial);
        assert_eq!(found[0].mine, ["news"]);
        let (found, partial) = builtin_packages(Err(-1), Ok(vec![news]));
        assert!(partial);
        assert_eq!(found[0].names, ["Microsoft.BingNews"]);
        assert!(!builtin_packages(Ok(vec![]), Ok(vec![])).1);
        assert!(!builtin_packages(Ok(vec![]), Err(ACCESS_DENIED)).1, "без прав образ не видно завжди");
        assert!(builtin_packages(Err(ACCESS_DENIED), Ok(vec![])).1);
    }

    fn found(key: &str, checked: bool) -> Found {
        Found {
            entry: builtin::LIST.iter().find(|b| b.key == key).expect("entry"),
            names: Vec::new(),
            mine: Vec::new(),
            checked,
        }
    }

    #[test]
    fn remove_takes_only_marked_programs_the_window_shows() {
        let list = [found("news", true), found("weather", false), found("candy", true)];
        let shown = ["news".to_string(), "weather".into()];
        let keys = |query: &str| -> Vec<&str> {
            chosen(&list, &listview::Query::new(query), &shown).iter().map(|f| f.entry.key).collect()
        };
        assert_eq!(keys(""), ["news"], "candy was found after the window was drawn");
        assert!(keys("no such program").is_empty());
    }

    #[test]
    fn reading_the_builtin_list_again_keeps_the_marks() {
        let old = [found("news", false), found("weather", true), found("tips", true)];
        let new = vec![found("news", true), found("weather", false), found("candy", true)];
        let marks: Vec<_> = keep_marks(&old, new).iter().map(|f| (f.entry.key, f.checked)).collect();
        assert_eq!(marks, [("news", false), ("weather", true), ("candy", true)]);
    }

    #[test]
    fn the_queue_waits_for_a_running_check() {
        let mut w = Work { checking: true, queue: VecDeque::from(["A".to_string()]), ..Work::default() };
        assert!(!start_queue(&mut w), "a click during a check queues the program");
        assert!(!w.running);
        w.checking = false;
        assert!(start_queue(&mut w), "the check ended: the queue starts");
        assert!(w.running);
        assert!(!start_queue(&mut w), "already running");
    }

    #[test]
    fn cant_update_outlives_a_check_while_the_versions_stay() {
        let old = [upgrade("Viber", "Rakuten.Viber", "29.7"), upgrade("Epic", "Epic", "2")];
        let failed =
            HashMap::from([("Rakuten.Viber".to_string(), Outcome::CantUpdate), ("Epic".to_string(), Outcome::Network)]);
        let kept = kept_after_check(failed.clone(), &old, &old);
        assert_eq!(
            kept,
            HashMap::from([("Rakuten.Viber".to_string(), Outcome::CantUpdate)]),
            "other results start afresh"
        );
        let newer = [upgrade("Viber", "Rakuten.Viber", "29.8")];
        assert!(kept_after_check(failed.clone(), &old, &newer).is_empty(), "a new version gets a new try");
        assert!(kept_after_check(failed, &old, &[]).is_empty(), "gone from the list");
    }

    #[test]
    fn updates_are_sorted_by_name_and_an_empty_query_keeps_all() {
        let shown = view_updates(updates(), "");
        assert_eq!(names(&shown, |r| r.name.as_str()), ["7-Zip", "Google Chrome", "Telegram Desktop", "Блокнот++"]);
        assert_eq!(view_updates(updates(), "   ").len(), 4);
    }

    #[test]
    fn updates_match_name_or_winget_id_ignoring_case() {
        let shown = view_updates(updates(), "CHROME");
        assert_eq!(names(&shown, |r| r.id.as_str()), ["Google.Chrome"]);
        // The id alone is enough: the name has no "tegram.t".
        assert_eq!(view_updates(updates(), "gram.tele").len(), 1);
        assert_eq!(names(&view_updates(updates(), "БЛОКНОТ"), |r| r.name.as_str()), ["Блокнот++"]);
        assert!(view_updates(updates(), "firefox").is_empty());
    }

    fn ids(set: &HashSet<String>) -> Vec<&str> {
        let mut v: Vec<&str> = set.iter().map(String::as_str).collect();
        v.sort_unstable();
        v
    }

    fn set(items: &[&str]) -> HashSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_click_toggles_only_rows_that_wait_or_failed() {
        let mut sel = HashSet::new();
        toggle_selected(&mut sel, "a", 0);
        toggle_selected(&mut sel, "b", 3);
        assert_eq!(ids(&sel), ["a", "b"]);
        toggle_selected(&mut sel, "a", 0);
        assert_eq!(ids(&sel), ["b"]);
        // Queued and updating rows cannot be selected.
        toggle_selected(&mut sel, "c", 1);
        toggle_selected(&mut sel, "d", 2);
        assert_eq!(ids(&sel), ["b"]);
    }

    #[test]
    fn selection_drops_ids_that_left_the_list_or_entered_the_queue() {
        let mut sel = set(&["a", "b", "c", "gone"]);
        // "b" is queued now, "c" is updating, "gone" is no longer pending (updated or skipped).
        prune_selected(&mut sel, &[("a", 0), ("b", 1), ("c", 2), ("d", 0)]);
        assert_eq!(ids(&sel), ["a"]);
        prune_selected(&mut sel, &[]);
        assert!(sel.is_empty());
    }

    #[test]
    fn update_selected_takes_the_list_order_and_clears_the_selection() {
        let mut sel = set(&["z", "a", "m", "gone"]);
        let rows = [("a", 0), ("b", 0), ("m", 3), ("z", 0)];
        assert_eq!(take_selected(&mut sel, &rows), ["a", "m", "z"]);
        assert!(sel.is_empty());
        // A row queued meanwhile is not taken a second time.
        let mut sel = set(&["a", "b"]);
        assert_eq!(take_selected(&mut sel, &[("a", 1), ("b", 0)]), ["b"]);
    }

    #[test]
    fn rows_hidden_by_the_search_stay_selected_and_count() {
        let mut sel = set(&["Google.Chrome", "7zip.7zip"]);
        let shown = view_updates(updates(), "telegram");
        assert_eq!(shown.len(), 1);
        // Prune looks at all pending rows, not at the shown ones.
        let pending = [("Google.Chrome", 0), ("7zip.7zip", 0), ("Telegram.TelegramDesktop", 0)];
        prune_selected(&mut sel, &pending);
        assert_eq!(sel.len(), 2);
        let all = [("7zip.7zip", 0), ("Google.Chrome", 0), ("Telegram.TelegramDesktop", 0)];
        assert_eq!(take_selected(&mut sel, &all), ["7zip.7zip", "Google.Chrome"]);
    }

    #[test]
    fn equal_names_keep_their_order() {
        let rows = vec![update("Chrome", "b"), update("chrome", "a"), update("Brave", "c")];
        assert_eq!(names(&view_updates(rows, ""), |r| r.id.as_str()), ["c", "b", "a"]);
    }

    fn builtins() -> Vec<BuiltinRow> {
        vec![
            builtin("Спотіфай", "Якщо слухаєте музику", false),
            builtin("Новини Microsoft", "Стрічка новин із рекламою", true),
            builtin("Погода", "", false),
            builtin("TikTok", "Ярлик-реклама від Windows", true),
        ]
    }

    #[test]
    fn recommended_first_keeps_the_lists_order_inside_each_group() {
        let shown = view_builtin(builtins(), "", "recommended");
        assert_eq!(names(&shown, |r| r.name.as_str()), ["Новини Microsoft", "TikTok", "Спотіфай", "Погода"]);
        // An unknown sort id is the default one.
        let shown = view_builtin(builtins(), "", "other");
        assert_eq!(names(&shown, |r| r.name.as_str()), ["Новини Microsoft", "TikTok", "Спотіфай", "Погода"]);
    }

    #[test]
    fn builtin_by_name_puts_latin_before_cyrillic() {
        let shown = view_builtin(builtins(), "", "name");
        assert_eq!(names(&shown, |r| r.name.as_str()), ["TikTok", "Новини Microsoft", "Погода", "Спотіфай"]);
    }

    #[test]
    fn builtin_search_covers_name_and_description_in_both_sorts() {
        let by_name = view_builtin(builtins(), "реклам", "name");
        assert_eq!(names(&by_name, |r| r.name.as_str()), ["TikTok", "Новини Microsoft"]);
        let by_rec = view_builtin(builtins(), "ПОГОД", "recommended");
        assert_eq!(names(&by_rec, |r| r.name.as_str()), ["Погода"]);
        assert!(view_builtin(builtins(), "xbox", "name").is_empty());
    }

    #[test]
    fn not_found_cuts_a_long_query_on_a_character() {
        i18n::set_language("uk");
        let long = "я".repeat(60);
        let text = not_found(&format!("  {long}  "));
        assert!(text.contains(&format!("{}…", "я".repeat(SHOWN_QUERY))), "{text}");
        assert!(!text.contains(&long));
        assert!(not_found(" abc ").contains("«abc»"));
    }
}
