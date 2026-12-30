//! Сторінка «Оптимізація»: позначки змін, профілі, застосування однією кнопкою.

use crate::livepc::bench::{self, Lamp};
use crate::models::bind;
use crate::tweakstate::{self, Outcome, TweakState};
use crate::{LiveTweak, MainWindow, TweakRow, Tweaks};
use opti_core::i18n;
use opti_core::tweaks::catalog::{profile, Kind};
use opti_core::tweaks::Env;
use slint::{ComponentHandle, VecModel};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// What the switch against tracking turns off at once, in the order of its list.
const TRACKING: [&str; 8] = ["diagtrack", "ad_id", "tailored", "activity", "recall", "typing", "web_langs", "feedback"];
/// The rest of that list: each of these takes something away that people may miss, so only their own
/// switches change them.
const EXTRA: [&str; 6] =
    ["app_launches", "location", "online_speech", "error_reports", "cloud_clipboard", "account_info"];

const RESCAN_AFTER: Duration = Duration::from_secs(60);

#[derive(Default)]
struct Page {
    env: Option<Env>,
    states: Vec<TweakState>,
    /// Бажаний стан, що відрізняється від поточного: id → увімкнути.
    pending: BTreeMap<&'static str, bool>,
    loading: bool,
    /// The number of the last reading: an older one that ends later shows what is no longer there.
    scan: u64,
    loaded_at: Option<Instant>,
    busy: bool,
    /// The changes are made and the page is being read again; `busy` until then.
    applied: bool,
    /// What the last apply did; its text is made when shown, in the language of that moment.
    result: Option<Outcome>,
    restore_point: bool,
}

impl Page {
    /// Whether Windows will ask for rights to apply the waiting changes of these.
    fn needs_rights(&self, ids: &[&str]) -> bool {
        let mut waiting = ids.iter().filter(|id| self.pending.contains_key(*id)).peekable();
        // Точку відновлення теж створює виконавець з правами, навіть коли самим змінам вони не потрібні.
        let needs = |id: &&&str| opti_core::tweaks::catalog::tweak(id).is_some_and(|t| t.admin);
        let elevated = waiting.peek().is_some() && (self.restore_point || waiting.any(|id| needs(&id)));
        elevated && !self.env.is_some_and(|e| e.admin)
    }

    /// Marks this change to be turned on or off; `on` as it is now takes the mark away.
    fn mark(&mut self, id: &str, on: bool) {
        let Some(s) = self.states.iter().find(|s| s.tweak.id == id) else { return };
        if s.available.is_err() && !s.applied {
            return;
        }
        if s.applied == on {
            self.pending.remove(s.tweak.id);
        } else {
            self.pending.insert(s.tweak.id, on);
        }
        self.result = None;
    }

    /// Of these changes this PC can have: how many there are, how many are on with the marked ones, and
    /// whether any is marked.
    fn group(&self, ids: &[&str]) -> (usize, usize, bool) {
        let own = self.states.iter().filter(|s| ids.contains(&s.tweak.id) && (s.available.is_ok() || s.applied));
        own.fold((0, 0, false), |(all, on, marked), s| {
            let pending = self.pending.get(s.tweak.id);
            (all + 1, on + usize::from(pending.copied().unwrap_or(s.applied)), marked || pending.is_some())
        })
    }

    fn prune_pending(&mut self) {
        self.pending.retain(|id, want| {
            self.states.iter().any(|s| s.tweak.id == *id && s.needs_change(*want) && (!*want || s.available.is_ok()))
        });
    }
}

thread_local! {
    static PAGE: RefCell<Page> = RefCell::new(Page { restore_point: true, ..Page::default() });
    static ROWS: Rc<VecModel<TweakRow>> = Rc::default();
    static TRACK_ROWS: Rc<VecModel<TweakRow>> = Rc::default();
    static EXTRA_ROWS: Rc<VecModel<TweakRow>> = Rc::default();
}

