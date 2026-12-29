//! Сторінка «Очищення»: сканування й очищення у фоновому потоці, показ у вікні.
//!
//! `OPTI_CLEAN_ROOT=<тека>` — режим перевірки: усі системні теки переносяться всередину
//! цієї теки, а кошик (його чистить Windows, а не Opti) вимкнено. Так очищення можна
//! перевіряти вживу, не ризикуючи справжніми файлами.

use crate::models::bind;
use crate::{adminops, state, Clean, CleanRow, MainWindow};
use opti_core::clean::{self, Category, Cleaned, Env, Found, Kind, CATEGORIES};
use opti_core::i18n;
use opti_core::system::format::{bytes, bytes_in, count};
use opti_core::system::Drive;
use opti_win::{info, metrics, system};
use slint::{ComponentHandle, VecModel};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

/// Повторно сканувати при відкритті сторінки, якщо минуло більше.
const RESCAN_AFTER: Duration = Duration::from_secs(120);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Scanning,
    Ready,
    Cleaning,
    Done,
}

struct Entry {
    cat: &'static Category,
    found: Option<Found>,
    /// Скільки з `found` лежить на системному диску — для прогнозу вільного місця на ньому.
    on_system: u64,
    phase: Phase,
    cleaned: Option<Cleaned>,
    /// Cleaned by the helper with administrator rights: what it skipped was in use, not locked.
    elevated: bool,
}

#[derive(Default)]
struct Page {
    entries: Vec<Entry>,
    custom_temp: Option<PathBuf>,
    /// Номер останнього сканування: результати застарілого відкидаються.
    generation: u64,
    scanned_at: Option<Instant>,
    busy: bool,
    progress: f32,
    /// What the last cleaning freed; its text is made when shown, in the language of that moment.
    result: Option<Cleaned>,
    /// Системний диск, як його прочитано востаннє (див. [`load_drive`]).
    drive: Option<Drive>,
    /// Номер останнього читання диска: старіша відповідь не затирає новішу.
    drive_read: u64,
}

impl Page {
    fn scanning(&self) -> bool {
        self.entries.iter().any(|e| e.phase == Phase::Scanning)
    }

    /// Починає сканування й дає його номер; `None` — сторінка вже сканує чи очищає.
    fn begin_scan(&mut self) -> Option<u64> {
        if self.busy || self.scanning() {
            return None;
        }
        self.generation += 1;
        self.entries = CATEGORIES
            .iter()
            .map(|cat| Entry { cat, found: None, on_system: 0, phase: Phase::Scanning, cleaned: None, elevated: false })
            .collect();
        self.scanned_at = Some(Instant::now());
        Some(self.generation)
    }

    /// Потік сканування закінчився. `true` — раніше, ніж пройшов усі категорії: решта лишається
    /// без розміру, а наступне відкриття сторінки сканує знову.
    fn end_scan(&mut self, generation: u64) -> bool {
        if self.generation != generation || !self.scanning() {
            return false;
        }
        self.entries.iter_mut().filter(|e| e.phase == Phase::Scanning).for_each(|e| e.phase = Phase::Ready);
        self.scanned_at = None;
        true
    }

    /// Починає читання диска й дає його номер.
    fn begin_drive_read(&mut self) -> u64 {
        self.drive_read += 1;
        self.drive_read
    }

    /// Прочитаний диск; `false` — відповідь застаріла, бо після неї питали ще раз.
    fn set_drive(&mut self, read: u64, drive: Option<Drive>) -> bool {
        let newest = self.drive_read == read;
        if newest {
            self.drive = drive;
        }
        newest
    }
}

/// Живе, поки працює потік сканування: сторінка не має чекати на потік, якого вже немає.
struct Scan(u64);

impl Drop for Scan {
    fn drop(&mut self) {
        let generation = self.0;
        let _ = slint::invoke_from_event_loop(move || {
            if with_page(|p| p.end_scan(generation)) {
                crate::ui::refresh();
            }
        });
    }
}

thread_local! {
    static PAGE: RefCell<Page> = RefCell::new(Page::default());
    static ROWS: Rc<VecModel<CleanRow>> = Rc::new(VecModel::default());
}

fn sandbox_root() -> Option<PathBuf> {
    std::env::var_os("OPTI_CLEAN_ROOT").map(PathBuf::from)
}

fn env() -> Env {
    match sandbox_root() {
        Some(root) => Env::sandbox(&root),
        None => Env::from_system(info::steam_path()),
    }
}

