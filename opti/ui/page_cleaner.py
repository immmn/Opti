"""Сторінка «Очищення»."""

import tkinter as tk

from .. import cleaner
from ..common import SYSTEM_DRIVE, files_word, free_space, human, items_word, log
from ..i18n import t as tr
from . import widgets as w
from .widgets import S

ICONS = {
    "temp": ("folder", "blue"), "wintemp": ("system", "cyan"), "browsers": ("globe", "orange"),
    "apps": ("apps", "violet"), "inet": ("world", "teal"), "thumbs": ("photo", "pink"),
    "crash": ("warn", "red"), "update": ("sync", "green"), "delivery": ("download", "cyan"),
    "logs": ("history", "slate"), "launchers": ("game", "orange"), "nvidia": ("monitor", "green"),
    "shaders": ("game", "violet"), "recycle": ("delete", "red"),
}


class CleanerPage(tk.Frame):
    def __init__(self, parent, app):
        super().__init__(parent, bg=w.BG)
        self.app = app
        self.found = {}   # key -> (байти, кількість)
        self.freed = {}   # key -> (звільнено, пропущено)
        self.busy = False
        self.scanned = False
        self.loaded = False
        self.shown_total = 0.0

        actions = w.page_header(self, "Очищення", "Тимчасові файли, кеші та інше сміття", "broom", "teal", page="cleaner")
        self.disk_chip = w.Chip(actions, "", "cyan", size=9)
        self.disk_chip.pack()

        footer = w.Card(self, pad=18)
        footer.pack(side="bottom", fill="x", padx=S(28), pady=(S(8), S(20)))
        top = tk.Frame(footer.body, bg=w.CARD)
        top.pack(fill="x")
        left = tk.Frame(top, bg=w.CARD)
        left.pack(side="left", fill="x", expand=True)
        w.label(left, tr("cl.will_clean"), w.TEXT_XS, w.FAINT, bold=True).pack(anchor="w")
        self.total_label = w.label(left, "0 Б", 22, bold=True)
        self.total_label.pack(anchor="w")
        self.status = w.label(left, "", w.TEXT_SM, w.MUTED)
        self.status.pack(anchor="w")
        buttons = tk.Frame(top, bg=w.CARD)
        buttons.pack(side="right", anchor="n")
        self.scan_btn = w.Button(buttons, tr("cl.rescan"), self.scan, icon="refresh")
        self.scan_btn.pack(side="left", padx=(0, S(8)))
        self.clean_btn = w.Button(buttons, tr("cl.clean"), self.on_clean, kind="primary", icon="broom")
        self.clean_btn.pack(side="left")
        bottom = tk.Frame(footer.body, bg=w.CARD)
        bottom.pack(fill="x", pady=(S(12), 0))
        w.Button(bottom, tr("cl.uncheck_all"), lambda: self.toggle_all(False), kind="ghost", small=True).pack(
            side="right")
        w.Button(bottom, tr("cl.check_all"), lambda: self.toggle_all(True), kind="ghost", small=True).pack(
            side="right")
        self.progress = w.Bar(bottom, 6)
        self.progress.pack(side="left", fill="x", expand=True, padx=(0, S(16)))

        scroll = w.ScrollFrame(self)
        scroll.pack(fill="both", expand=True)
        card = w.Card(scroll.inner, pad=8)
        card.pack(fill="x", pady=(0, S(10)))

        self.checks, self.size_labels, self.info_labels, self.bars = {}, {}, {}, {}
        for i, cat in enumerate(cleaner.CATEGORIES):
            if i:
                w.separator(card.body, padx=S(10))
            row = tk.Frame(card.body, bg=w.CARD, padx=S(10), pady=S(10))
            row.pack(fill="x")
            icon, grad = ICONS.get(cat.key, ("folder", "blue"))
            w.Tile(row, icon, grad, 36).pack(side="left", padx=(0, S(14)))
            var = tk.BooleanVar(value=cat.default)
            var.trace_add("write", lambda *_: self.update_selected())
            self.checks[cat.key] = var
            w.Toggle(row, var).pack(side="right", padx=(S(16), 0))
            right = tk.Frame(row, bg=w.CARD)
            right.pack(side="right")
            self.size_labels[cat.key] = w.label(right, "…", 11, bold=True, anchor="e")
            self.size_labels[cat.key].pack(anchor="e")
            self.info_labels[cat.key] = w.label(right, "", 8, w.MUTED, anchor="e")
            self.info_labels[cat.key].pack(anchor="e")
            text = tk.Frame(row, bg=w.CARD)
            text.pack(side="left", fill="x", expand=True)
            name_row = tk.Frame(text, bg=w.CARD)
            name_row.pack(anchor="w")
            w.label(name_row, cat.localized_name, 10, bold=True).pack(side="left")
            if cat.admin:
                w.Chip(name_row, tr("cl.admin_badge"), "warn", size=7).pack(side="left", padx=(S(6), 0))
            w.label(text, cat.localized_desc, 9, w.MUTED).pack(anchor="w")
            self.bars[cat.key] = w.Bar(text, 3)
            self.bars[cat.key].pack(fill="x", pady=(S(4), 0))
            w.hoverable(row)
        if not app.admin:
            w.label(scroll.inner, tr("cl.admin_note"), 9, w.FAINT).pack(anchor="w", pady=(0, S(10)))
        self.refresh_disk()
        self.update_selected()

    def on_show(self):
        if not self.scanned:
            self.scan()

    def refresh(self):
        if not self.busy:
            self.scan()

    def refresh_disk(self):
        self.disk_chip.set(tr("cl.free", drive=SYSTEM_DRIVE, free=human(free_space())))

    def selected(self):
        return [c for c in cleaner.CATEGORIES if self.checks[c.key].get()]

    def toggle_all(self, value):
        for var in self.checks.values():
            var.set(value)

    def _animate_total(self, target):
        start = self.shown_total

        def step(t):
            self.shown_total = start + (target - start) * t
            self.total_label.configure(text=human(self.shown_total))
        w.animate(self.total_label, "count", 600, step)

    def update_selected(self):
        cats = self.selected()
        size = sum(self.found[c.key][0] for c in cats if c.key in self.found)
        count = sum(self.found[c.key][1] for c in cats if c.key in self.found)
        pending = any(c.key not in self.found for c in cleaner.CATEGORIES)
        self._animate_total(size)
        if not self.busy:
            all_size = sum(v[0] for v in self.found.values())
            self.status.configure(text=f"{count} {files_word(count)}  ·  "
                                       + tr("cl.selected", sel=len(cats), all=len(cleaner.CATEGORIES))
                                       + "  ·  " + tr("cl.found_total", size=human(all_size))
                                       + (" …" if pending else ""))
        self.clean_btn.set_text(f"{tr('cl.clean')} {human(size)}" if size else tr("cl.clean"))
        self.clean_btn.set_enabled(bool(cats) and not self.busy)

    def _set_busy(self, busy):
        self.busy = busy
        self.scan_btn.set_enabled(not busy)
        self.clean_btn.set_enabled(not busy)

    def _run(self, job, cats):
        def work():
            total = 0
            for i, cat in enumerate(cats):
                verb = tr("cl.cleaning") if job == "clean" else tr("cl.scanning")
                self.app.post(self.status.configure, text=f"{verb} {cat.localized_name}…")
                if job == "clean":
                    freed, _, skipped = cleaner.clean(cat)
                    total += freed
                    self.app.post(self.freed.__setitem__, cat.key, (freed, skipped))
                size, count = cleaner.scan(cat)
                self.app.post(self._on_found, cat.key, size, count)
                self.app.post(self.progress.set, 100 * (i + 1) / len(cats), 101, 101, 300)
            return job, total

        self._set_busy(True)
        self.progress.set(0, duration=0)
        self.app.bg(work, self._done, on_error=lambda: self._set_busy(False))

    def scan(self):
        self.scanned = self.loaded = True
        self.found.clear()
        self.freed.clear()
        for cat in cleaner.CATEGORIES:
            self.size_labels[cat.key].configure(text="…")
            self.info_labels[cat.key].configure(text="")
        self.update_selected()
        self._run("scan", cleaner.CATEGORIES)

    def on_clean(self):
        cats = self.selected()
        if not cats or self.busy:
            return
        lines = [f"{c.localized_name} — {human(self.found[c.key][0])}" if c.key in self.found
                 else c.localized_name for c in cats]
        total = sum(self.found[c.key][0] for c in cats if c.key in self.found)
        if not self.app.ask(tr("cl.ask_title"), tr("cl.ask_body", size=human(total)),
                            ok=tr("cl.clean"), details=lines):
            return
        self.freed.clear()
        self._run("clean", cats)

    def _on_found(self, key, size, count):
        self.found[key] = (size, count)
        self.size_labels[key].configure(text=human(size), fg=w.TEXT if size else w.FAINT)
        if key in self.freed:
            freed, skipped = self.freed[key]
            text = tr("cl.freed", size=human(freed)) + (tr("cl.skipped", count=skipped) if skipped else "")
            self.info_labels[key].configure(text=text, fg=w.OK_FG)
        else:
            word = items_word(count) if key == "recycle" else files_word(count)
            self.info_labels[key].configure(text=f"{count} {word}" if count else tr("cl.empty"), fg=w.MUTED)
        # Пропорційна смужка: частка від найбільшої категорії (0 Б — без смужки).
        max_size = max((v[0] for v in self.found.values()), default=0)
        for k, (sz, _) in self.found.items():
            if k in self.bars:
                self.bars[k].set(100 * sz / max_size if max_size > 0 else 0, duration=200)
        self.update_selected()

    def _done(self, result):
        job, total = result
        self._set_busy(False)
        self.refresh_disk()
        self.update_selected()
        self.app.junk_bytes = sum(size for key, (size, _) in self.found.items() if key != "recycle")
        if job == "clean":
            log(f"Очищення: звільнено {human(total)}")
            cats = [c.localized_name for c in self.selected()]
            self.app.history.add("clean", tr("cl.clean_title"),
                                 tr("cl.history_detail", size=human(total), count=len(cats)), bytes=total)
            self.app.toast(tr("cl.done", size=human(total)))
            if total > 0:
                w.confetti(self.app.root)
