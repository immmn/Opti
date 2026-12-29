//! The "Advanced" tab of "Startup": everything that starts with Windows or plugs into it, as in
//! Autoruns. The list is read in the background each time the tab opens; signatures are checked
//! in the background too, once per unchanged file, and rows update as they arrive.
//! Turning off something that may break Windows asks first and offers a restore point.

use crate::models::bind;
use crate::{adminops, state, ExtRow, MainWindow, Startup};
use opti_core::autoruns::is_microsoft;
use opti_core::system::health::Created;
use opti_core::{i18n, listview};
use opti_win::autoruns::{self, Category, Entry, Place};
use opti_win::system;
use slint::{ComponentHandle, VecModel};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// Signatures come back in batches of this many files, so the list fills in as they arrive.
const BATCH: usize = 16;

/// `ExtRow::sign`.
const SIGN_CHECKING: i32 = 0;
const SIGN_SIGNED: i32 = 1;
const SIGN_UNSIGNED: i32 = 2;
const SIGN_MISSING: i32 = 3;

/// Windows error codes the result line tells apart.
const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_ALREADY_EXISTS: u32 = 183;

type Stamp = (u64, std::time::SystemTime);
type Signers = HashMap<String, (Option<Stamp>, Option<String>)>;

fn stamp(path: &str) -> Option<Stamp> {
    let file = std::fs::metadata(path).ok()?;
    Some((file.len(), file.modified().ok()?))
}

thread_local! {
    static ENTRIES: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
    static LOADING: Cell<bool> = const { Cell::new(false) };
    static SIGNERS: RefCell<Signers> = RefCell::new(HashMap::new());
    static GENERATION: Cell<u64> = const { Cell::new(0) };
    static SIGNING: Cell<bool> = const { Cell::new(false) };
    static ROWS: Rc<VecModel<ExtRow>> = Rc::new(VecModel::default());
    /// A change runs (the helper may wait for UAC): the switches wait too.
    static BUSY: Cell<bool> = const { Cell::new(false) };
    /// A reading was asked for while one ran: the list may be older than the last change.
    static AGAIN: Cell<bool> = const { Cell::new(false) };
    /// The entry the open warning asks about (its place, `Place::id`) and the state asked for. By
    /// place, not by row: the list may be read again while the warning is open.
    static PENDING: RefCell<Option<(String, bool)>> = const { RefCell::new(None) };
    /// The result line of the last change.
    static STATUS: RefCell<String> = const { RefCell::new(String::new()) };
}

/// A fresh list in the background.
pub(crate) fn open() {
    if LOADING.get() {
        AGAIN.set(true);
        return;
    }
    GENERATION.set(GENERATION.get() + 1);
    LOADING.set(true);
    crate::ui::refresh();
    std::thread::spawn(|| {
        let entries = autoruns::list();
        let files: HashMap<_, _> =
            entries.iter().filter(|e| e.exists).filter_map(|e| Some((key(&e.image), stamp(&e.image)?))).collect();
        let _ = slint::invoke_from_event_loop(move || {
            SIGNERS.with_borrow_mut(|s| retain_current(s, &files));
            ENTRIES.with(|e| *e.borrow_mut() = entries);
            LOADING.set(false);
            if AGAIN.replace(false) {
                open();
                return;
            }
            sign_missing();
            crate::ui::refresh();
        });
    });
}

/// The page or the tab is entered: the last result line goes, the list is read afresh.
pub fn enter() {
    leave();
    STATUS.with(|s| s.borrow_mut().clear());
    open();
}

/// The page is left (or entered again): a warning still open is the same as "Cancel".
pub fn leave() {
    GENERATION.set(GENERATION.get() + 1);
    if PENDING.take().is_some() {
        show_warning(None);
    }
}