/// Кошик недоступний у режимі перевірки.
fn disabled(cat: &Category) -> bool {
    cat.kind == Kind::RecycleBin && sandbox_root().is_some()
}

fn is_selected(cat: &Category) -> bool {
    if disabled(cat) {
        return false;
    }
    match &state::app().settings().clean_selected {
        Some(keys) => keys.iter().any(|k| k == cat.key),
        None => cat.default_on,
    }
}

fn selected_keys() -> Vec<String> {
    CATEGORIES.iter().filter(|c| is_selected(c)).map(|c| c.key.to_string()).collect()
}

fn scan_one(cat: &Category, env: &Env) -> Found {
    match cat.kind {
        Kind::RecycleBin if sandbox_root().is_some() => Found::default(),
        Kind::RecycleBin => Found { bytes: info::recycle_bin_bytes(), ..Found::default() },
        Kind::Files => clean::scan(cat, env, SystemTime::now()),
    }
}

fn system_bytes(cat: &Category, env: &Env, found: Found) -> u64 {
    match cat.kind {
        Kind::RecycleBin if sandbox_root().is_some() => 0,
        Kind::RecycleBin => info::recycle_bin_bytes_at(&env.system_root.to_string_lossy()),
        Kind::Files if clean::on_system_drive(cat, env) => found.bytes,
        Kind::Files => 0,
    }
}

fn with_page<R>(f: impl FnOnce(&mut Page) -> R) -> R {
    PAGE.with(|p| f(&mut p.borrow_mut()))
}

/// Викликається при відкритті сторінки.
pub fn open() {
    let stale = with_page(|p| !p.busy && p.scanned_at.is_none_or(|t| t.elapsed() > RESCAN_AFTER));
    if stale {
        rescan();
    } else {
        load_drive();
    }
}

fn system_drive() -> Option<Drive> {
    metrics::fixed_drives().into_iter().find(|d| d.system)
}

/// Читає системний диск у фоні: диск, що саме прокидається, відповідає кілька секунд.
fn load_drive() {
    let read = with_page(Page::begin_drive_read);
    std::thread::spawn(move || {
        let drive = system_drive();
        let _ = slint::invoke_from_event_loop(move || {
            if with_page(|p| p.set_drive(read, drive)) {
                crate::ui::refresh();
            }
        });
    });
}

pub fn rescan() {
    let Some(generation) = with_page(Page::begin_scan) else { return };
    load_drive();
    crate::ui::refresh();
    std::thread::spawn(move || {
        let _scan = Scan(generation);
        let env = env();
        let custom_temp = (env.temp != env.local.join("Temp")).then(|| env.temp.clone());
        let _ = slint::invoke_from_event_loop(move || {
            with_page(|p| {
                if p.generation == generation {
                    p.custom_temp = custom_temp;
                }
            })
        });
        for (index, cat) in CATEGORIES.iter().enumerate() {
            let found = scan_one(cat, &env);
            let on_system = system_bytes(cat, &env, found);
            let _ = slint::invoke_from_event_loop(move || {
                with_page(|p| {
                    if p.generation == generation {
                        if let Some(e) = p.entries.get_mut(index) {
                            e.found = Some(found);
                            e.on_system = on_system;
                            e.phase = Phase::Ready;
                        }
                    }
                });
                crate::ui::refresh();
            });
        }
    });
}

pub fn toggle(key: &str) {
    if with_page(|p| p.busy) {
        return;
    }
    let Some(cat) = clean::category(key) else { return };
    if disabled(cat) {
        return;
    }
    let mut keys = selected_keys();
    if let Some(pos) = keys.iter().position(|k| k == key) {
        keys.remove(pos);
    } else {
        keys.push(key.to_string());
    }
    state::app().update_settings(|s| s.clean_selected = Some(keys));
    with_page(|p| p.result = None);
    crate::ui::refresh();
}

pub fn select_all(on: bool) {
    if with_page(|p| p.busy) {
        return;
    }
    let keys =
        if on { CATEGORIES.iter().filter(|c| !disabled(c)).map(|c| c.key.to_string()).collect() } else { Vec::new() };
    state::app().update_settings(|s| s.clean_selected = Some(keys));
    with_page(|p| p.result = None);
    crate::ui::refresh();
}

