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
use slint::{ComponentHandle, VecModel};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::{Mutex, MutexGuard, OnceLock};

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
    /// Full names installed for this user: removed here if the helper is refused.
    mine: Vec<String>,
    checked: bool,
}

#[derive(Default)]
struct Removal {
    loaded: bool,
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
}

fn refresh_later() {
    let _ = slint::invoke_from_event_loop(crate::ui::refresh);
}

/// The page opens: a fresh check if the last one is older than a few minutes.
pub fn open() {
    let stale = {
        let mut w = work();
        let checked = w.checked.get_or_insert_with(apps::load);
        crate::play::now().saturating_sub(checked.at) > upgrades::PAGE_FRESH
    };
    if stale {
        check();
    }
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
        let ids: Vec<String> = {
            let skip = state::app().settings().apps_skip.clone();
            let w = work();
            w.checked.as_ref().map(|c| c.pending(&skip).map(|u| u.id.clone()).collect()).unwrap_or_default()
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
                Ok(checked) => {
                    w.missing = false;
                    w.failed.clear();
                    w.checked = Some(checked);
                }
                Err(CheckError::Missing) => w.missing = true,
                Err(CheckError::Failed) => w.status = Status::new("apps.check_failed", 0, false),
            }
        }
        crate::home::mark_stale();
        refresh_later();
    });
}