/// A switch on a row. Turning off something that may break Windows asks first.
pub fn toggle(id: i32, on: bool) {
    if BUSY.get() || LOADING.get() {
        return;
    }
    let Some(entry) = ENTRIES.with(|e| e.borrow().get(id.max(0) as usize).cloned()) else { return };
    if entry.locked() || entry.enabled == on {
        return;
    }
    if !entry.exists {
        decide(entry, on, None);
        return;
    }
    let generation = GENERATION.get();
    let known = SIGNERS.with_borrow(|s| s.get(&key(&entry.image)).cloned());
    BUSY.set(true);
    crate::ui::refresh();
    std::thread::spawn(move || {
        let before = stamp(&entry.image);
        let publisher = match known {
            Some((Some(old), publisher)) if Some(old) == before => publisher,
            _ => autoruns::sign::signer(&entry.image),
        };
        let unchanged = before == stamp(&entry.image);
        let _ = slint::invoke_from_event_loop(move || {
            BUSY.set(false);
            if generation == GENERATION.get() {
                if unchanged {
                    SIGNERS.with_borrow_mut(|s| s.insert(key(&entry.image), (before, publisher.clone())));
                    // Turned off, it would never be shown again to turn it back on.
                    if on || !leaves_the_list(&entry, publisher.as_deref()) {
                        decide(entry, on, publisher);
                    }
                } else {
                    open();
                }
            }
            crate::ui::refresh();
        });
    });
}

/// Asks first when turning off may break something, otherwise switches.
fn decide(entry: Entry, on: bool, publisher: Option<String>) {
    match entry.risk(publisher.as_deref()).filter(|_| !on) {
        Some(risk) => {
            PENDING.with(|p| *p.borrow_mut() = Some((entry.place.id(), on)));
            show_warning(Some((&entry.name, i18n::t(risk.key()))));
        }
        None => apply(entry, on, false),
    }
}

/// The warning's answer: 0 — cancel, 1 — turn off without a restore point, 2 — with one.
pub fn answer(choice: i32) {
    let pending = PENDING.take();
    show_warning(None);
    let Some((id, on)) = pending.filter(|_| choice > 0) else { return };
    if BUSY.get() || LOADING.get() {
        return;
    }
    // The same entry, still in the state the warning was about; otherwise nothing is done.
    let entry = ENTRIES.with(|e| e.borrow().iter().find(|e| e.place.id() == id && e.enabled != on).cloned());
    if let Some(entry) = entry {
        apply(entry, on, choice == 2);
    }
}

fn show_warning(about: Option<(&str, String)>) {
    if let Some(ui) = crate::ui::window() {
        let g = ui.global::<Startup>();
        g.set_warn_open(about.is_some());
        if let Some((name, text)) = about {
            g.set_warn_name(name.into());
            g.set_warn_text(text.into());
        }
    }
}

/// The warning with the text of this risk (`autoruns.risk.<risk>`), for a screenshot: no entry
/// waits on it, so every answer only closes it.
pub fn screenshot_warning(risk: &str) {
    show_warning(Some(("WinDefend", i18n::t(&format!("autoruns.risk.{risk}")))));
}

/// How a change ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Done {
    Changed,
    /// The user said no to UAC.
    Cancelled,
    /// The restore point was not made, so nothing changed.
    NoRestorePoint,
    PointUnconfirmed,
    /// A Windows error code.
    Code(u32),
    /// The helper did not answer.
    Failed,
}

/// Switches in the background; the list is read again afterwards.
fn apply(entry: Entry, on: bool, restore_point: bool) {
    BUSY.set(true);
    STATUS.with(|s| s.borrow_mut().clear());
    crate::ui::refresh();
    std::thread::spawn(move || {
        let done = switch(&entry, on, restore_point);
        let _ = slint::invoke_from_event_loop(move || {
            state::log(&format!("autoruns: {} -> {on} (point {restore_point}): {done:?}", entry.place.id()));
            STATUS.with(|s| *s.borrow_mut() = message(done, restore_point));
            BUSY.set(false);
            if matches!(entry.place, Place::Approved(_)) {
                crate::startpage::reload();
            }
            crate::home::mark_stale();
            open();
        });
    });
}

