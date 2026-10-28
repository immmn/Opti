"""Кілька змін з «Оптимізації» прямо на іншій сторінці: перемикач застосовує зміну одразу (з відкатом)."""

import tkinter as tk

from ..i18n import t as tr
from ..tweaks import NOTES, TWEAK_BY_ID, apply_changes
from . import widgets as w
from .widgets import S


class TweakList(tk.Frame):
    def __init__(self, parent, app, ids):
        super().__init__(parent, bg=w.bg_of(parent))
        self.app = app
        self.tweaks = [TWEAK_BY_ID[i] for i in ids]
        self.vars, self.toggles, self.chips, self.descs = {}, {}, {}, {}
        self.busy = False
        bg = w.bg_of(parent)
        for i, t in enumerate(self.tweaks):
            if i:
                w.separator(self, padx=S(4))
            row = tk.Frame(self, bg=bg, pady=S(8))
            row.pack(fill="x")
            var = tk.BooleanVar(value=False)
            self.vars[t.id] = var
            toggle = w.Toggle(row, var, lambda v, t=t: self._toggle(t, v))
            toggle.pack(side="right", padx=(S(12), 0))
            toggle.set_enabled(False)
            self.toggles[t.id] = toggle
            self.chips[t.id] = w.Chip(row, tr("tw.checking"), "neutral")
            self.chips[t.id].pack(side="right")
            text = tk.Frame(row, bg=bg)
            text.pack(side="left", fill="x", expand=True)
            w.label(text, t.localized_name + (" *" if t.admin else ""), 10, bold=True).pack(anchor="w")
            self.descs[t.id] = w.label(text, t.localized_desc, 9, w.MUTED, wrap=True)
            self.descs[t.id].pack(fill="x")
            if t.note:
                w.label(text, "↻  " + tr("note." + t.note, NOTES[t.note]), 8, w.NOTE).pack(
                    anchor="w", pady=(S(2), 0))
        self.refresh()

    def refresh(self):
        ctx = self.app.ctx

        def work():
            return [(t, t.is_applied(ctx), t.available(ctx), t.description(ctx)) for t in self.tweaks]
        self.app.bg(work, self._render)

    def _render(self, states):
        if not self.winfo_exists():
            return
        for t, applied, (available, reason), desc in states:
            self.vars[t.id].set(applied)
            # недоступне через права — перемикач лишається активним: клік запропонує перезапуск
            self.toggles[t.id].set_enabled(available or (t.admin and not self.app.admin and
                                                         reason == tr("reason.admin")))
            self.descs[t.id].configure(text=desc)
            if applied:
                self.chips[t.id].set(tr("tw.applied_chip"), "ok")
            elif not available:
                self.chips[t.id].set(reason or tr("tw.unavailable"), "warn")
            else:
                self.chips[t.id].set(tr("tw.off_chip"), "neutral")

    def _toggle(self, t, value):
        if self.busy:
            self.vars[t.id].set(not value)
            return
        if t.admin and not self.app.admin:
            self.vars[t.id].set(not value)
            self.app.require_admin(f"«{t.localized_name}»")
            return
        self.busy = True
        self.chips[t.id].set(tr("tw.applying"), "info")

        def done(results):
            self.busy = False
            _, enabled, err = results[0]
            if err:
                self.app.toast(f"{t.localized_name}: {err}", "error")
            else:
                self.app.history.add("tweak_on" if enabled else "tweak_off", t.localized_name,
                                     tr("tw.enabled_toast") if enabled else tr("tw.reverted_toast"), tweak=t.id)
                note = f" · {tr('note.' + t.note, NOTES[t.note])}" if t.note and enabled else ""
                self.app.toast((tr("tw.enabled_toast") + ": " if enabled else tr("tw.reverted_toast") + ": ")
                               + t.localized_name + note)
            self.app.tweaks_changed = True
            self.refresh()
        self.app.bg(lambda: apply_changes(self.app.ctx, [(t, value)]), done,
                   on_error=lambda: setattr(self, "busy", False))
