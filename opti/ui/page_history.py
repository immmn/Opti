"""Сторінка «Історія»: усе, що робив Opti, з можливістю відкотити окремі зміни."""

import time
import tkinter as tk

from ..common import human
from ..history import KINDS
from ..i18n import t as tr
from ..tweaks import TWEAK_BY_ID, TWEAKS
from . import widgets as w
from .widgets import S


def day_title(ts):
    today = time.strftime("%Y-%m-%d")
    yesterday = time.strftime("%Y-%m-%d", time.localtime(time.time() - 86400))
    day = time.strftime("%Y-%m-%d", time.localtime(ts))
    if day == today:
        return tr("hist.today")
    if day == yesterday:
        return tr("hist.yesterday")
    return time.strftime("%d.%m.%Y", time.localtime(ts))


class HistoryPage(tk.Frame):
    def __init__(self, parent, app, embedded=False):
        super().__init__(parent, bg=w.BG)
        self.app = app
        self.embedded = embedded
        if not embedded:
            w.page_header(self, "Історія", "Усе, що зробив Opti, — з можливістю відкотити окремі зміни", "history", "slate", page="history")
        scroll = w.ScrollFrame(self)
        scroll.pack(fill="both", expand=True)
        body = scroll.inner

        stats = tk.Frame(body, bg=w.BG)
        stats.pack(fill="x", pady=(0, S(16)))
        self.counters = {}
        for i, (key, title, icon, grad) in enumerate((("freed", "hist.freed", "broom", "teal"),
                                                      ("actions", "hist.actions", "history", "blue"),
                                                      ("active", "hist.active", "bolt", "violet"))):
            stats.columnconfigure(i, weight=1, uniform="stats")
            card = w.Card(stats, pad=16)
            card.grid(row=0, column=i, sticky="nsew", padx=(0 if i == 0 else S(8), 0 if i == 2 else S(8)))
            w.Tile(card.body, icon, grad, 40).pack(side="left", padx=(0, S(14)))
            text = tk.Frame(card.body, bg=w.CARD)
            text.pack(side="left")
            value = w.label(text, "0", 20, bold=True)
            value.pack(anchor="w")
            w.label(text, tr(title), 9, w.MUTED).pack(anchor="w")
            self.counters[key] = value

        chart = w.Card(body, tr("hist.chart"), "broom", "teal", subtitle=tr("hist.chart_sub"))
        chart.pack(fill="x", pady=(0, S(16)))
        self.chart = w.BarChart(chart.content, 150, fmt=lambda v: human(v).replace(" ", ""))
        self.chart.pack(fill="x")

        self.timeline = w.Card(body, tr("hist.timeline"), "clock", "orange")
        self.timeline.pack(fill="x", pady=(0, S(24)))

    def on_show(self):
        self.refresh()

    def _count(self, label, target, fmt):
        w.animate(label, "count", 900, lambda t: label.configure(text=fmt(target * t)))

    def refresh(self):
        h = self.app.history
        entries = h.entries()
        month = [e for e in entries if e["t"] > time.time() - 30 * 86400]
        self._count(self.counters["freed"], h.total_freed(), human)
        self._count(self.counters["actions"], len(month), lambda v: f"{v:.0f}")
        self.chart.set(list(h.freed_by_day(14).items()))
        ctx = self.app.ctx
        self.app.bg(lambda: sum(1 for t in TWEAKS if t.is_applied(ctx)),
                    lambda n: self._count(self.counters["active"], n, lambda v: f"{v:.0f}"))
        self._render_timeline(entries[:80])

    def _render_timeline(self, entries):
        box = self.timeline.content
        for child in box.winfo_children():
            child.destroy()
        if not entries:
            w.label(box, tr("hist.empty"), 10, w.MUTED).pack(anchor="w")
            return
        last_day = None
        for i, e in enumerate(entries):
            day = day_title(e["t"])
            if day != last_day:
                w.reveal(w.label(box, day.upper(), 8, w.FAINT, bold=True), i, anchor="w",
                         pady=(S(10) if last_day else 0, S(4)))
                last_day = day
            row = tk.Frame(box, bg=w.CARD, padx=S(6), pady=S(6))
            w.reveal(row, i, fill="x")
            icon, grad = KINDS.get(e["kind"], ("info", "slate"))
            w.Tile(row, icon, grad, 30).pack(side="left", padx=(0, S(12)))
            tid = e.get("data", {}).get("tweak")
            if e["kind"] == "tweak_on" and tid in TWEAK_BY_ID:
                w.Button(row, tr("hist.revert"), lambda t=TWEAK_BY_ID[tid]: self.revert(t), small=True,
                         icon="restore").pack(side="right", padx=(S(10), 0))
            w.label(row, time.strftime("%H:%M", time.localtime(e["t"])), 9, w.FAINT).pack(side="right")
            text = tk.Frame(row, bg=w.CARD)
            text.pack(side="left", fill="x", expand=True)
            w.label(text, e["title"], 10, bold=True).pack(anchor="w")
            if e.get("detail"):
                w.label(text, e["detail"], 9, w.MUTED).pack(anchor="w")
            w.hoverable(row)

    def revert(self, tweak):
        ctx = self.app.ctx
        if not tweak.available(ctx)[0]:
            self.app.require_admin(tr("hist.admin", name=tweak.localized_name))
            return
        if not self.app.ask(tr("hist.ask", name=tweak.localized_name), tr("hist.ask_body"), ok=tr("hist.revert")):
            return

        def work():
            if tweak.is_applied(ctx):
                tweak.revert(ctx)
                return True
            return False

        def done(changed):
            if changed:
                self.app.history.add("tweak_off", tweak.localized_name, tr("hist.reverted_from"),
                                             tweak=tweak.id)
                self.app.toast(tr("hist.reverted", name=tweak.localized_name))
            else:
                self.app.toast(tr("hist.no_longer"), "info")
            page = self.app.pages.get("tweaks")
            if page is not None and page.loaded:
                page.refresh()
            self.refresh()
        self.app.bg(work, done)