fn with<R>(f: impl FnOnce(&mut Page) -> R) -> R {
    PAGE.with(|p| f(&mut p.borrow_mut()))
}

pub fn open() {
    if with(|p| !p.busy && !p.loading && p.loaded_at.is_none_or(|t| t.elapsed() > RESCAN_AFTER)) {
        reload();
    }
}

fn reload() {
    let no = begin_scan();
    std::thread::spawn(move || {
        let (env, states) = tweakstate::scan();
        let _ = slint::invoke_from_event_loop(move || {
            scanned(no, env, states);
            crate::ui::refresh();
        });
    });
}

/// Reading `no` ended.
fn scanned(no: u64, env: Env, states: Vec<TweakState>) {
    with(|p| {
        if p.scan != no {
            return;
        }
        if p.applied {
            (p.applied, p.busy) = (false, false);
        }
        p.env = Some(env);
        p.states = states;
        p.loading = false;
        p.loaded_at = Some(Instant::now());
        p.prune_pending();
    });
}

/// Starts a reading: its number.
fn begin_scan() -> u64 {
    with(|p| {
        p.loading = true;
        p.scan += 1;
        p.scan
    })
}

pub fn toggle(id: &str, on: bool) {
    with(|p| {
        if p.busy {
            return;
        }
        p.mark(id, on);
    });
    crate::ui::refresh();
}

/// The switch against tracking: all of `TRACKING` at once.
pub fn track(on: bool) {
    with(|p| {
        if !p.busy {
            TRACKING.iter().for_each(|id| p.mark(id, on));
        }
    });
    crate::ui::refresh();
}

/// Профіль позначає зміни; застосовує їх, як завжди, кнопка «Застосувати».
pub fn use_profile(id: &str) {
    let Some(prof) = profile(id) else { return };
    with(|p| {
        if p.busy {
            return;
        }
        let mut targets: Vec<(&str, bool)> = match prof.on {
            Some(ids) => ids.iter().map(|i| (*i, true)).collect(),
            None => p.states.iter().filter(|s| s.recommended).map(|s| (s.tweak.id, true)).collect(),
        };
        targets.extend(prof.off.iter().map(|i| (*i, false)));
        for (tid, want) in targets {
            if let Some(s) =
                p.states.iter().find(|s| s.tweak.id == tid && (s.available.is_ok() || (!want && s.applied)))
            {
                if s.needs_change(want) {
                    p.pending.insert(s.tweak.id, want);
                } else {
                    p.pending.remove(s.tweak.id);
                }
            }
        }
        p.result = None;
    });
    crate::ui::refresh();
}

pub fn reset() {
    with(|p| {
        if !p.busy {
            p.pending.clear();
            p.result = None;
        }
    });
    crate::ui::refresh();
}

pub fn set_restore_point(on: bool) {
    with(|p| p.restore_point = on);
    crate::ui::refresh();
}

pub fn apply() {
    apply_those(|_| true);
}

/// Applies only the chosen changes of these.
pub fn apply_only(ids: &[&str]) {
    apply_those(|id| ids.contains(&id));
}

fn apply_those(fits: impl Fn(&str) -> bool) {
    let Some((changes, restore)) = with(|p| {
        let changes: Vec<_> =
            p.pending.iter().filter(|(id, _)| fits(id)).map(|(id, on)| (id.to_string(), *on)).collect();
        if p.busy || changes.is_empty() {
            return None;
        }
        p.busy = true;
        p.result = None;
        Some((changes, p.restore_point))
    }) else {
        return;
    };
    crate::ui::refresh();
    std::thread::spawn(move || {
        let outcome = tweakstate::apply(changes, restore);
        let _ = slint::invoke_from_event_loop(move || {
            applied(outcome);
            crate::home::mark_stale();
            reload();
            crate::ui::refresh();
        });
    });
}