pub fn start_clean() {
    let keys = selected_keys();
    let ready = with_page(|p| {
        if p.busy || keys.is_empty() || p.scanning() {
            return false;
        }
        p.busy = true;
        p.progress = 0.0;
        p.result = None;
        true
    });
    if !ready {
        return;
    }
    state::log(&format!("clean: start {keys:?} sandbox={}", sandbox_root().is_some()));
    crate::ui::refresh();
    // Without rights the categories with a lock go to the helper, with one UAC prompt for all of
    // them, after the rest. In the sandbox (`OPTI_CLEAN_ROOT`) everything stays here.
    let elevate = !system::is_admin() && sandbox_root().is_none();
    std::thread::spawn(move || {
        let env = env();
        type Picked = Vec<(usize, &'static Category)>;
        let (locked, chosen): (Picked, Picked) = CATEGORIES
            .iter()
            .enumerate()
            .filter(|(_, c)| keys.iter().any(|k| k == c.key))
            .partition(|(_, c)| elevate && c.admin && c.kind == Kind::Files);
        let total = (chosen.len() + locked.len()).max(1);
        let mut sum = Cleaned::default();
        for (step, (index, cat)) in chosen.iter().copied().enumerate() {
            let _ = slint::invoke_from_event_loop(move || {
                with_page(|p| p.entries[index].phase = Phase::Cleaning);
                crate::ui::refresh();
            });
            let result = match cat.kind {
                Kind::RecycleBin => {
                    let before = info::recycle_bin_bytes();
                    if info::empty_recycle_bin() {
                        Cleaned { freed: before, deleted: 0, skipped: 0 }
                    } else {
                        Cleaned { freed: 0, deleted: 0, skipped: 1 }
                    }
                }
                Kind::Files => opti_win::fsdelete::clean_category(cat, &env, SystemTime::now()),
            };
            sum += result;
            show_done(index, result, false, (step + 1) as f32 / total as f32);
        }
        if !locked.is_empty() {
            let indexes: Vec<usize> = locked.iter().map(|(index, _)| *index).collect();
            let _ = slint::invoke_from_event_loop(move || {
                with_page(|p| indexes.iter().for_each(|&i| p.entries[i].phase = Phase::Cleaning));
                crate::ui::refresh();
            });
            let keys = locked.iter().map(|(_, cat)| cat.key.to_string()).collect();
            let outcome = adminops::run(adminops::Task::Clean(keys));
            if outcome.cancelled || outcome.failed {
                state::log(&format!("clean: helper cancelled={} failed={}", outcome.cancelled, outcome.failed));
            }
            for (step, (index, cat)) in locked.iter().copied().enumerate() {
                let by_helper = outcome.cleaned.iter().find(|(key, _)| key == cat.key).map(|(_, c)| c);
                // No answer for it (UAC refused, helper failed) — partly here, as without the helper.
                let (result, elevated) = match by_helper {
                    Some(c) => (Cleaned { freed: c.freed, deleted: c.deleted, skipped: c.skipped }, true),
                    None => (opti_win::fsdelete::clean_category(cat, &env, SystemTime::now()), false),
                };
                sum += result;
                show_done(index, result, elevated, (chosen.len() + step + 1) as f32 / total as f32);
            }
        }
        state::log(&format!("clean: done {sum:?}"));
        let _ = slint::invoke_from_event_loop(move || {
            with_page(|p| {
                p.busy = false;
                p.result = Some(sum);
            });
            crate::home::mark_stale();
            crate::ui::refresh();
        });
    });
}

/// The line after a cleaning in `lang`: (the text, whether it went well).
fn result_in(lang: &str, sum: &Cleaned) -> (String, bool) {
    let size = bytes_in(sum.freed, lang);
    let text = if sum.skipped > 0 {
        i18n::tl(lang, "clean.result_skipped").replace("{size}", &size).replace("{n}", &count(sum.skipped))
    } else {
        i18n::tl(lang, "clean.result").replace("{size}", &size)
    };
    (text, sum.skipped == 0 || sum.freed > 0)
}

fn remaining(found: Found, result: Cleaned) -> Found {
    Found {
        bytes: found.bytes.saturating_sub(result.freed),
        files: found.files.saturating_sub(result.deleted),
        ..found
    }
}

/// A category finished: its row says what was freed (from any thread).
fn show_done(index: usize, result: Cleaned, elevated: bool, progress: f32) {
    // Разом із новим вільним місцем: прогноз рахується від нього й від того, що ще лишилось.
    let drive = system_drive();
    let _ = slint::invoke_from_event_loop(move || {
        with_page(|p| {
            let e = &mut p.entries[index];
            e.phase = Phase::Done;
            e.cleaned = Some(result);
            e.elevated = elevated;
            let left = remaining(e.found.unwrap_or_default(), result);
            e.on_system = e.on_system.min(left.bytes);
            e.found = Some(left);
            p.progress = progress;
            let read = p.begin_drive_read();
            p.set_drive(read, drive);
        });
        crate::ui::refresh();
    });
}

fn note(e: &Entry, admin: bool) -> String {
    match (e.phase, e.cleaned) {
        // Порожня категорія — без «Звільнено 0 Б»: показуємо звичайний опис.
        (Phase::Done, Some(c)) if c.freed > 0 || c.skipped > 0 => {
            let size = bytes(c.freed);
            if c.skipped > 0 && e.cat.admin && !admin && !e.elevated {
                i18n::tv("clean.admin_skipped", &[("size", &size)])
            } else if c.skipped > 0 {
                i18n::tv("clean.freed_skipped", &[("size", &size), ("n", &c.skipped.to_string())])
            } else {
                i18n::tv("clean.freed", &[("size", &size)])
            }
        }
        _ if disabled(e.cat) => i18n::t("clean.sandbox"),
        // Під замком без прав це звичайна річ: замок уже все пояснює.
        _ if !(e.cat.admin && !admin) => match e.found.map_or(0, |f| f.unreadable) {
            0 => String::new(),
            n => i18n::tv("clean.unreadable", &[("n", &count(n))]),
        },
        _ => String::new(),
    }
}

/// Size of a category or of the selection: "—" when empty, "≥ 1.2 GB" when only partly visible.
pub fn size_text(found: u64, partial: bool) -> String {
    match (found, partial) {
        (0, _) => "—".into(),
        (n, true) => format!("≥ {}", bytes(n)),
        (n, false) => bytes(n),
    }
}

pub fn fill(ui: &MainWindow) {
    let g = ui.global::<Clean>();
    let admin = system::is_admin();
    PAGE.with(|p| {
        let p = p.borrow();
        let largest = p.entries.iter().filter_map(|e| e.found.map(|f| f.bytes)).max().unwrap_or(0).max(1);
        // Without rights a category with a lock cannot be read fully: its size is a lower bound.
        let locked = |e: &Entry| e.cat.admin && !admin && sandbox_root().is_none();
        let partial = |e: &Entry| locked(e) || e.found.is_some_and(|f| f.unreadable > 0);
        let rows: Vec<CleanRow> = p
            .entries
            .iter()
            .map(|e| {
                let found = e.found.unwrap_or_default();
                CleanRow {
                    key: e.cat.key.into(),
                    name: i18n::t(&e.cat.name_key()).into(),
                    desc: match (e.cat.key, &p.custom_temp) {
                        ("temp", Some(path)) => i18n::t(&e.cat.desc_key()).replace("%TEMP%", &path.to_string_lossy()),
                        _ => i18n::t(&e.cat.desc_key()),
                    }
                    .into(),
                    size: size_text(found.bytes, partial(e)).into(),
                    ratio: found.bytes as f32 / largest as f32,
                    checked: is_selected(e.cat),
                    admin: e.cat.admin && !admin,
                    state: match e.phase {
                        Phase::Scanning => 0,
                        Phase::Ready => 1,
                        Phase::Cleaning => 2,
                        Phase::Done => 3,
                    },
                    note: note(e, admin).into(),
                    disabled: disabled(e.cat),
                }
            })
            .collect();
        ROWS.with(|m| bind(m, rows, || g.get_rows(), |v| g.set_rows(v)));

        let chosen: Vec<&Entry> = p.entries.iter().filter(|e| is_selected(e.cat)).collect();
        let selected_bytes: u64 = chosen.iter().filter_map(|e| e.found.map(|f| f.bytes)).sum();
        let selected_files: u64 = chosen.iter().filter_map(|e| e.found.map(|f| f.files)).sum();
        let scanning = p.scanning();
        g.set_total_bytes(selected_bytes as f32);
        let hidden = chosen.iter().any(|e| partial(e));
        g.set_total_partial(hidden);
        g.set_total(size_text(selected_bytes, hidden).into());
        g.set_total_sub(
            if chosen.is_empty() {
                i18n::t("clean.nothing")
            } else {
                i18n::tv("clean.files", &[("files", &count(selected_files)), ("count", &chosen.len().to_string())])
            }
            .into(),
        );
        g.set_scanning(scanning);
        g.set_busy(p.busy);
        // A category with a lock may hold more than is visible without rights.
        let worth = selected_bytes > 0 || chosen.iter().any(|e| locked(e));
        g.set_can_clean(!p.busy && !scanning && !chosen.is_empty() && worth);
        g.set_progress(p.progress);
        let (result, ok) = p.result.as_ref().map(|sum| result_in(i18n::language(), sum)).unwrap_or_default();
        g.set_result(result.into());
        g.set_result_ok(ok);
        g.set_admin(admin);

        if let Some(d) = &p.drive {
            let after = (d.free + chosen.iter().map(|e| e.on_system).sum::<u64>()).min(d.total);
            g.set_drive_name(i18n::tv("home.disk", &[("letter", &d.letter.to_string())]).into());
            g.set_drive_free(
                i18n::tv("home.disk.free", &[("free", &bytes(d.free)), ("total", &bytes(d.total))]).into(),
            );
            g.set_drive_used((d.used() as f64 / d.total as f64) as f32);
            g.set_drive_used_after(((d.total - after) as f64 / d.total as f64) as f32);
            g.set_drive_after(i18n::tv("clean.after", &[("free", &bytes(after))]).into());
        }
        if let Some((used, after)) = screenshot_drive() {
            g.set_drive_used(used);
            g.set_drive_used_after(after);
        }
    });
}

/// Screenshots only (`--screenshot` with `OPTI_SCREENSHOT_CLEAN_DRIVE=<used>,<after>`, shares 0..1):
/// the drive meter shows these values, so the "will be freed" dots and the meter ends can be checked.
fn screenshot_drive() -> Option<(f32, f32)> {
    if !std::env::args().any(|a| a == "--screenshot") {
        return None;
    }
    let value = std::env::var("OPTI_SCREENSHOT_CLEAN_DRIVE").ok()?;
    let (used, after) = value.split_once(',')?;
    Some((used.trim().parse().ok()?, after.trim().parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_cleanup_keeps_the_locked_file_in_the_total() {
        let before = Found { bytes: 30, files: 2, unreadable: 1 };
        let result = Cleaned { freed: 20, deleted: 1, skipped: 1 };
        let left = remaining(before, result);
        assert_eq!(left, Found { bytes: 10, files: 1, unreadable: 1 });
        assert_eq!(remaining(left, result), Found { unreadable: 1, ..Found::default() });
    }

    #[test]
    fn a_second_scan_waits_for_the_first_to_end() {
        let mut page = Page::default();
        let first = page.begin_scan().expect("перше сканування");
        assert_eq!(page.begin_scan(), None);
        page.entries.iter_mut().for_each(|e| e.phase = Phase::Ready);
        assert!(!page.end_scan(first), "усе пройдено — показувати нічого нового");
        assert!(page.scanned_at.is_some());

        // Потік обірвався посередині: сторінка знову вільна, а застарілий кінець нічого не міняє.
        let second = page.begin_scan().expect("після кінця — знову можна");
        assert!(!page.end_scan(first));
        assert_eq!(page.begin_scan(), None);
        assert!(page.end_scan(second));
        assert!(page.scanned_at.is_none(), "наступне відкриття сканує знову");
        assert!(page.begin_scan().is_some());

        let mut cleaning = Page { busy: true, ..Page::default() };
        assert_eq!(cleaning.begin_scan(), None);
    }

    #[test]
    fn an_older_drive_answer_does_not_replace_a_newer_one() {
        let drive = |free| Some(Drive { letter: 'C', label: String::new(), total: 100, free, system: true });
        let mut page = Page::default();
        let (older, newer) = (page.begin_drive_read(), page.begin_drive_read());
        assert!(page.set_drive(newer, drive(50)));
        assert!(!page.set_drive(older, drive(10)));
        assert_eq!(page.drive.map(|d| d.free), Some(50));
    }

    #[test]
    fn the_result_is_translated_when_shown() {
        let skipped = Cleaned { freed: 2048, deleted: 3, skipped: 2 };
        for lang in i18n::LANGUAGES {
            let size = bytes_in(2048, lang);
            let all = i18n::tl(lang, "clean.result").replace("{size}", &size);
            assert_eq!(result_in(lang, &Cleaned { freed: 2048, deleted: 3, skipped: 0 }), (all, true));
            let some = i18n::tl(lang, "clean.result_skipped").replace("{size}", &size).replace("{n}", "2");
            assert_eq!(result_in(lang, &skipped), (some, true));
        }
        assert_ne!(result_in("uk", &skipped), result_in("en", &skipped));
        // Nothing freed and something skipped did not go well.
        assert!(!result_in("uk", &Cleaned { freed: 0, deleted: 0, skipped: 1 }).1);
    }
}
