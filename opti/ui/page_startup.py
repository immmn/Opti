"""Сторінка «Автозапуск»: програми та завдання Планувальника, що стартують із Windows."""

import os
import shutil
import tkinter as tk
import zlib

from .. import icons, schtasks, startup
from ..common import shell_open
from ..i18n import plural as iplural, t as tr
from . import gfx
from . import widgets as w
from .widgets import S


class StartupPage(tk.Frame):
    def __init__(self, parent, app):
        super().__init__(parent, bg=w.BG)
        self.app = app
        self.items = {}
        self.rows = {}
        self.tasks = []
        self.loaded = False
        self.tasks_loaded = False
        self.filter = "all"
        self.tab = "apps"

        actions = w.page_header(self, "Автозапуск",
                                "Що стартує разом з Windows. Менше програм — швидший вхід.", "power", "orange", page="startup")
        self.spinner = w.Spinner(actions)
        self.spinner.pack(side="left", padx=(0, S(10)))
        w.Button(actions, tr("ov.refresh"), self.refresh, icon="refresh").pack(side="left")

        bar = tk.Frame(self, bg=w.BG)
        bar.pack(fill="x", padx=S(28), pady=(0, S(12)))
        w.Segmented(bar, [("apps", tr("su.apps")), ("tasks", tr("su.tasks"))], self._set_tab).pack(side="left")
        self.segment = w.Segmented(bar, [("all", tr("su.all")), ("on", tr("su.on")), ("off", tr("su.off"))],
                                   self._set_filter)
        self.segment.pack(side="left", padx=S(10))
        self.summary_label = w.label(bar, tr("common.loading"), 10, w.MUTED)
        self.summary_label.pack(side="right")

        self.hint = w.label(self, tr("su.hint_apps"), 9, w.FAINT, wrap=True)
        self.hint.pack(side="bottom", fill="x", padx=S(28), pady=(S(6), S(16)))

        scroll = w.ScrollFrame(self)
        scroll.pack(fill="both", expand=True)
        self.list_card = w.Card(scroll.inner, pad=8)
        self.list_card.pack(fill="x", pady=(0, S(10)))
        w.Skeleton(self.list_card.body, rows=6, height=26, gap=16, widths=(0.9, 0.7, 0.8)).pack(
            fill="x", padx=S(10), pady=S(10))
        self.tasks_card = w.Card(scroll.inner, pad=8)

    # ---------------------------------------------------------------- вкладки

    def _set_tab(self, tab):
        self.tab = tab
        if tab == "apps":
            self.tasks_card.pack_forget()
            self.list_card.pack(fill="x", pady=(0, S(10)))
            self.segment.pack(side="left", padx=S(10), after=self.segment.master.winfo_children()[0])
            self.hint.configure(text=tr("su.hint_apps"))
            self._update_summary()
        else:
            self.list_card.pack_forget()
            self.segment.pack_forget()
            self.tasks_card.pack(fill="x", pady=(0, S(10)))
            self.hint.configure(text=tr("su.hint_tasks"))
            if not self.tasks_loaded:
                self.refresh_tasks()
            else:
                self._update_task_summary()

    def on_show(self):
        if not self.loaded:
            self.refresh()

    def on_hide(self):
        if getattr(self, "_filter_after", None) is not None:
            try:
                self.after_cancel(self._filter_after)
            except tk.TclError:
                pass
            self._filter_after = None

    def refresh(self):
        self.loaded = True
        self.spinner.start()
        self.app.bg(lambda: startup.list_items(self.app.reg), self._render)
        if self.tasks_loaded:
            self.refresh_tasks()

    # ---------------------------------------------------------------- програми

    def _render(self, items):
        self.spinner.stop()
        for child in self.list_card.body.winfo_children():
            child.destroy()
        self.items.clear()
        self.rows.clear()
        for item in sorted(items, key=lambda i: (not i.enabled, i.title.lower())):
            self._add_row(item)
        self._apply_filter(cascade=True)
        self._update_summary()

    def _icon_path(self, item):
        if not item.exists:
            return None
        if item.name.lower().endswith(".lnk"):
            return item.command
        return item.path if os.path.isabs(item.path) else shutil.which(item.path)

    def _add_row(self, item):
        key = f"{item.source}|{item.name}"
        self.items[key] = item
        wrap = tk.Frame(self.list_card.body, bg=w.CARD)
        sep = tk.Frame(wrap, bg=w.BORDER, height=1)
        row = tk.Frame(wrap, bg=w.CARD, padx=S(10), pady=S(9))
        row.pack(fill="x")
        grad = w.PALETTE[zlib.crc32(item.title.lower().encode()) % len(w.PALETTE)]
        tile = w.Tile(row, None, grad, 36, letter=(item.title[:1] or "?").upper())
        tile.pack(side="left", padx=(0, S(14)))
        path = self._icon_path(item)
        if path:
            def loaded(pil, tile=tile):
                if pil is not None and tile.winfo_exists():
                    tile.img = gfx.app_icon(S(36), pil, w.NEUTRAL_BG)
                    tile.configure(image=tile.img)
            self.app.bg(lambda p=path: icons.exe_icon(p), loaded)

        var = tk.BooleanVar(value=item.enabled)
        w.Toggle(row, var, command=lambda value, k=key: self._toggle(k, value)).pack(side="right", padx=(S(12), 0))
        if item.exists:
            w.Button(row, "", lambda i=item: self.open_location(i), kind="ghost", small=True,
                     icon="folder").pack(side="right")

        text = tk.Frame(row, bg=w.CARD)
        text.pack(side="left", fill="x", expand=True)
        head = tk.Frame(text, bg=w.CARD)
        head.pack(fill="x")
        w.label(head, item.title, 10, bold=True).pack(side="left")
        if not item.exists:
            w.Chip(head, tr("su.file_missing"), "err").pack(side="left", padx=S(8))
        w.Chip(head, item.source, "neutral").pack(side="left", padx=S(8))
        desc = " — ".join(x for x in (item.description, item.company) if x) or item.command
        w.label(text, desc, 9, w.MUTED).pack(anchor="w")
        w.hoverable(row)
        self.rows[key] = (wrap, sep, var, row)

    def _apply_filter(self, cascade=False):
        # відкладена переfilter'івка могла встигнути після знищення сторінки (зміна теми)
        pending = getattr(self, "_filter_after", None)
        if pending is not None:
            try:
                self.after_cancel(pending)
            except tk.TclError:
                pass
            self._filter_after = None
        if not self.winfo_exists():
            return
        first = True
        for i, (key, (wrap, sep, var, _)) in enumerate(self.rows.items()):
            item = self.items[key]
            visible = self.filter == "all" or (self.filter == "on") == item.enabled
            wrap.pack_forget()
            if visible:
                if cascade:
                    w.reveal(wrap, i, fill="x")
                else:
                    wrap.pack(fill="x")
                sep.pack_forget()
                if not first:
                    sep.pack(fill="x", padx=S(10), before=wrap.winfo_children()[1])
                first = False
        empty = getattr(self, "_empty", None)
        if first:
            if empty is None or not empty.winfo_exists():
                self._empty = w.label(self.list_card.body, tr("su.empty"), 10, w.MUTED)
            self._empty.pack(pady=S(20))
        elif empty is not None and empty.winfo_exists():
            empty.pack_forget()

    def _set_filter(self, key):
        self.filter = key
        self._apply_filter()

    def _update_summary(self):
        if self.tab != "apps":
            return
        total = len(self.items)
        enabled = sum(1 for i in self.items.values() if i.enabled)
        self.summary_label.configure(
            text=tr("su.summary", enabled=enabled, total=total,
                    apps=iplural(total, "su.n_app_1", "su.n_app_2", "su.n_app_5")))

    def _toggle(self, key, enabled):
        item = self.items[key]
        var = self.rows[key][2]
        if item.needs_admin and not self.app.require_admin(tr("su.admin")):
            var.set(item.enabled)
            return
        try:
            startup.set_enabled(self.app.reg, item, enabled)
        except OSError as e:
            var.set(item.enabled)
            self.app.toast(tr("su.change_failed", error=e), "error")
            return
        message = tr("su.state_on" if enabled else "su.state_off", title=item.title)
        self.app.history.add("startup", message, item.source)
        self._update_summary()
        self.app.toast(message, "ok" if enabled else "info")
        if self.filter != "all":
            self._filter_after = self.after(400, self._apply_filter)

    def open_location(self, item):
        path = item.path if os.path.isabs(item.path) else shutil.which(item.path) or item.path
        if item.name.lower().endswith(".lnk"):
            path = item.command
        shell_open("explorer.exe", f'/select,"{path}"')

    # ---------------------------------------------------------------- завдання Планувальника

    def refresh_tasks(self):
        self.tasks_loaded = True
        self.spinner.start()
        self.app.bg(schtasks.list_tasks, self._render_tasks)

    def _render_tasks(self, tasks):
        self.spinner.stop()
        self.tasks = tasks
        box = self.tasks_card.body
        for child in box.winfo_children():
            child.destroy()
        if not tasks:
            w.label(box, tr("su.no_tasks"), 10, w.MUTED).pack(pady=S(20))
        for i, task in enumerate(tasks):
            if i:
                w.reveal(tk.Frame(box, bg=w.BORDER, height=1), i, fill="x", padx=S(10))
            row = tk.Frame(box, bg=w.CARD, padx=S(10), pady=S(9))
            w.reveal(row, i, fill="x")
            w.Tile(row, "clock", "orange" if task.at_startup else "slate", 36).pack(side="left", padx=(0, S(14)))
            var = tk.BooleanVar(value=task.enabled)
            w.Toggle(row, var, command=lambda value, t=task, v=var: self._toggle_task(t, value, v)).pack(
                side="right", padx=(S(12), 0))
            text = tk.Frame(row, bg=w.CARD)
            text.pack(side="left", fill="x", expand=True)
            head = tk.Frame(text, bg=w.CARD)
            head.pack(fill="x")
            w.label(head, task.name, 10, bold=True).pack(side="left")
            w.Chip(head, task.trigger_text, "warn" if task.at_startup else "neutral").pack(side="left", padx=S(8))
            if task.path.strip("\\"):
                w.Chip(head, task.path.strip("\\"), "neutral").pack(side="left")
            w.label(text, task.desc[:140] or task.exe or task.author, 9, w.MUTED).pack(anchor="w")
            w.hoverable(row)
        self._update_task_summary()

    def _update_task_summary(self):
        if self.tab == "tasks":
            enabled = sum(1 for t in self.tasks if t.enabled)
            at_start = sum(1 for t in self.tasks if t.enabled and t.at_startup)
            self.summary_label.configure(text=tr("su.task_summary", enabled=enabled, total=len(self.tasks),
                                                   at_start=at_start))

    def _toggle_task(self, task, enabled, var):
        def work():
            ok = schtasks.set_enabled(task, enabled)
            if not ok:  # можливо, потрібні права — пробуємо через запит UAC
                ok = schtasks.set_enabled(task, enabled, elevated=True)
            return ok

        def done(ok):
            if ok:
                message = tr("su.task_state", name=task.name, state=tr("su.state_on_short" if enabled
                                                                       else "su.state_off_short"))
                self.app.history.add("task", message)
                self.app.toast(message)
            else:
                var.set(task.enabled)
                if ok is False:
                    self.app.toast(tr("su.task_failed"), "error")
            self._update_task_summary()
        self.app.bg(work, done)