/// The changes are made. The page still shows what was before them, so the switches wait for the next
/// reading: turning a change off twice would write the Windows default over the user's own value.
fn applied(outcome: Outcome) {
    with(|p| {
        p.applied = true;
        for (id, _) in &outcome.done {
            p.pending.retain(|k, _| k != id);
        }
        p.result = Some(outcome);
    });
}

/// The line under the list in `lang`: (the text, whether all went well).
fn summary_in(lang: &str, o: &Outcome) -> (String, bool) {
    let t = |key: &str| i18n::tl(lang, key);
    if o.cancelled && o.done.is_empty() {
        return (t("tweaks.cancelled"), false);
    }
    let mut text = t("tweaks.done").replace("{n}", &o.done.len().to_string());
    if !o.errors.is_empty() {
        let names: Vec<String> = o
            .errors
            .iter()
            .filter_map(|(id, _)| opti_core::tweaks::catalog::tweak(id).map(|w| t(&w.name_key())))
            .collect();
        text.push_str(&format!(". {}: {}", t("tweaks.failed"), names.join(", ")));
    }
    for (_, error) in &o.errors {
        if let Some((change, rollback)) = error.split_once("; rollback: ") {
            text.push_str(&format!(
                ". {}",
                t("tweaks.rollback_failed").replace("{change}", change).replace("{rollback}", rollback)
            ));
        }
    }
    if o.journal_save_failed {
        text.push_str(&format!(". {}", t("tweaks.journal_save_failed")));
    }
    if o.cancelled {
        text.push_str(&format!(". {}", t("tweaks.cancelled")));
    }
    if o.restore_error.is_some() {
        text.push_str(&format!(". {}", t("tweaks.no_restore")));
    }
    (text, o.errors.is_empty() && !o.cancelled && o.restore_error.is_none())
}

/// Ключ тексту під назвою зміни.
fn note_key(s: &TweakState) -> Option<&'static str> {
    match (&s.available, s.tweak.note) {
        _ if s.has_partial_values() => Some("tweaks.partial_values"),
        _ if s.partial && matches!(s.tweak.kind, Kind::PowerPlan) => Some("tweaks.partial_power"),
        _ if s.partial => Some("tweaks.partial_services"),
        (Err(r), _) => Some(r.key()),
        (Ok(()), n) => n.map(|n| n.key()),
    }
}

/// These changes as short rows for the live Home; the ones this PC cannot have are left out.
pub fn rows_of(ids: &[&str]) -> Vec<LiveTweak> {
    with(|p| {
        let states = ids.iter().filter_map(|id| p.states.iter().find(|s| s.tweak.id == *id));
        states
            .filter(|s| s.available.is_ok() || s.applied)
            .map(|s| LiveTweak {
                id: s.tweak.id.into(),
                title: i18n::t(&s.tweak.name_key()).into(),
                on: p.pending.get(s.tweak.id).copied().unwrap_or(s.applied),
            })
            .collect()
    })
}

/// How many of these changes wait to be applied, and whether Windows will ask for administrator rights.
pub fn pending_of(ids: &[&str]) -> (usize, bool) {
    with(|p| {
        let count = ids.iter().filter(|id| p.pending.contains_key(*id)).count();
        (count, p.needs_rights(ids))
    })
}

/// Whether any of these changes is applied, and the share of the recommended ones that are.
pub fn share(ids: &[&str]) -> (bool, f32) {
    with(|p| {
        let own: Vec<TweakState> = p.states.iter().filter(|s| ids.contains(&s.tweak.id)).cloned().collect();
        let (applied, total) = tweakstate::recommended_progress(&own);
        (own.iter().any(|s| s.applied), if total > 0 { applied as f32 / total as f32 } else { 1.0 })
    })
}