/// The change itself. What needs rights goes to the helper (one UAC), and so does the restore
/// point; an entry of the user's own is switched here, after the helper made the point.
fn switch(entry: &Entry, on: bool, restore_point: bool) -> Done {
    let helper = |id: Option<String>, restore_point: bool| {
        let Some(task) = adminops::autorun_task(id, on, restore_point) else { return Done::Failed };
        let outcome = adminops::run(task);
        if outcome.cancelled {
            Done::Cancelled
        } else if outcome.failed {
            Done::Failed
        } else if restore_point && outcome.restore != Some(Created::Done) {
            match outcome.restore {
                Some(Created::Failed(_)) => Done::NoRestorePoint,
                _ => Done::PointUnconfirmed,
            }
        } else {
            outcome.autorun_error.map_or(Done::Changed, Done::Code)
        }
    };
    // With rights the helper's work runs right here, restore point included. A task with a
    // restore point goes there at once too: Windows' tasks (the ones warned about) need rights, and
    // so the point and the switch take one UAC, not two.
    let task = matches!(entry.place, Place::Task { .. });
    if system::is_admin() || entry.needs_admin() || (restore_point && task) {
        return helper(Some(entry.place.id()), restore_point);
    }
    if restore_point {
        let made = helper(None, true);
        if made != Done::Changed {
            return made;
        }
    }
    match autoruns::set_enabled(entry, on) {
        Ok(()) => Done::Changed,
        // A task of the system or of another user: the helper with rights.
        Err(ERROR_ACCESS_DENIED) => helper(Some(entry.place.id()), false),
        Err(code) => Done::Code(code),
    }
}

/// The result line over the list; empty when all went as asked without a restore point.
fn message(done: Done, restore_point: bool) -> String {
    match done {
        Done::Changed if restore_point => i18n::t("autoruns.restore_done"),
        Done::Changed => String::new(),
        Done::Cancelled => i18n::t("startup.cancelled"),
        Done::PointUnconfirmed => i18n::t("restore.unconfirmed"),
        Done::NoRestorePoint => i18n::t("autoruns.err.restore"),
        // Only the helper's answer (a refusal here goes on to the helper): even with rights.
        Done::Code(ERROR_ACCESS_DENIED) => i18n::t("autoruns.err.protected"),
        Done::Code(ERROR_ALREADY_EXISTS) => i18n::t("autoruns.err.exists"),
        Done::Code(ERROR_FILE_NOT_FOUND) => i18n::t("autoruns.err.gone"),
        Done::Code(_) | Done::Failed => i18n::t("startup.err.other"),
    }
}

fn key(path: &str) -> String {
    path.to_lowercase()
}

fn retain_current(signers: &mut Signers, files: &HashMap<String, Stamp>) {
    signers.retain(|path, (old, _)| old.is_some() && old.as_ref() == files.get(path));
}

/// Checks the files no one checked yet, in one background thread at a time.
fn sign_missing() {
    if SIGNING.get() || LOADING.get() {
        return;
    }
    let mut wanted: Vec<String> = ENTRIES.with(|entries| {
        SIGNERS.with(|signers| {
            let signers = signers.borrow();
            entries
                .borrow()
                .iter()
                .filter(|e| e.exists && !signers.contains_key(&key(&e.image)))
                .map(|e| e.image.clone())
                .collect()
        })
    });
    wanted.sort_by_key(|p| key(p));
    wanted.dedup_by_key(|p| key(p));
    if wanted.is_empty() {
        return;
    }
    let generation = GENERATION.get();
    SIGNING.set(true);
    std::thread::spawn(move || {
        for chunk in wanted.chunks(BATCH) {
            let found: Vec<_> = chunk
                .iter()
                .filter_map(|path| {
                    let before = stamp(path);
                    let publisher = autoruns::sign::signer(path);
                    (before == stamp(path)).then(|| (key(path), (before, publisher)))
                })
                .collect();
            let _ = slint::invoke_from_event_loop(move || {
                if generation != GENERATION.get() {
                    return;
                }
                SIGNERS.with_borrow_mut(|s| {
                    for (path, signer) in found {
                        // Перевірка за кліком могла вже дати свіжішу відповідь.
                        s.entry(path).or_insert(signer);
                    }
                });
                crate::ui::refresh();
            });
        }
        let _ = slint::invoke_from_event_loop(|| {
            SIGNING.set(false);
            // A list read while this ran may have brought new files.
            sign_missing();
        });
    });
}

