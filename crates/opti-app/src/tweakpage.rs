//! Сторінка «Оптимізація»: позначки змін, профілі, застосування однією кнопкою.

use crate::models::bind;
use crate::tweakstate::{self, Outcome, TweakState};
use crate::{MainWindow, TweakRow, Tweaks};
use opti_core::i18n;
use opti_core::tweaks::catalog::{profile, Category};
use opti_core::tweaks::Env;
use slint::{ComponentHandle, VecModel};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

const RESCAN_AFTER: Duration = Duration::from_secs(60);

#[derive(Default)]
struct Page {
    env: Option<Env>,
    states: Vec<TweakState>,
    /// Бажаний стан, що відрізняється від поточного: id → увімкнути.
    pending: BTreeMap<&'static str, bool>,
    loading: bool,
    loaded_at: Option<Instant>,
    busy: bool,
    /// What the last apply did; its text is made when shown, in the language of that moment.
    result: Option<Outcome>,
    restore_point: bool,
    only_recommended: bool,
}

thread_local! {
    static PAGE: RefCell<Page> = RefCell::new(Page { restore_point: true, ..Page::default() });
    static ROWS: Rc<VecModel<TweakRow>> = Rc::new(VecModel::default());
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
    with(|p| p.loading = true);
    std::thread::spawn(|| {
        let (env, states) = tweakstate::scan();
        let _ = slint::invoke_from_event_loop(move || {
            with(|p| {
                p.env = Some(env);
                p.states = states;
                p.loading = false;
                p.loaded_at = Some(Instant::now());
                // Позначки, що вже збігаються з дійсністю, більше не «зміни».
                let applied: BTreeMap<_, _> = p.states.iter().map(|s| (s.tweak.id, s.applied)).collect();
                p.pending.retain(|id, want| applied.get(id) != Some(want));
            });
            crate::ui::refresh();
        });
    });
}

pub fn toggle(id: &str, on: bool) {
    with(|p| {
        if p.busy {
            return;
        }
        let Some(s) = p.states.iter().find(|s| s.tweak.id == id) else { return };
        if s.available.is_err() {
            return;
        }
        if s.applied == on {
            p.pending.remove(s.tweak.id);
        } else {
            p.pending.insert(s.tweak.id, on);
        }
        p.result = None;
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
            if let Some(s) = p.states.iter().find(|s| s.tweak.id == tid && s.available.is_ok()) {
                if s.applied == want {
                    p.pending.remove(s.tweak.id);
                } else {
                    p.pending.insert(s.tweak.id, want);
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

pub fn set_only_recommended(on: bool) {
    with(|p| p.only_recommended = on);
    crate::ui::refresh();
}

pub fn apply() {
    let Some((changes, restore)) = with(|p| {
        if p.busy || p.pending.is_empty() {
            return None;
        }
        p.busy = true;
        p.result = None;
        Some((p.pending.iter().map(|(id, on)| (id.to_string(), *on)).collect::<Vec<_>>(), p.restore_point))
    }) else {
        return;
    };
    crate::ui::refresh();
    std::thread::spawn(move || {
        let outcome = tweakstate::apply(changes, restore);
        let _ = slint::invoke_from_event_loop(move || {
            with(|p| {
                p.busy = false;
                for (id, _) in &outcome.done {
                    p.pending.retain(|k, _| k != id);
                }
                p.result = Some(outcome);
            });
            crate::home::mark_stale();
            reload();
            crate::ui::refresh();
        });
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
    if o.cancelled {
        text.push_str(&format!(". {}", t("tweaks.cancelled")));
    }
    if o.restore_error.is_some() {
        text.push_str(&format!(". {}", t("tweaks.no_restore")));
    }
    (text, o.errors.is_empty() && !o.cancelled)
}

pub fn fill(ui: &MainWindow) {
    let g = ui.global::<Tweaks>();
    PAGE.with(|p| {
        let p = p.borrow();
        let admin = p.env.is_some_and(|e| e.admin);
        let mut rows = Vec::new();
        for cat in Category::ORDER {
            let items: Vec<&TweakState> = p
                .states
                .iter()
                .filter(|s| s.tweak.category == cat && (!p.only_recommended || s.recommended))
                .collect();
            if items.is_empty() {
                continue;
            }
            rows.push(TweakRow { header: true, title: i18n::t(cat.key()).into(), ..Default::default() });
            for s in items {
                let t = s.tweak;
                let want = p.pending.get(t.id).copied().unwrap_or(s.applied);
                let note = match (&s.available, t.note) {
                    (Err(r), _) => i18n::t(r.key()),
                    (Ok(()), Some(n)) => i18n::t(n.key()),
                    _ => String::new(),
                };
                rows.push(TweakRow {
                    header: false,
                    id: t.id.into(),
                    title: i18n::t(&t.name_key()).into(),
                    desc: i18n::t(&t.desc_key()).into(),
                    note: note.into(),
                    blocked: s.available.is_err(),
                    on: want,
                    changed: p.pending.contains_key(t.id),
                    recommended: s.recommended,
                    elevate: t.admin && !admin,
                });
            }
        }
        ROWS.with(|m| bind(m, rows, || g.get_rows(), |v| g.set_rows(v)));

        let (applied, total) = tweakstate::recommended_progress(&p.states);
        g.set_applied(applied as i32);
        g.set_recommended(total as i32);
        let (on, off) = p.pending.values().fold((0, 0), |(a, b), v| if *v { (a + 1, b) } else { (a, b + 1) });
        g.set_pending_on(on);
        g.set_pending_off(off);
        g.set_pending_admin(p.pending.keys().any(|id| opti_core::tweaks::catalog::tweak(id).is_some_and(|t| t.admin)) && !admin);
        g.set_loading(p.loading && p.states.is_empty());
        g.set_busy(p.busy);
        g.set_restore_point(p.restore_point);
        g.set_only_recommended(p.only_recommended);
        g.set_sandbox(opti_win::tweaksys::sandbox());
        let (text, ok) = p.result.as_ref().map(|o| summary_in(i18n::language(), o)).unwrap_or_default();
        g.set_result(text.into());
        g.set_result_ok(ok);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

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