/// These changes in the order of the list: what this PC cannot have is last, recommended ones go first.
fn listed<'a>(states: &'a [TweakState], ids: &[&str]) -> Vec<&'a TweakState> {
    let mut own: Vec<_> = ids.iter().filter_map(|id| states.iter().find(|s| s.tweak.id == *id)).collect();
    own.sort_by_key(|s| (s.available.is_err() && !s.applied, !s.recommended));
    own
}

/// Whether this change is in the list against tracking, not a row of its part.
fn tracks(id: &str) -> bool {
    TRACKING.contains(&id) || EXTRA.contains(&id)
}

/// The same as lamps: those that are applied shine, the marked ones wait. The first one is the switch
/// against tracking.
pub fn lamps(ids: &[&str]) -> Vec<Lamp> {
    with(|p| {
        let (all, _, marked) = p.group(&TRACKING);
        let on = p.states.iter().filter(|s| s.applied && TRACKING.contains(&s.tweak.id)).count();
        let tracking = Lamp { on: if all > 0 { on as f32 / all as f32 } else { 0.0 }, marked };
        let lamp =
            |s: &TweakState| Lamp { on: f32::from(u8::from(s.applied)), marked: p.pending.contains_key(s.tweak.id) };
        let own: Vec<_> = ids.iter().copied().filter(|id| !tracks(id)).collect();
        let first = (own.len() < ids.len()).then_some(tracking);
        first.into_iter().chain(listed(&p.states, &own).into_iter().map(lamp)).collect()
    })
}

/// What the bar below says: the headline, the details, and how good it is (`Tweaks.mood`).
fn status(p: &Page) -> (String, String, i32) {
    if let Some(outcome) = &p.result {
        let (text, ok) = summary_in(i18n::language(), outcome);
        // The first sentence stands above the rest.
        let (head, rest) = text.split_once(". ").unwrap_or((&text, ""));
        return (head.into(), rest.into(), if ok { 1 } else { 2 });
    }
    if p.pending.is_empty() {
        return (i18n::t("tweaks.nothing"), i18n::t("tweaks.no_changes"), 0);
    }
    let rights = p.needs_rights(&p.pending.keys().copied().collect::<Vec<_>>());
    let how = i18n::t(if rights { "tweaks.uac" } else { "tweaks.ready" });
    (format!("{}: {}", i18n::t("tweaks.pending"), p.pending.len()), how, 0)
}

