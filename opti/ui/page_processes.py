"""Сторінка «Процеси»: хто навантажує комп'ютер просто зараз."""

import tkinter as tk
import zlib

import psutil

from .. import icons, processes
from ..common import human, shell_open
from ..i18n import plural as iplural, t as tr
from . import gfx
from . import widgets as w
from .widgets import S

ROWS = 14


class ProcessRow:
    def __init__(self, page, parent):
        self.page = page
        self.group = None
        self.icon_key = None
        self.frame = tk.Frame(parent, bg=w.CARD, padx=S(10), pady=S(7))
        self.tile = tk.Label(self.frame, bg=w.CARD, bd=0)
        self.tile.pack(side="left", padx=(0, S(12)))
        self.kill = w.Button(self.frame, "", self._kill, kind="ghost", small=True, icon="cancel")
        self.kill.pack(side="right")
        self.folder = w.Button(self.frame, "", self._open, kind="ghost", small=True, icon="folder")
        self.folder.pack(side="right")
        stats = tk.Frame(self.frame, bg=w.CARD, width=S(280))
        stats.pack(side="right", padx=(S(12), S(8)))
        stats.pack_propagate(False)
        stats.configure(height=S(38))
        self.cpu_label = w.label(stats, "", 9, bold=True)
        self.cpu_label.place(x=0, y=0)
        self.cpu_bar = w.Bar(stats, 5, w.GRAD["blue"])
        self.cpu_bar.place(x=0, y=S(22), width=S(124))
        self.mem_label = w.label(stats, "", 9, bold=True)
        self.mem_label.place(x=S(146), y=0)
        self.mem_bar = w.Bar(stats, 5, w.GRAD["violet"])
        self.mem_bar.place(x=S(146), y=S(22), width=S(124))
        text = tk.Frame(self.frame, bg=w.CARD)
        text.pack(side="left", fill="x", expand=True)
        head = tk.Frame(text, bg=w.CARD)
        head.pack(fill="x")
        self.name = w.label(head, "", 10, bold=True)
        self.name.pack(side="left")
        self.count = w.Chip(head, "", "neutral", 7)
        self.count.pack(side="left", padx=S(8))
        self.sub = w.label(text, "", 8, w.FAINT)
        self.sub.pack(anchor="w")
        w.hoverable(self.frame)

    def set(self, group, max_mem):
        self.group = group
        self.name.configure(text=group.title)
        self.count.set(f"×{len(group.pids)}" if len(group.pids) > 1 else "")
        self.sub.configure(text=(tr("pr.protected") + " · " if group.protected else "")
                           + (group.exe or f"PID {group.pids[0]}"))
        self.cpu_label.configure(text=tr("pr.cpu", value=group.cpu))
        self.cpu_bar.set(min(group.cpu * 2, 100), 101, 101, 600)  # ×2 — щоб невеликі значення було видно
        self.mem_label.configure(text=tr("pr.mem", size=human(group.memory)))
        self.mem_bar.set(100 * group.memory / max_mem if max_mem else 0, 101, 101, 600)
        self.kill.set_enabled(not group.protected)
        self.folder.set_enabled(bool(group.exe))
        key = (group.exe or group.name).lower()
        if key != self.icon_key:
            self.icon_key = key
            self.page.set_icon(self, group)

    def _kill(self):
        if self.group:
            self.page.kill(self.group)

    def _open(self):
        if self.group and self.group.exe:
            shell_open("explorer.exe", f'/select,"{self.group.exe}"')


class ProcessesPage(tk.Frame):
    def __init__(self, parent, app):
        super().__init__(parent, bg=w.BG)
        self.app = app
        self.table = processes.ProcessTable()
        self.sort = "cpu"
        self.busy = False
        self.icons = {}
        actions = w.page_header(self, "Процеси", "Хто навантажує комп'ютер просто зараз (оновлюється кожні 2 с)",
                                "diag", "pink", page="processes")
        self.segment = w.Segmented(actions, [("cpu", tr("pr.sort_cpu")), ("mem", tr("pr.sort_mem"))], self._set_sort)
        self.segment.pack()

        summary = tk.Frame(self, bg=w.BG)
        summary.pack(fill="x", padx=S(28), pady=(0, S(12)))
        self.chips = {}
        for key in ("count", "cpu", "mem"):
            chip = w.Chip(summary, "…", "neutral", 9)
            chip.pack(side="left", padx=(0, S(8)))
            self.chips[key] = chip

        scroll = w.ScrollFrame(self)
        scroll.pack(fill="both", expand=True)
        card = w.Card(scroll.inner, pad=6)
        card.pack(fill="x", pady=(0, S(16)))
        self.rows = []
        for i in range(ROWS):
            if i:
                w.separator(card.body, padx=S(10))
            row = ProcessRow(self, card.body)
            row.frame.pack(fill="x")
            self.rows.append(row)
        w.label(scroll.inner, tr("pr.warning"), 9, w.FAINT).pack(anchor="w", pady=(0, S(16)))
        self.tick = 0

    def on_show(self):
        self.refresh()

    def on_tick(self):
        self.tick += 1
        if self.tick % 2 == 0:
            self.refresh()

    def _set_sort(self, key):
        self.sort = key
        self.refresh()

    def refresh(self):
        if self.busy:
            return
        self.busy = True
        self.app.bg(self.table.snapshot, self._render, on_error=lambda: setattr(self, "busy", False))

    def _render(self, groups):
        self.busy = False
        key = (lambda g: g.cpu) if self.sort == "cpu" else (lambda g: g.memory)
        groups.sort(key=key, reverse=True)
        top = groups[:ROWS]
        max_mem = max((g.memory for g in groups), default=1)
        for row, group in zip(self.rows, top):
            row.set(group, max_mem)
        mem = psutil.virtual_memory()
        count = sum(len(g.pids) for g in groups)
        self.chips["count"].set(tr("pr.count", count=count,
                                                processes=iplural(count, "pr.n_proc_1", "pr.n_proc_2", "pr.n_proc_5"),
                                                apps=len(groups)))
        self.chips["cpu"].set(tr("pr.cpu_total", value=self.app.monitor.last(self.app.monitor.cpu)), "info")
        self.chips["mem"].set(tr("pr.mem_total", used=human(mem.used), total=human(mem.total)), "cyan")

    def set_icon(self, row, group):
        """Іконка програми підвантажується у фоні; поки що — кольорова літера."""
        grad = w.PALETTE[zlib.crc32(group.name.lower().encode()) % len(w.PALETTE)]
        row.img = gfx.letter_tile(S(34), group.title[:1].upper() or "?", w.GRAD[grad])
        row.tile.configure(image=row.img)
        if not group.exe:
            return
        exe = group.exe

        def loaded(pil):
            if pil is not None and row.group is group:
                row.img = gfx.app_icon(S(34), pil, w.NEUTRAL_BG)
                row.tile.configure(image=row.img)
        self.app.bg(lambda: icons.exe_icon(exe), loaded)

    def kill(self, group):
        if group.protected:
            return
        if not self.app.ask(tr("pr.ask", title=group.title),
                            tr("pr.ask_body", count=len(group.pids),
                               processes=iplural(len(group.pids), "pr.n_proc_1", "pr.n_proc_2", "pr.n_proc_5")),
                            ok=tr("pr.kill"), kind="warn"):
            return

        def done(count):
            self.app.history.add("process", tr("pr.killed", title=group.title),
                                 tr("pr.killed_detail", count=count))
            self.app.toast(tr("pr.killed_toast", title=group.title, count=count), "ok")
            self.refresh()
        self.app.bg(lambda: processes.terminate(group), done)
