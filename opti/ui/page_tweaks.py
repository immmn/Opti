"""Сторінка «Оптимізація»: профілі, категорії змін, застосування з відкатом."""

import tkinter as tk

from ..i18n import t as tr
from ..tweaks import (AV, CATEGORY_ORDER, CLEAN, CONV, DISK, GAMES, NOTES, PERF, PROFILES, SERVICES_CAT, TWEAKS,
                      UPDATES, apply_changes, category_title, create_restore_point, profile_desc, profile_name,
                      profile_targets)
from . import widgets as w
from .widgets import S

CATEGORY_STYLE = {PERF: ("speed", "blue", "cat.sub.perf"),
                  GAMES: ("game", "violet", "cat.sub.games"),
                  CLEAN: ("privacy", "teal", "cat.sub.clean"),
                  SERVICES_CAT: ("settings", "cyan", "cat.sub.services"),
                  AV: ("monitor", "pink", "cat.sub.av"),
                  UPDATES: ("download", "blue", "cat.sub.updates"),
                  CONV: ("star", "amber", "cat.sub.conv"),
                  DISK: ("hdd", "orange", "cat.sub.disk")}


class TweaksPage(tk.Frame):
    def __init__(self, parent, app):
        super().__init__(parent, bg=w.BG)
        self.app = app
        self.applied = {}     # id -> чи діє зараз
        self.available = {}   # id -> можна змінювати
        self.reasons = {}
        self._rec = set()
        self.busy = False
        self.loaded = False
        self.profile_cards = {}
        self._batch_updating = False

        actions = w.page_header(self, "Оптимізація",
                                "Оберіть профіль або увімкніть потрібне вручну. Кожну зміну можна відкотити.",
                                "bolt", "violet", page="tweaks")
        self.spinner = w.Spinner(actions)
        self.spinner.pack(side="left")

        footer = w.Card(self, pad=18)
        footer.pack(side="bottom", fill="x", padx=S(28), pady=(S(8), S(20)))
        top = tk.Frame(footer.body, bg=w.CARD)
        top.pack(fill="x")
        left = tk.Frame(top, bg=w.CARD)
        left.pack(side="left", fill="x", expand=True)
        self.summary = tk.StringVar(value=tr("tw.checking_state"))
        tk.Label(left, textvariable=self.summary, bg=w.CARD, fg=w.TEXT, font=(w.DISPLAY, 14),
                 anchor="w").pack(anchor="w")
        self.summary_bar = w.Bar(left, 4)
        self.summary_bar.pack(fill="x", pady=(S(4), 0))
        buttons = tk.Frame(top, bg=w.CARD)
        buttons.pack(side="right", anchor="n")
        self.reset_btn = w.Button(buttons, tr("tw.cancel"), self.reset_choice)
        self.reset_btn.pack(side="left", padx=(0, S(8)))
        self.apply_btn = w.Button(buttons, tr("tw.apply"), self.on_apply, kind="primary", icon="bolt")
        self.apply_btn.pack(side="left")
        rp = tk.Frame(footer.body, bg=w.CARD)
        rp.pack(fill="x", pady=(S(12), 0))
        self.restore_var = tk.BooleanVar(value=app.admin)
        self.restore_toggle = w.Toggle(rp, self.restore_var, width=36, height=20)
        self.restore_toggle.pack(side="left")
        w.label(rp, tr("tw.restore_point")
                + ("" if app.admin else tr("tw.restore_point_admin")), 9, w.MUTED).pack(side="left")
        if not app.admin:
            self.restore_toggle.set_enabled(False)
        w.Button(rp, tr("tw.revert_all"), self.revert_all, kind="ghost", small=True, icon="restore").pack(side="right")

        scroll = w.ScrollFrame(self)
        scroll.pack(fill="both", expand=True)

        profiles = tk.Frame(scroll.inner, bg=w.BG)
        profiles.pack(fill="x", pady=(0, S(16)))
        for i, (pid, p) in enumerate(PROFILES.items()):
            profiles.columnconfigure(i, weight=1, uniform="profiles")
            card = w.Card(profiles, pad=14)
            card.grid(row=0, column=i, sticky="nsew", padx=(0 if i == 0 else S(6), 0 if i == len(PROFILES) - 1 else S(6)))
            w.Tile(card.body, p["icon"], p["grad"], 40).pack(anchor="w")
            w.label(card.body, profile_name(pid), 12, bold=True).pack(anchor="w", pady=(S(8), 0))
            w.label(card.body, profile_desc(pid), 9, w.MUTED, wrap=True).pack(fill="x")
            card.hover_border()
            w.clickable(card, lambda e, pid=pid: self.select_profile(pid))
            self.profile_cards[pid] = card

        self._build_game_mode(scroll.inner)

        self.vars, self.toggles, self.status, self.desc_labels, self.rec_chips = {}, {}, {}, {}, {}
        for category in CATEGORY_ORDER:
            icon, grad, sub_key = CATEGORY_STYLE[category]
            card = w.Card(scroll.inner, category_title(category), icon, grad, subtitle=tr(sub_key), pad=16,
                          collapsible=True)
            card.pack(fill="x", pady=(0, S(16)))
            for i, t in enumerate(x for x in TWEAKS if x.category == category):
                if i:
                    w.separator(card.content, padx=S(8))
                row = tk.Frame(card.content, bg=w.CARD, padx=S(8), pady=S(10))
                row.pack(fill="x")
                var = tk.BooleanVar(value=False)
                var.trace_add("write", lambda *_: self.update_summary() if not getattr(self, "_batch_updating", False) else None)
                self.vars[t.id] = var
                self.toggles[t.id] = w.Toggle(row, var)
                self.toggles[t.id].pack(side="right", padx=(S(14), 0))
                self.toggles[t.id].set_enabled(False)
                self.status[t.id] = w.Chip(row, tr("tw.checking"), "neutral")
                self.status[t.id].pack(side="right")
                text = tk.Frame(row, bg=w.CARD)
                text.pack(side="left", fill="x", expand=True)
                head = tk.Frame(text, bg=w.CARD)
                head.pack(fill="x")
                w.label(head, t.localized_name, 10, bold=True).pack(side="left")
                if t.admin:
                    w.admin_badge(head).pack(side="left", padx=(S(6), 0))
                self.rec_chips[t.id] = w.Chip(head, "", "info", size=7)
                self.rec_chips[t.id].pack(side="left", padx=S(8))
                self.desc_labels[t.id] = w.label(text, t.localized_desc, 9, w.MUTED, wrap=True)
                self.desc_labels[t.id].pack(fill="x")
                if t.note:
                    w.label(text, "↻  " + tr("note." + t.note, NOTES[t.note]), 8, w.NOTE).pack(
                        anchor="w", pady=(S(2), 0))
                w.hoverable(row)
        w.label(scroll.inner, tr("tw.admin_note"), 9, w.FAINT).pack(anchor="w", pady=(0, S(14)))
        self.update_summary()

    # ---------------------------------------------------------------- ігровий режим

    def _build_game_mode(self, parent):
        s = self.app.settings
        card = w.Card(parent, tr("tw.game_mode"), "game", "violet", subtitle=tr("tw.game_mode_sub"))
        card.pack(fill="x", pady=(0, S(16)))
        self.game_chip = w.Chip(card.actions, "", "neutral")
        self.game_chip.pack(side="right", padx=(S(10), 0))
        self.game_var = tk.BooleanVar(value=s["game_mode"])
        w.Toggle(card.actions, self.game_var, self._set_game_mode).pack(side="right")
        options = [("game_priority", "tw.gp_title", "tw.gp_hint"),
                   ("game_background", "tw.gb_title", "tw.gb_hint"),
                   ("game_power", "tw.gw_title", "tw.gw_hint")]
        row = tk.Frame(card.content, bg=w.CARD)
        row.pack(fill="x")
        for i, (key, title, hint) in enumerate(options):
            row.columnconfigure(i, weight=1, uniform="game")
            cell = w.Card(row, pad=12, fill=w.SUBTLE)
            cell.grid(row=0, column=i, sticky="nsew", padx=(0 if i == 0 else S(5), 0 if i == 2 else S(5)))
            head = tk.Frame(cell.body, bg=cell.fill)
            head.pack(fill="x")
            var = tk.BooleanVar(value=s[key])
            w.Toggle(head, var, lambda v, k=key: self.app.settings.__setitem__(k, v), 36, 20).pack(side="right")
            w.label(head, tr(title), 10, bold=True).pack(side="left")
            w.label(cell.body, tr(hint), 8, w.MUTED, wrap=True).pack(fill="x", pady=(S(4), 0))
        w.label(card.content, tr("tw.game_note"), 9, w.FAINT, wrap=True).pack(fill="x", pady=(S(10), 0))
        self.update_game_status()

    def _set_game_mode(self, value):
        self.app.settings["game_mode"] = value
        if value and not self.app.tray:
            self.app.toast(tr("tw.game_tip"), "info")
        self.update_game_status()

    def update_game_status(self):
        game = self.app.game.active
        if game:
            self.game_chip.set(tr("tw.game_now", name=game[1]), "ok")
        elif self.app.settings["game_mode"]:
            self.game_chip.set(tr("tw.game_wait"), "info")
        else:
            self.game_chip.set(tr("tw.game_off"), "neutral")

    def on_show(self):
        self.update_game_status()
        if not self.loaded or (self.app.tweaks_changed and not self.busy):
            self.app.tweaks_changed = False  # зміни, зроблені на інших сторінках, — показуємо актуальний стан
            self.refresh()

    # ---------------------------------------------------------------- стан

    def refresh(self):
        self.loaded = True
        self.spinner.start()
        ctx = self.app.ctx

        def work():
            return [(t, t.is_applied(ctx), t.available(ctx), t.description(ctx), t.is_recommended(ctx))
                    for t in TWEAKS]

        self.app.bg(work, self._render)

    def _render(self, states):
        self.spinner.stop()
        self._batch_updating = True
        try:
            for t, applied, (available, reason), desc, recommended in states:
                self.applied[t.id] = applied
                self.available[t.id] = available
                self.reasons[t.id] = reason
                toggle = self.toggles.get(t.id)
                if toggle:
                    toggle._no_anim = True
                self.vars[t.id].set(applied)
                if toggle:
                    toggle._no_anim = False
                self.toggles[t.id].set_enabled(available)
                self.desc_labels[t.id].configure(text=desc)
                self.rec_chips[t.id].set(tr("tw.recommended") if recommended else "")
        finally:
            self._batch_updating = False
        self._rec = {t.id for t, *_, rec in states if rec}
        self._highlight_profile(self._derive_selected_profile())
        self.update_summary()

    def changes(self):
        return [(t, self.vars[t.id].get()) for t in TWEAKS
                if t.id in self.applied and self.available.get(t.id)
                and self.vars[t.id].get() != self.applied[t.id]]

    def _update_status(self, t):
        chip = self.status[t.id]
        if t.id not in self.applied or t.id not in self.available:
            return
        want, now = self.vars[t.id].get(), self.applied[t.id]
        if not self.available[t.id]:
            chip.set(self.reasons.get(t.id, tr("tw.unavailable")), "warn")
        elif want != now:
            chip.set(tr("tw.will_enable") if want else tr("tw.will_revert"), "info")
        elif now:
            chip.set(tr("tw.applied_chip"), "ok")
        else:
            chip.set(tr("tw.off_chip"), "neutral")

    def update_summary(self):
        if getattr(self, "_batch_updating", False) or not self.applied:
            if not self.applied:
                self.apply_btn.set_enabled(False)
                self.reset_btn.set_enabled(False)
            return
        for t in TWEAKS:
            self._update_status(t)
        changes = self.changes()
        on = sum(1 for _, enable in changes if enable)
        off = len(changes) - on
        active = sum(1 for v in self.applied.values() if v)
        if self.applied:
            self.summary_bar.set(100 * active / len(TWEAKS) if TWEAKS else 0, duration=200)
        if changes:
            parts = ([tr("tw.part_enable", n=on)] if on else []) + ([tr("tw.part_revert", n=off)] if off else [])
            self.summary.set(tr("tw.summary_change", parts=", ".join(parts)))
        else:
            self.summary.set(tr("tw.summary_active", active=active, total=len(TWEAKS)))
        self.apply_btn.set_enabled(bool(changes) and not self.busy)
        self.reset_btn.set_enabled(bool(changes) and not self.busy)

    # ---------------------------------------------------------------- профілі й кнопки

    def _derive_selected_profile(self):
        if not self.applied:
            return None
        current = {tid: var.get() for tid, var in self.vars.items()}
        for pid in PROFILES:
            try:
                targets = dict(self.applied)
                targets.update(profile_targets(pid, self.app.ctx))
            except Exception:
                continue
            if all(current.get(tid) == want for tid, want in targets.items() if tid in current):
                return pid
        return None

    def _highlight_profile(self, selected):
        self.selected_profile = selected
        for pid, card in self.profile_cards.items():
            card.set_border(w.ACCENT if pid == selected else w.BORDER)

    def _batch_set(self, target_dict):
        """Пакетне перемикання твіків: вимикає анімацію і перераховує підсумок лише 1 раз."""
        self._batch_updating = True
        try:
            for tid, want in target_dict.items():
                if tid in self.vars and self.vars[tid].get() != want:
                    toggle = self.toggles.get(tid)
                    if toggle:
                        toggle._no_anim = True
                    self.vars[tid].set(want)
                    if toggle:
                        toggle._no_anim = False
        finally:
            self._batch_updating = False
            self.update_summary()

    def select_profile(self, pid):
        if not self.applied:
            return
        self._highlight_profile(pid)
        targets = dict(self.applied)
        targets.update(profile_targets(pid, self.app.ctx))
        self._batch_set(targets)
        n = len(self.changes())
        tail = tr("tw.profile_changes", n=n) if n else tr("tw.profile_done")
        self.app.toast(f"{profile_name(pid)}: " + tail, "info")

    def revert_all(self):
        self._highlight_profile(None)
        targets = {t.id: False for t in TWEAKS if self.available.get(t.id)}
        self._batch_set(targets)

    def reset_choice(self):
        self._highlight_profile(None)
        self._batch_set(dict(self.applied))

    def on_apply(self):
        changes = self.changes()
        if not changes or self.busy:
            return
        lines = [("＋  " if enable else "↶  ") + t.localized_name for t, enable in changes]
        if not self.app.ask(tr("tw.ask_title"), tr("tw.ask_body"), ok=tr("tw.apply"), details=lines):
            return
        make_point = self.restore_var.get() and self.app.admin
        ctx = self.app.ctx
        profile = getattr(self, "selected_profile", None)
        self.busy = True
        self.spinner.start()
        self.update_summary()

        def progress(i, tweak):
            self.app.post(self.summary.set, f"{tr('tw.applying')} {i + 1}/{len(changes)}: {tweak.localized_name}…")

        def work():
            point = None
            if make_point:
                self.app.post(self.summary.set, tr("tw.making_point"))
                point = create_restore_point()
            return point, apply_changes(ctx, changes, progress)

        def done(result):
            self._done(result, profile)
        self.app.bg(work, done, on_error=lambda: setattr(self, "busy", False))

    def _done(self, result, profile):
        point, results = result
        self.busy = False
        h = self.app.history
        if profile:
            h.add("profile", profile_name(profile), tr("tw.profile_changes_done", n=len(results)))
        for t, enabled, err in results:
            if not err:
                h.add("tweak_on" if enabled else "tweak_off", t.localized_name,
                      tr("tw.enabled_toast") if enabled else tr("tw.reverted_toast"), tweak=t.id)
        ok = [(t, e) for t, e, err in results if not err]
        failed = [(t, err) for t, _, err in results if err]
        notes = sorted({tr("note." + t.note, NOTES[t.note]) for t, enable in ok if t.note})
        details = [("✓  " if e else "↶  ") + t.localized_name for t, e in ok]
        details += [f"✗  {t.localized_name}: {err}" for t, err in failed]
        if point:
            details.insert(0, ("✓  " if point[0] else "!  ") + point[1])
        details += ["↻  " + n for n in notes]
        if failed:
            self.app.info(tr("tw.partial_title"), tr("tw.partial_body", ok=len(ok), failed=len(failed)),
                          kind="warn", details=details)
        else:
            if any(e for _, e in ok):
                w.confetti(self.app.root, 80)
            self.app.info(tr("tw.done_title"), tr("tw.done_body", n=len(ok)), details=details)
        self.refresh()
