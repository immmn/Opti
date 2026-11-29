//! The "Advanced" tab of "Startup": everything that starts with Windows or plugs into it, as in
//! Autoruns. The list is read in the background each time the tab opens; signatures are checked
//! in the background too, once per file for the whole session, and rows update as they arrive.

use crate::models::bind;
use crate::{ExtRow, MainWindow, Startup};
use opti_core::autoruns::is_microsoft;
use opti_core::{i18n, listview};
use opti_win::autoruns::{self, Category, Entry, Place};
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

thread_local! {
    static ENTRIES: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
    static LOADING: Cell<bool> = const { Cell::new(false) };
    /// The signer of every checked file (path in lower case); `None` — no valid signature. A file
    /// that is not here yet is being checked.
    static SIGNERS: RefCell<HashMap<String, Option<String>>> = RefCell::new(HashMap::new());
    static SIGNING: Cell<bool> = const { Cell::new(false) };
    static ROWS: Rc<VecModel<ExtRow>> = Rc::new(VecModel::default());
}

/// The tab is shown: a fresh list in the background.
pub fn open() {
    if LOADING.get() {
        return;
    }
    LOADING.set(true);
    crate::ui::refresh();
    std::thread::spawn(|| {
        let entries = autoruns::list();
        let _ = slint::invoke_from_event_loop(move || {
            ENTRIES.with(|e| *e.borrow_mut() = entries);
            LOADING.set(false);
            sign_missing();
            crate::ui::refresh();
        });
    });
}

fn key(path: &str) -> String {
    path.to_lowercase()
}

/// Checks the files no one checked yet, in one background thread at a time.
fn sign_missing() {
    if SIGNING.get() {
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
    SIGNING.set(true);
    std::thread::spawn(move || {
        for chunk in wanted.chunks(BATCH) {
            let found: Vec<(String, Option<String>)> =
                chunk.iter().map(|path| (key(path), autoruns::sign::signer(path))).collect();
            let _ = slint::invoke_from_event_loop(move || {
                SIGNERS.with(|s| s.borrow_mut().extend(found));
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
fn signature<'a>(entry: &Entry, signers: &'a HashMap<String, Option<String>>) -> (i32, &'a str) {
    if !entry.exists {
        return (SIGN_MISSING, "");
    }
    match signers.get(&key(&entry.image)) {
        None => (SIGN_CHECKING, ""),
        Some(Some(name)) => (SIGN_SIGNED, name.as_str()),
        Some(None) => (SIGN_UNSIGNED, ""),
    }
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
                // Microsoft's own entries are hidden unless asked for; unchecked ones stay.
                if sign == SIGN_SIGNED && is_microsoft(publisher) && !show_microsoft {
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
                    path: if entry.image.is_empty() { entry.command.clone() } else { entry.image.clone() }.into(),
                    place: format!("{} · {}", i18n::t(entry.category.key()), entry.location).into(),
                    enabled: entry.enabled,
                    shown_only: entry.place == Place::Shown,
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
    fn a_row_says_checking_signed_unsigned_or_missing() {
        let mut signers = HashMap::new();
        signers.insert(r"c:\a.exe".to_string(), Some("Microsoft Windows".to_string()));
        signers.insert(r"c:\b.exe".to_string(), None);
        assert_eq!(signature(&entry(r"C:\A.exe", true), &signers), (SIGN_SIGNED, "Microsoft Windows"));
        assert_eq!(signature(&entry(r"C:\b.exe", true), &signers), (SIGN_UNSIGNED, ""));
        assert_eq!(signature(&entry(r"C:\c.exe", true), &signers), (SIGN_CHECKING, ""));
        // A missing file is never "checking": there is nothing to check.
        assert_eq!(signature(&entry(r"C:\c.exe", false), &signers), (SIGN_MISSING, ""));
    }

    #[test]
    fn the_letter_skips_braces_of_class_ids() {
        assert_eq!(letter("{89B4C1CD-B018}"), "8");
        assert_eq!(letter("steam"), "S");
        assert_eq!(letter("@@"), "?");
    }
}