/// What the row says about the signature, and the signer's name when there is one.
fn signature<'a>(entry: &Entry, signers: &'a Signers) -> (i32, &'a str) {
    if !entry.exists {
        return (SIGN_MISSING, "");
    }
    match signers.get(&key(&entry.image)) {
        None => (SIGN_CHECKING, ""),
        Some((_, Some(name))) => (SIGN_SIGNED, name.as_str()),
        Some((_, None)) => (SIGN_UNSIGNED, ""),
    }
}

/// "Open folder" in a row's menu: Explorer with the file selected, or its folder when the file is
/// gone.
pub fn open_folder(id: i32) {
    let Some(entry) = ENTRIES.with(|e| e.borrow().get(id.max(0) as usize).cloned()) else { return };
    match reveal_of(&entry.image) {
        Some(Reveal::File(file)) => system::reveal(&file),
        Some(Reveal::Folder(dir)) => system::open(&dir),
        None => false,
    };
}

/// "Copy path" in a row's menu: the path the row shows.
pub fn copy_path(id: i32) {
    let Some(entry) = ENTRIES.with(|e| e.borrow().get(id.max(0) as usize).cloned()) else { return };
    let owner = crate::ui::window().as_ref().and_then(crate::ui::hwnd);
    if !owner.is_some_and(|hwnd| opti_win::clipboard::set_text(hwnd, shown_path(&entry))) {
        STATUS.with(|s| *s.borrow_mut() = i18n::t("autoruns.err.clipboard"));
        crate::ui::refresh();
    }
}

/// The file a row shows, or the command when the entry names no file.
fn shown_path(entry: &Entry) -> &str {
    if entry.image.is_empty() {
        &entry.command
    } else {
        &entry.image
    }
}

/// What "Open folder" of a row's menu shows.
#[derive(Debug, PartialEq)]
enum Reveal {
    /// The file, selected in its folder.
    File(String),
    /// The folder of a file that is gone.
    Folder(String),
}

/// `None` — the entry names no folder on disk (a class id, a folder that is gone): the menu item
/// is greyed out.
fn reveal_of(image: &str) -> Option<Reveal> {
    let path = std::path::Path::new(image);
    if !path.is_absolute() {
        return None;
    }
    if path.is_file() {
        return Some(Reveal::File(image.to_string()));
    }
    path.parent().filter(|dir| dir.is_dir()).map(|dir| Reveal::Folder(dir.to_string_lossy().into_owned()))
}

/// The row is left out: Microsoft's own entries unless asked for, and even then Microsoft's tasks
/// that do not start at sign-in or with Windows (maintenance, not startup). An entry whose
/// signature is still being checked stays.
fn hidden(entry: &Entry, sign: i32, publisher: &str, show_microsoft: bool) -> bool {
    if sign != SIGN_SIGNED || !is_microsoft(publisher) {
        return false;
    }
    !show_microsoft || matches!(entry.place, Place::Task { at_start: false, .. })
}

/// Its publisher is known now, and the row goes for good, whatever is shown (see [`hidden`]).
fn leaves_the_list(entry: &Entry, publisher: Option<&str>) -> bool {
    publisher.is_some_and(|p| hidden(entry, SIGN_SIGNED, p, true))
}

fn letter(name: &str) -> String {
    name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into())
}

