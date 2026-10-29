"""Сторінка «Драйвери»: що встановити й звідки, оновлення Windows під контролем."""

import tkinter as tk

from .. import drivers, systools
from ..common import shell_open
from ..i18n import t as tr
from . import widgets as w
from .tweakrows import TweakList
from .widgets import S


class DriversPage(tk.Frame):
    def __init__(self, parent, app, embedded=False):
        super().__init__(parent, bg=w.BG)
        self.app = app
        self.loaded = False
        self.embedded = embedded

        if not embedded:
                    actions = w.page_header(self, "Драйвери", "Що встановити й звідки — лише офіційні сайти виробників",
                                            "chip", "teal", page="drivers")
                    self.spinner = w.Spinner(actions)
                    self.spinner.pack(side="left", padx=(0, S(10)))
                    w.Button(actions, tr("dp.rescan"), self.refresh, icon="refresh").pack(side="left")
        else:
            self.spinner = None

        scroll = w.ScrollFrame(self)
        scroll.pack(fill="both", expand=True)
        body = scroll.inner

        self.card = w.Card(body, tr("dp.needed"), "chip", "teal", subtitle=tr("dp.needed_sub"))
        self.card.pack(fill="x", pady=(0, S(16)))
        self.chip = w.Chip(self.card.actions, "", "neutral")
        self.chip.pack(side="right")
        self.box = tk.Frame(self.card.content, bg=w.CARD)
        self.box.pack(fill="x")
        w.Skeleton(self.box, rows=3).pack(fill="x")

        upd = w.Card(body, tr("dp.control"), "download", "blue", subtitle=tr("dp.control_sub"))
        upd.pack(fill="x", pady=(0, S(24)))
        self.upd_status = tk.Frame(upd.content, bg=w.CARD)
        self.upd_status.pack(fill="x")
        buttons = tk.Frame(upd.content, bg=w.CARD)
        buttons.pack(fill="x", pady=(S(4), S(8)))
        w.Button(buttons, "Windows Update", lambda: shell_open("ms-settings:windowsupdate"), small=True,
                 icon="open").pack(side="left")
        w.Button(buttons, tr("dp.wu_btn"), lambda: shell_open(
            "ms-settings:windowsupdate-optionalupdates"), small=True, kind="ghost", icon="sync").pack(
            side="left", padx=S(8))
        w.label(buttons, tr("dp.pause_hint"), 9, w.FAINT).pack(side="left", padx=S(4))
        self.tweaks = TweakList(upd.content, app, ["wu_no_reboot", "wu_no_drivers"])
        self.tweaks.pack(fill="x")
        w.label(upd.content, tr("dp.no_full_off"), 9, w.FAINT, wrap=True).pack(
            fill="x", pady=(S(8), 0))

    def on_show(self):
        if not self.loaded:
            self.refresh()
        else:
            self.tweaks.refresh()

    def refresh(self):
        self.loaded = True
        if self.spinner is not None:
            self.spinner.start()
        reg = self.app.reg
        self.app.bg(lambda: (drivers.scan(), systools.reboot_pending(reg)), self._render)

    def _render(self, data):
        report, reboot = data
        if self.spinner is not None:
            self.spinner.stop()
        for child in self.upd_status.winfo_children():
            child.destroy()
        if reboot:
            w.Chip(self.upd_status, tr("dp.needs_reboot"), "warn", 9).pack(
                anchor="w", pady=(0, S(6)))
        self._render_drivers(report)

    def _render_drivers(self, report):
        box = self.box
        for child in box.winfo_children():
            child.destroy()
        if report is None:
            w.label(box, tr("dp.scan_failed"), 10, w.WARN_FG).pack(anchor="w")
            self.chip.set(tr("dp.needs_attention"), "warn")
            return
        if report.problems:
            warn = w.Card(box, pad=12, fill=w.BANNER_BG, border=w.BANNER_BORDER)
            warn.pack(fill="x", pady=(0, S(10)))
            w.label(warn.body, tr("dp.problems", count=len(report.problems)), 10, w.WARN_FG, bold=True).pack(
                anchor="w")
            for d in report.problems[:8]:
                w.label(warn.body, f"•  {d.name} — {d.problem}", 9, wrap=True).pack(fill="x")
            if len(report.problems) > 8:
                w.label(warn.body, tr("dp.and_more", count=len(report.problems) - 8), 9, w.MUTED).pack(anchor="w")
        for i, link in enumerate(drivers.links(report)):
            if i:
                w.separator(box, padx=S(4))
            row = tk.Frame(box, bg=w.CARD, pady=S(8))
            row.pack(fill="x")
            w.Tile(row, link.icon, "orange" if link.urgent else "teal", 32).pack(side="left", padx=(0, S(12)))
            w.Button(row, tr("dp.open"), lambda u=link.url: shell_open(u), small=True,
                     kind="primary" if link.urgent else "secondary", icon="open").pack(side="right", padx=(S(10), 0))
            text = tk.Frame(row, bg=w.CARD)
            text.pack(side="left", fill="x", expand=True)
            w.label(text, link.title, 10, bold=True).pack(anchor="w")
            w.label(text, link.desc, 9, w.MUTED, wrap=True).pack(fill="x")
        vendor, model, _ = report.machine
        if model:
            row = tk.Frame(box, bg=w.CARD)
            row.pack(fill="x", pady=(S(8), 0))
            w.Button(row, tr("dp.copy_model"), lambda: self._copy(model), small=True, kind="ghost",
                     icon="copy").pack(side="left")
            w.label(row, tr("dp.search_hint", vendor=vendor, model=model), 9, w.FAINT).pack(side="left")
        ok = not report.problems and not any(g.basic for g in report.gpus)
        self.chip.set(tr("dp.all_ok") if ok else tr("dp.something_to_install"), "ok" if ok else "warn")

    def _copy(self, text):
        self.clipboard_clear()
        self.clipboard_append(text)
        self.app.toast(tr("dp.copied", text=text))
