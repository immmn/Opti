"""Сторінка «Інструменти»: графічний драйвер, обслуговування Windows, швидкий доступ."""

import tkinter as tk

from .. import gpu
from ..i18n import t as tr
from ..topmost import format_combo, parse_combo
from ..tools import MAINTENANCE, SHORTCUTS
from . import widgets as w
from .widgets import S

TOOL_ICONS = {
    "sfc": ("shield", "blue"), "dism": ("repair", "violet"), "components": ("delete", "orange"),
    "defrag": ("hdd", "teal"), "dns": ("globe", "cyan"), "explorer": ("folder", "amber"), "netfix": ("wifi", "cyan"),
    "taskmgr": ("diag", "blue"), "cleanmgr": ("broom", "teal"), "rstrui": ("restore", "violet"),
    "apps": ("apps", "orange"), "storage": ("hdd", "cyan"), "resmon": ("speed", "pink"),
}


class ToolsPage(tk.Frame):
    def __init__(self, parent, app):
        super().__init__(parent, bg=w.BG)
        self.app = app
        w.page_header(self, "Інструменти", "Графічний драйвер і вбудовані засоби обслуговування Windows",
                      "repair", "pink", page="tools")
        scroll = w.ScrollFrame(self)
        scroll.pack(fill="both", expand=True)
        body = scroll.inner

        self._build_gpu(body)
        self._build_topmost(body)

        card = w.Card(body, tr("tl.maintenance"), "shield", "blue",
                      subtitle=tr("tl.maintenance_sub"), pad=16)
        card.pack(fill="x", pady=(0, S(16)))
        for i, tool in enumerate(MAINTENANCE):
            if i:
                w.separator(card.content, padx=S(8))
            row = tk.Frame(card.content, bg=w.CARD, padx=S(8), pady=S(10))
            row.pack(fill="x")
            icon, grad = TOOL_ICONS.get(tool.id, ("settings", "slate"))
            w.Tile(row, icon, grad, 36).pack(side="left", padx=(0, S(14)))
            w.Button(row, tr("tl.run"), lambda t=tool: self.launch(t), icon="play", small=True).pack(
                side="right", padx=(S(12), 0))
            text = tk.Frame(row, bg=w.CARD)
            text.pack(side="left", fill="x", expand=True)
            head = tk.Frame(text, bg=w.CARD)
            head.pack(fill="x")
            w.label(head, tool.localized_name, 10, bold=True).pack(side="left")
            if tool.admin_console:
                w.Chip(head, tr("tl.admin_chip"), "warn", size=7).pack(side="left", padx=(S(8), 0))
            if tool.localized_duration:
                w.Chip(head, tool.localized_duration, "neutral", size=7).pack(side="left", padx=(S(6), 0))
            w.label(text, tool.localized_desc, 9, w.MUTED, wrap=True).pack(fill="x")
            w.hoverable(row)

        card = w.Card(body, tr("tl.quick_access"), "open", "violet", subtitle=tr("tl.quick_access_sub"), pad=16)
        card.pack(fill="x", pady=(0, S(24)))
        grid = tk.Frame(card.content, bg=w.CARD)
        grid.pack(fill="x")
        for c in range(3):
            grid.columnconfigure(c, weight=1, uniform="tools")
        for i, tool in enumerate(SHORTCUTS):
            cell = w.Card(grid, pad=12, fill=w.SUBTLE)
            cell.grid(row=i // 3, column=i % 3, sticky="nsew", padx=S(5), pady=S(5))
            cell.hover_border()
            icon, grad = TOOL_ICONS.get(tool.id, ("settings", "slate"))
            w.Tile(cell.body, icon, grad, 32).pack(side="left", padx=(0, S(10)))
            text = tk.Frame(cell.body, bg=cell.fill)
            text.pack(side="left", fill="x", expand=True)
            w.label(text, tool.localized_name, 10, bold=True).pack(anchor="w")
            w.label(text, tool.localized_desc, 8, w.MUTED, wrap=True).pack(fill="x")
            w.clickable(cell, lambda e, t=tool: self.launch(t))

    # ---------------------------------------------------------------- графічний драйвер

    def _build_gpu(self, body):
        card = w.Card(body, tr("tl.gpu"), "monitor", "green", subtitle=tr("tl.gpu_sub"), pad=16)
        card.pack(fill="x", pady=(0, S(16)))

        row = tk.Frame(card.content, bg=w.CARD, padx=S(8), pady=S(8))
        row.pack(fill="x")
        text = tk.Frame(row, bg=w.CARD)
        text.pack(side="left", fill="x", expand=True)
        w.label(text, tr("tl.restart_now"), 10, bold=True).pack(anchor="w")
        w.label(text, tr("tl.restart_now_sub"), 9, w.MUTED, wrap=True).pack(fill="x")
        w.Button(row, tr("tl.full"), self.gpu_full, small=True, icon="sync").pack(side="right", padx=(S(8), 0))
        w.Button(row, tr("tl.quick"), self.gpu_quick, kind="primary", small=True, icon="flash").pack(side="right")

        w.separator(card.content, padx=S(8))

        row = tk.Frame(card.content, bg=w.CARD, padx=S(8), pady=S(10))
        row.pack(fill="x")
        self.auto_var = tk.BooleanVar(value=False)
        self.auto_toggle = w.Toggle(row, self.auto_var, command=self.gpu_auto)
        self.auto_toggle.pack(side="right", padx=(S(12), 0))
        self.auto_chip = w.Chip(row, "…", "neutral")
        self.auto_chip.pack(side="right")
        text = tk.Frame(row, bg=w.CARD)
        text.pack(side="left", fill="x", expand=True)
        w.label(text, tr("tl.auto"), 10, bold=True).pack(anchor="w")
        w.label(text, tr("tl.auto_sub"), 9, w.MUTED, wrap=True).pack(fill="x")
        self.auto_log = w.label(text, "", 8, w.FAINT)
        self.auto_log.pack(anchor="w", pady=(S(4), 0))
        self.remove_btn = w.Button(text, tr("tl.auto_remove"), self.gpu_remove, kind="ghost",
                                   small=True, icon="delete")

    def on_show(self):
        self.refresh_gpu()
        self.refresh_topmost()

    def refresh(self):
        self.refresh_gpu()
        self.refresh_topmost()

    def refresh_gpu(self):
        state = gpu.read_state()
        installed = state is not None
        enabled = bool(state and state["enabled"])
        if self.auto_var.get() != enabled:
            self.auto_var.set(enabled)
        if enabled:
            self.auto_chip.set(tr("tl.auto_on", delay=state["delay"]), "ok")
        elif installed:
            self.auto_chip.set(tr("tl.off"), "warn")
        else:
            self.auto_chip.set(tr("tl.not_set"), "neutral")
        lines = gpu.last_log_lines(1)
        self.auto_log.configure(text=tr("tl.last_log", line=lines[-1]) if lines else "")
        if installed:
            self.remove_btn.pack(anchor="w", pady=(S(6), 0))
        else:
            self.remove_btn.pack_forget()

    # ---------------------------------------------------------------- поверх усіх вікон

    def _build_topmost(self, body):
        card = w.Card(body, tr("tl.topmost"), "eye", "cyan", subtitle=tr("tl.topmost_sub"), pad=16)
        card.pack(fill="x", pady=(0, S(16)))

        row = tk.Frame(card.content, bg=w.CARD, padx=S(8), pady=S(10))
        row.pack(fill="x")
        self.topmost_var = tk.BooleanVar(value=bool(self.app.settings["always_on_top"]))
        self.topmost_toggle = w.Toggle(row, self.topmost_var, command=self.on_topmost)
        self.topmost_toggle.pack(side="right", padx=(S(12), 0))
        self.topmost_chip = w.Chip(row, "…", "neutral")
        self.topmost_chip.pack(side="right")
        text = tk.Frame(row, bg=w.CARD)
        text.pack(side="left", fill="x", expand=True)
        w.label(text, tr("tl.switch"), 10, bold=True).pack(anchor="w")
        w.label(text, tr("tl.switch_sub"), 9, w.MUTED, wrap=True).pack(fill="x")

        w.separator(card.content, padx=S(8))

        row = tk.Frame(card.content, bg=w.CARD, padx=S(8), pady=S(10))
        row.pack(fill="x")
        self.topmost_combo_chip = w.Chip(row, "…", "neutral", size=9)
        self.topmost_combo_chip.pack(side="right", padx=(S(12), 0))
        w.Button(row, tr("tl.combo_change"), self.change_topmost_combo, small=True, icon="keyboard").pack(side="right")
        text = tk.Frame(row, bg=w.CARD)
        text.pack(side="left", fill="x", expand=True)
        w.label(text, tr("tl.combo_default"), 10, bold=True).pack(anchor="w")
        w.label(text, tr("tl.combo_sub"), 9, w.MUTED, wrap=True).pack(fill="x")
        self.refresh_topmost()

    def on_topmost(self, value=None):
        self.app.set_always_on_top(self.topmost_var.get())
        self.topmost_chip.set(tr("tl.waiting"), "neutral")

    def change_topmost_combo(self):
        from .hotkey_dialog import HotkeyCapture
        combo = HotkeyCapture(self.app).run()
        if combo:
            self.app.change_always_on_top_combo(combo)

    def refresh_topmost(self):
        active = self.app.topmost.active
        enabled = bool(self.app.settings["always_on_top"])
        if self.topmost_var.get() != enabled:
            self.topmost_var.set(enabled)
        if active:
            self.topmost_chip.set(tr("tl.working", combo=self.topmost_combo_text()), "ok")
        elif enabled:
            self.topmost_chip.set(tr("tl.turning_on"), "neutral")
        else:
            self.topmost_chip.set(tr("tl.off"), "warn")
        self.topmost_combo_chip.set(self.topmost_combo_text())

    def topmost_combo_text(self):
        combo = self.app.settings["always_on_top_combo"]
        parsed = parse_combo(combo)
        return format_combo(*parsed).replace("+", " + ").upper() if parsed else tr("tl.not_set_combo")

    def gpu_quick(self):
        gpu.quick_restart()
        self.app.history.add("gpu", tr("tl.gpu_quick_hist"))
        self.app.toast(tr("tl.gpu_quick_done"), "ok")

    def gpu_full(self):
        if not self.app.ask(tr("tl.gpu_full_ask"), tr("tl.gpu_full_body"), ok=tr("tl.restart"), kind="warn"):
            return

        def done(result):
            ok, message = result
            if ok:
                self.app.history.add("gpu", tr("tl.gpu_full_hist"))
            self.app.toast(message, "ok" if ok else "error")
        self.app.bg(gpu.full_restart, done)

    def gpu_auto(self, enabled):
        def done(result):
            ok, message = result
            if ok:
                self.app.history.add("gpu", message)
            self.app.toast(message, "ok" if ok else "error")
            self.refresh_gpu()
        self.auto_chip.set(tr("tl.wait"), "neutral")
        self.app.bg(lambda: gpu.set_autorestart(enabled), done)

    def gpu_remove(self):
        if self.app.ask(tr("tl.gpu_remove_ask"), tr("tl.gpu_remove_body"), ok=tr("tl.remove"), kind="warn"):
            def done(result):
                self.app.toast(result[1], "ok" if result[0] else "error")
                self.refresh_gpu()
            self.app.bg(gpu.remove_autorestart, done)

    # ---------------------------------------------------------------- інші інструменти

    def launch(self, tool):
        def done(result):
            if result:
                self.app.toast(tr("tl.launched", name=tool.localized_name, result=result), "info")
        self.app.bg(tool.action, done)