pub fn fill(ui: &MainWindow) {
    let ids = bench::tweaks();
    let g = ui.global::<Tweaks>();
    PAGE.with(|p| {
        let p = p.borrow();
        let admin = p.env.is_some_and(|e| e.admin);
        let row = |s: &TweakState| {
            let t = s.tweak;
            TweakRow {
                id: t.id.into(),
                title: i18n::t(&t.name_key()).into(),
                desc: i18n::t(&t.desc_key()).into(),
                note: note_key(s).map(i18n::t).unwrap_or_default().into(),
                blocked: s.available.is_err() && !s.applied,
                on: p.pending.get(t.id).copied().unwrap_or(s.applied),
                changed: p.pending.contains_key(t.id),
                recommended: s.recommended,
                elevate: t.admin && !admin,
            }
        };
        let rows = |ids: &[&str]| -> Vec<TweakRow> { listed(&p.states, ids).into_iter().map(row).collect() };
        let own: Vec<_> = ids.iter().copied().filter(|id| !tracks(id)).collect();
        ROWS.with(|m| bind(m, rows(&own), || g.get_rows(), |v| g.set_rows(v)));
        TRACK_ROWS.with(|m| bind(m, rows(&TRACKING), || g.get_track_rows(), |v| g.set_track_rows(v)));
        EXTRA_ROWS.with(|m| bind(m, rows(&EXTRA), || g.get_extra_rows(), |v| g.set_extra_rows(v)));
        let (all, on, changed) = p.group(&TRACKING);
        g.set_track_all(if own.len() < ids.len() { all as i32 } else { 0 });
        g.set_track_on(on as i32);
        g.set_track_changed(changed);
        g.set_extra_on(p.group(&EXTRA).1 as i32);

        let (applied, total) = tweakstate::recommended_progress(&p.states);
        let count = [("n", applied.to_string()), ("total", total.to_string())];
        let progress = match applied == total {
            true => i18n::t("tweaks.progress.all"),
            false => i18n::tv("tweaks.progress", &count.each_ref().map(|(k, v)| (*k, v.as_str()))),
        };
        g.set_progress(progress.into());
        g.set_pending(p.pending.len() as i32);
        let (headline, detail, mood) = status(&p);
        g.set_headline(headline.into());
        g.set_detail(detail.into());
        g.set_mood(mood);
        g.set_loading(p.loading && p.states.is_empty());
        g.set_busy(p.busy);
        g.set_restore_point(p.restore_point);
        g.set_sandbox(opti_win::tweaksys::sandbox());
        let (text, ok) = p.result.as_ref().map(|o| summary_in(i18n::language(), o)).unwrap_or_default();
        g.set_result(text.into());
        g.set_result_ok(ok);
    });
    bench::show(ui);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rescan_drops_a_blocked_enable_and_keeps_revert() {
        let mut page = Page::default();
        let t = opti_core::tweaks::catalog::tweak("svc_print").expect("друк");
        page.states.push(TweakState {
            tweak: t,
            partial: false,
            applied: false,
            recommended: false,
            available: Err(opti_core::tweaks::Reason::HasPrinter),
        });
        page.pending.insert(t.id, true);
        page.prune_pending();
        assert!(page.pending.is_empty());
        page.states[0].applied = true;
        page.pending.insert(t.id, false);
        page.prune_pending();
        assert_eq!(page.pending.get(t.id), Some(&false));
    }

    /// Сторінка з однією доступною зміною, що діє частково.
    fn show_partial(id: &str) -> &'static str {
        let tweak = opti_core::tweaks::catalog::tweak(id).expect("є в каталозі");
        with(|p| {
            *p = Page::default();
            p.states.push(TweakState { tweak, applied: true, partial: true, available: Ok(()), recommended: true });
        });
        tweak.id
    }

    fn pending(id: &str) -> Option<bool> {
        with(|p| {
            p.prune_pending();
            p.pending.get(id).copied()
        })
    }

    #[test]
    fn a_tweak_from_an_older_opti_can_be_completed_or_turned_off() {
        for id in ["wu_no_reboot", "ads", "startup_delay"] {
            let id = show_partial(id);
            use_profile("max");
            assert_eq!(pending(id), Some(true), "{id}: профіль доповнює");
            toggle(id, false);
            assert_eq!(pending(id), Some(false), "{id}: вимикання");
            toggle(id, true);
            assert_eq!(pending(id), None, "{id}: лишаємо як є");
            // Після застосування зміна діє вся — позначати нічого.
            use_profile("max");
            with(|p| p.states[0].partial = false);
            assert_eq!(pending(id), None);
        }
    }

    /// Another "turn off" on the old state would find no journal and write the Windows default over
    /// the user's own value.
    #[test]
    fn nothing_changes_between_an_apply_and_the_reading_after_it() {
        let id = show_partial("menu_delay");
        let shown = with(|p| p.states[0].clone());
        let state = |applied| TweakState { applied, partial: false, ..shown.clone() };
        let env = Env { admin: false, battery: false, build: 26_300, hardware: None, commands: false };
        let opened = begin_scan();
        with(|p| {
            p.states = vec![state(true)];
            p.busy = true;
        });
        applied(Outcome { done: vec![(id.into(), false)], ..Outcome::default() });
        let after = begin_scan();
        // A reading begun before the change ends late.
        scanned(opened, env, vec![state(true)]);
        toggle(id, false);
        assert_eq!(pending(id), None);
        scanned(after, env, vec![state(false)]);
        assert_eq!(with(|p| (p.states[0].applied, p.busy, p.loading)), (false, false, false));
        toggle(id, true);
        assert_eq!(pending(id), Some(true));
    }

    #[test]
    fn the_switch_against_tracking_marks_all_it_can_and_leaves_the_extra_ones() {
        let state = |id: &str, applied, available| {
            let tweak = opti_core::tweaks::catalog::tweak(id).expect("in the catalog");
            TweakState { tweak, applied, partial: false, available, recommended: false }
        };
        let missing = Err(opti_core::tweaks::Reason::NewerWindows);
        with(|p| {
            *p = Page::default();
            p.states = vec![
                state("ad_id", true, Ok(())),
                state("typing", false, Ok(())),
                state("recall", false, missing),
                state("location", false, Ok(())),
                state("ads", false, Ok(())),
            ];
        });
        assert_eq!(with(|p| p.group(&TRACKING)), (2, 1, false));
        track(true);
        assert_eq!(with(|p| p.pending.clone()), BTreeMap::from([("typing", true)]));
        assert_eq!(with(|p| p.group(&TRACKING)), (2, 2, true));
        track(false);
        assert_eq!(with(|p| p.pending.clone()), BTreeMap::from([("ad_id", false)]));
        assert_eq!(lamps(&["ads", "ad_id"]), [Lamp { on: 0.5, marked: true }, Lamp { on: 0.0, marked: false }]);
        assert_eq!(lamps(&["ads"]).len(), 1);
    }

    #[test]
    fn a_partly_disabled_service_group_is_only_turned_off() {
        let id = show_partial("svc_rare");
        use_profile("max");
        assert_eq!(pending(id), None);
        toggle(id, false);
        assert_eq!(pending(id), Some(false));
    }

    #[test]
    fn the_note_says_why_a_tweak_is_partial() {
        for (id, key) in [
            ("ads", "tweaks.partial_values"),
            ("svc_rare", "tweaks.partial_services"),
            ("power_plan", "tweaks.partial_power"),
        ] {
            show_partial(id);
            assert_eq!(with(|p| note_key(&p.states[0])), Some(key));
            for lang in i18n::LANGUAGES {
                assert_ne!(i18n::tl(lang, key), key, "{lang}");
            }
        }
    }

    #[test]
    fn summary_warns_when_the_change_may_have_no_backup() {
        let outcome = Outcome {
            errors: vec![("menu_delay".into(), "journal save".into())],
            journal_save_failed: true,
            ..Default::default()
        };
        for lang in i18n::LANGUAGES {
            let (text, ok) = summary_in(lang, &outcome);
            assert!(!ok);
            assert!(text.contains(&i18n::tl(lang, "tweaks.journal_save_failed")));
        }
    }

    #[test]
    fn a_failed_restore_point_is_not_a_success() {
        let outcome = Outcome { restore_error: Some("off".into()), ..Default::default() };
        for lang in i18n::LANGUAGES {
            let (text, ok) = summary_in(lang, &outcome);
            assert!(!ok);
            assert!(text.contains(&i18n::tl(lang, "tweaks.no_restore")));
        }
    }

    #[test]
    fn the_summary_is_translated_when_shown() {
        let outcome = Outcome {
            done: vec![("a".into(), true), ("b".into(), false)],
            restore_error: Some("off".into()),
            cancelled: true,
            ..Default::default()
        };
        for lang in i18n::LANGUAGES {
            let t = |key| i18n::tl(lang, key);
            let text = format!(
                "{}. {}. {}",
                t("tweaks.done").replace("{n}", "2"),
                t("tweaks.cancelled"),
                t("tweaks.no_restore")
            );
            assert_eq!(summary_in(lang, &outcome), (text, false));
            let cancelled = Outcome { cancelled: true, ..Default::default() };
            assert_eq!(summary_in(lang, &cancelled), (t("tweaks.cancelled"), false));
        }
        assert_ne!(summary_in("uk", &outcome), summary_in("en", &outcome));
    }
}