pub fn fill(ui: &MainWindow) {
    let g = ui.global::<Startup>();
    let query = g.get_query().to_string();
    let category = Category::from_id(&g.get_category());
    let show_microsoft = g.get_show_microsoft();
    let (mut total, mut unsigned, mut disabled, mut checking) = (0, 0, 0, 0);
    let rows: Vec<ExtRow> = ENTRIES.with(|entries| {
        SIGNERS.with(|signers| {
            let (entries, signers) = (entries.borrow(), signers.borrow());
            let mut rows = Vec::new();
            for (i, entry) in entries.iter().enumerate() {
                let (sign, publisher) = signature(entry, &signers);
                if sign == SIGN_CHECKING {
                    checking += 1;
                }
                if hidden(entry, sign, publisher, show_microsoft) {
                    continue;
                }
                total += 1;
                unsigned += i32::from(sign == SIGN_UNSIGNED);
                disabled += i32::from(!entry.enabled);
                if category.is_some_and(|c| c != entry.category) {
                    continue;
                }
                let fields = [entry.name.as_str(), entry.image.as_str(), entry.command.as_str(), publisher];
                if !listview::matches(&query, &fields) {
                    continue;
                }
                rows.push(ExtRow {
                    id: i as i32,
                    letter: letter(&entry.name).into(),
                    name: entry.name.clone().into(),
                    publisher: publisher.into(),
                    sign,
                    path: shown_path(entry).into(),
                    // Without touching the disk on every refresh: a folder that is gone greys
                    // nothing out, the click just opens nothing.
                    can_open: std::path::Path::new(&entry.image).is_absolute(),
                    place: format!("{} · {}", i18n::t(entry.category.key()), entry.location).into(),
                    enabled: entry.enabled,
                    shown_only: entry.place == Place::Shown,
                    locked: entry.locked(),
                });
            }
            rows
        })
    });
    let searching = !query.trim().is_empty();
    let loading = LOADING.get();
    g.set_not_found(
        if searching && rows.is_empty() && !loading { crate::appspage::not_found(&query) } else { String::new() }
            .into(),
    );
    g.set_ext_loading(loading && ENTRIES.with(|e| e.borrow().is_empty()));
    g.set_ext_total(total);
    g.set_ext_unsigned(unsigned);
    g.set_ext_disabled(disabled);
    g.set_ext_checking(checking);
    g.set_ext_busy(BUSY.get() || loading);
    g.set_status(STATUS.with(|s| s.borrow().clone()).into());
    ROWS.with(|m| bind(m, rows, || g.get_ext_rows(), |v| g.set_ext_rows(v)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(image: &str, exists: bool) -> Entry {
        Entry {
            category: Category::Logon,
            name: "x".into(),
            location: String::new(),
            command: image.into(),
            image: image.into(),
            exists,
            enabled: true,
            place: Place::Shown,
        }
    }

    #[test]
    fn replacement_at_the_same_path_invalidates_the_publisher() {
        let dir = crate::tweakstate::tests::TempDir::new("publisher");
        let file = dir.0.join("a.exe");
        let path = file.to_string_lossy();
        std::fs::write(&file, b"old").expect("запис");
        let first = stamp(&path).expect("метадані");
        let mut signers = HashMap::from([(key(&path), (Some(first), Some("Old".into())))]);
        std::fs::write(&file, b"replacement").expect("заміна");
        retain_current(&mut signers, &HashMap::from([(key(&path), stamp(&path).expect("метадані"))]));
        assert_eq!(signature(&entry(&path, true), &signers), (SIGN_CHECKING, ""));
    }

    #[test]
    fn a_row_says_checking_signed_unsigned_or_missing() {
        let mut signers = HashMap::new();
        signers.insert(r"c:\a.exe".to_string(), (None, Some("Microsoft Windows".to_string())));
        signers.insert(r"c:\b.exe".to_string(), (None, None));
        assert_eq!(signature(&entry(r"C:\A.exe", true), &signers), (SIGN_SIGNED, "Microsoft Windows"));
        assert_eq!(signature(&entry(r"C:\b.exe", true), &signers), (SIGN_UNSIGNED, ""));
        assert_eq!(signature(&entry(r"C:\c.exe", true), &signers), (SIGN_CHECKING, ""));
        // A missing file is never "checking": there is nothing to check.
        assert_eq!(signature(&entry(r"C:\c.exe", false), &signers), (SIGN_MISSING, ""));
    }

    #[test]
    fn open_folder_selects_the_file_or_opens_what_is_left() {
        let dir = std::env::temp_dir().join(format!("opti-reveal-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let file = dir.join("app.exe");
        std::fs::write(&file, b"x").expect("file");
        let (file, dir_text) = (file.to_string_lossy().into_owned(), dir.to_string_lossy().into_owned());
        assert_eq!(reveal_of(&file), Some(Reveal::File(file.clone())));
        // The file is gone, its folder is there.
        let gone = dir.join("gone.exe").to_string_lossy().into_owned();
        assert_eq!(reveal_of(&gone), Some(Reveal::Folder(dir_text)));
        // No folder on disk, or no file named at all (a class id, say).
        assert_eq!(reveal_of(r"Z:\no\such\folder\x.exe"), None);
        assert_eq!(reveal_of(""), None);
        assert_eq!(reveal_of("{89B4C1CD-B018}"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn microsofts_tasks_show_only_when_they_start_with_windows() {
        let task = |at_start| Entry {
            category: Category::Tasks,
            place: Place::Task { path: r"\Microsoft\x".into(), at_start },
            ..entry(r"C:\x.exe", true)
        };
        let ms = "Microsoft Windows";
        // "Microsoft entries" off: none of Microsoft's.
        assert!(hidden(&task(true), SIGN_SIGNED, ms, false));
        // On: those that start at sign-in or boot, not the maintenance ones.
        assert!(!hidden(&task(true), SIGN_SIGNED, ms, true));
        assert!(hidden(&task(false), SIGN_SIGNED, ms, true));
        // Anyone else's task shows whatever starts it; so does one still being checked.
        assert!(!hidden(&task(false), SIGN_SIGNED, "Valve Corp.", false));
        assert!(!hidden(&task(false), SIGN_CHECKING, "", true));
        // Other Microsoft entries are not about triggers.
        assert!(!hidden(&entry(r"C:\x.exe", true), SIGN_SIGNED, ms, true));
    }

    /// Turned off while its signature was being checked, such a task would leave the list at once,
    /// and there would be no way to turn it back on.
    #[test]
    fn a_task_that_leaves_the_list_is_not_turned_off() {
        let task = |at_start| Entry {
            category: Category::Tasks,
            place: Place::Task { path: r"\Microsoft\x".into(), at_start },
            ..entry(r"C:\x.exe", true)
        };
        assert!(leaves_the_list(&task(false), Some("Microsoft Windows")));
        assert!(!leaves_the_list(&task(true), Some("Microsoft Windows")));
        assert!(!leaves_the_list(&task(false), Some("Valve Corp.")));
        assert!(!leaves_the_list(&task(false), None));
    }

    #[test]
    fn the_letter_skips_braces_of_class_ids() {
        assert_eq!(letter("{89B4C1CD-B018}"), "8");
        assert_eq!(letter("steam"), "S");
        assert_eq!(letter("@@"), "?");
    }

    #[test]
    fn every_result_has_its_line() {
        assert_eq!(message(Done::Changed, false), "");
        assert_eq!(message(Done::Changed, true), i18n::t("autoruns.restore_done"));
        assert_eq!(message(Done::NoRestorePoint, true), i18n::t("autoruns.err.restore"));
        assert_eq!(message(Done::Code(ERROR_ALREADY_EXISTS), false), i18n::t("autoruns.err.exists"));
        assert_eq!(message(Done::Code(ERROR_FILE_NOT_FOUND), false), i18n::t("autoruns.err.gone"));
        assert_eq!(message(Done::Code(ERROR_ACCESS_DENIED), false), i18n::t("autoruns.err.protected"));
        assert_eq!(message(Done::Code(1), false), i18n::t("startup.err.other"));
        assert_eq!(message(Done::Failed, true), i18n::t("startup.err.other"));
        // Every risk has its text in the dictionary.
        for risk in ["boot", "security", "network", "programs", "windows"] {
            let key = format!("autoruns.risk.{risk}");
            assert_ne!(i18n::t(&key), key);
        }
    }
}