fn enqueue(ids: Vec<String>) {
    let start = {
        let mut w = work();
        if w.checking {
            return;
        }
        for id in ids {
            if w.current.as_deref() != Some(id.as_str()) && !w.queue.contains(&id) {
                w.failed.remove(&id);
                w.queue.push_back(id);
            }
        }
        let start = !w.running && !w.queue.is_empty();
        if start {
            w.running = true;
            w.cancel = false;
            w.done = 0;
            w.status = Status::default();
        }
        start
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
            match w.queue.pop_front().filter(|_| !w.cancel) {
                Some(id) => {
                    w.current = Some(id.clone());
                    id
                }
                None => {
                    w.current = None;
                    w.running = false;
                    let failed = w.failed.len() as u32;
                    w.status = match (w.done, failed) {
                        (0, 0) => Status::default(),
                        (done, 0) => Status::new("apps.done", done, true),
                        (_, failed) => Status::new("apps.failed", failed, false),
                    };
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
    rows.retain(|r| listview::matches(query, &[r.name.as_str(), r.id.as_str()]));
    rows.sort_by(|a, b| listview::cmp_names(&a.name, &b.name));
    rows
}

/// Rows of the "Built-in" list that match the search (name, description), in the order of `sort`:
/// "recommended" puts the advised ones first (the list's own order inside each group), "name" is alphabetical.
fn view_builtin(mut rows: Vec<BuiltinRow>, query: &str, sort: &str) -> Vec<BuiltinRow> {
    rows.retain(|r| listview::matches(query, &[r.name.as_str(), r.desc.as_str()]));
    match sort {
        "name" => rows.sort_by(|a, b| listview::cmp_names(&a.name, &b.name)),
        _ => rows.sort_by_key(|r| !r.recommended),
    }
    rows
}

/// "Nothing found for «query»", the query cut to a sane length.
fn not_found(query: &str) -> String {
    let query = query.trim();
    let shown = match query.char_indices().nth(SHOWN_QUERY) {
        Some((end, _)) => format!("{}…", &query[..end]),
        None => query.to_string(),
    };
    i18n::tv("list.not_found", &[("query", &shown)])
}

fn update_row(u: &Upgrade, w: &Work) -> UpdateRow {
    let failed = w.failed.get(&u.id);
    let state = if w.current.as_deref() == Some(u.id.as_str()) {
        2
    } else if w.queue.contains(&u.id) {
        1
    } else if failed.is_some() {
        3
    } else {
        0
    };
    UpdateRow {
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
        if r.loaded || r.loading {
            return;
        }
        r.loading = true;
    }
    crate::ui::refresh();
    std::thread::spawn(|| {
        let found = find_builtin();
        {
            let mut r = removal();
            r.found = found;
            r.loaded = true;
            r.loading = false;
        }
        refresh_later();
    });
}

/// The list entries present on this PC: for this user or in the system image.
fn find_builtin() -> Vec<Found> {
    // Screenshots only (`OPTI_SCREENSHOT_BUILTIN=1`): the whole list, as if every program were here.
    if std::env::var_os("OPTI_SCREENSHOT_BUILTIN").is_some_and(|v| v == "1") {
        let all = |entry: &'static Builtin| Found {
            entry,
            names: vec![entry.key.into()],
            mine: Vec::new(),
            checked: entry.recommended,
        };
        return builtin::LIST.iter().map(all).collect();
    }
    let mine = appx::user_packages();
    let image = appx::provisioned();
    builtin::LIST
        .iter()
        .filter_map(|entry| {
            let fits = |name: &str| builtin::find(name).is_some_and(|b| b.key == entry.key);
            let mut names: Vec<String> = mine.iter().chain(&image).filter(|p| fits(&p.name)).map(|p| p.name.clone()).collect();
            names.sort();
            names.dedup();
            let own: Vec<String> = mine.iter().filter(|p| fits(&p.name)).map(|p| p.full.clone()).collect();
            (!names.is_empty()).then_some(Found { entry, names, mine: own, checked: entry.recommended })
        })
        .collect()
}

fn remove() {
    let chosen: Vec<Found> = {
        let mut r = removal();
        if r.removing {
            return;
        }
        let chosen: Vec<Found> = r.found.iter().filter(|f| f.checked).cloned().collect();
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
        let status = if outcome.cancelled || outcome.failed {
            // Without the rights: at least for this user.
            let mine: Vec<&String> = chosen.iter().flat_map(|f| &f.mine).collect();
            let removed = mine.iter().filter(|full| appx::remove_for_user(full).is_ok()).count();
            state::log(&format!("apps: helper refused ({outcome:?}), removed {removed} for this user"));
            Status::new("apps.builtin.only_you", removed as u32, false)
        } else if outcome.appx_failed > 0 {
            Status::new("apps.builtin.partly", outcome.appx_failed, false)
        } else {
            Status::new("apps.builtin.done", outcome.appx_removed, true)
        };
        let found = find_builtin();
        {
            let mut r = removal();
            // Rows that stay keep the user's marks.
            let marks: HashMap<&str, bool> = r.found.iter().map(|f| (f.entry.key, f.checked)).collect();
            r.found = found
                .into_iter()
                .map(|f| Found { checked: marks.get(f.entry.key).copied().unwrap_or(f.checked), ..f })
                .collect();
            r.removing = false;
            r.status = status;
        }
        refresh_later();
    });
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
        let rows: Vec<UpdateRow> = pending.iter().map(|u| update_row(u, &w)).collect();
        let skipped_rows: Vec<UpdateRow> = skipped.iter().map(|u| update_row(u, &w)).collect();
        let (rows, skipped_rows) = (view_updates(rows, &query), view_updates(skipped_rows, &query));
        if searching && g.get_tab() == "updates" && !pending.is_empty() && rows.is_empty() {
            missing_text = not_found(&query);
        }
        UPDATES.with(|m| bind(m, rows, || g.get_updates(), |v| g.set_updates(v)));
        SKIPPED.with(|m| bind(m, skipped_rows, || g.get_skipped(), |v| g.set_skipped(v)));
        g.set_updates_total(pending.len() as i32);
        g.set_checking(w.checking);
        g.set_updating(w.running);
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
    g.set_builtin_total(total as i32);
    g.set_sort(sort.into());
    g.set_not_found(missing_text.into());
    BUILTIN.with(|m| bind(m, rows, || g.get_builtin(), |v| g.set_builtin(v)));
    g.set_builtin_loading(r.loading || !r.loaded);
    g.set_removing(r.removing);
    g.set_builtin_status(r.status.text().into());
    g.set_builtin_ok(r.status.ok);
    g.set_selected_count(r.found.iter().filter(|f| f.checked).count() as i32);
}

/// For the Home page: updates waiting, if the last check is fresh.
pub fn advice_count() -> Option<u32> {
    let skip = state::app().settings().apps_skip.clone();
    apps::load().advice_count(&skip, crate::play::now())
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
