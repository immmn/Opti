"""Майстер «Швидка оптимізація»: аналіз → що буде зроблено → виконання → результат."""

import tkinter as tk

from .. import cleaner
from ..common import human
from ..i18n import t as tr
from ..tweaks import TWEAKS, apply_changes
from . import widgets as w
from .widgets import S


def _name(item):
    """Назва оптимізації чи категорії: локалізована, якщо вона є, інакше звичайна."""
    text = getattr(item, "localized_name", None)
    if text is None or not isinstance(text, str):
        text = getattr(item, "name", "")
    return text or ""


class QuickOptimize:
    def __init__(self, app):
        self.app = app
        root = app.root
        top = self.top = tk.Toplevel(root)
        top.withdraw()
        top.title(tr("wz.title"))
        top.configure(bg=w.CARD)
        top.resizable(False, False)
        top.transient(root)
        self.width, self.height = S(580), S(470)
        self.stage = tk.Frame(top, bg=w.CARD, width=self.width, height=self.height)
        self.stage.pack()
        self.stage.pack_propagate(False)
        self.panel = None
        self.cats, self.tweaks, self.found = [], [], 0

        x = root.winfo_rootx() + (root.winfo_width() - self.width) // 2
        y = root.winfo_rooty() + (root.winfo_height() - self.height) // 2
        top.geometry(f"+{x}+{y}")
        top.attributes("-alpha", 0.0)
        top.deiconify()
        w.dark_titlebar(top, w.CARD)
        top.grab_set()
        w.animate(top, "appear", 220, lambda t: top.attributes("-alpha", t))
        self.step_analyze()

    # ---------------------------------------------------------------- переходи між кроками

    def _panel(self):
        """Новий крок «виїжджає» справа, старий — ліворуч."""
        old = self.panel
        panel = tk.Frame(self.stage, bg=w.CARD, padx=S(30), pady=S(26))
        panel.place(x=self.width, y=0, width=self.width, height=self.height)
        self.panel = panel

        def step(t):
            panel.place_configure(x=int(self.width * (1 - t)))
            if old is not None:
                old.place_configure(x=int(-self.width * t))
        w.animate(panel, "slide", 380, step, done=lambda: old.destroy() if old is not None else None,
                  ease=w.ease_in_out)
        return panel

    def _dots(self, panel, index):
        row = tk.Frame(panel, bg=w.CARD)
        row.pack(anchor="w", pady=(0, S(18)))
        for i in range(4):
            on = i <= index
            tk.Frame(row, bg=w.ACCENT if on else w.TRACK, width=S(26 if i == index else 10),
                     height=S(5)).pack(side="left", padx=(0, S(6)))
        return row

    # ---------------------------------------------------------------- 1. аналіз

    def step_analyze(self):
        p = self._panel()
        self._dots(p, 0)
        w.Tile(p, "search", "brand", 56).pack(anchor="w")
        w.label(p, tr("wz.analyze"), 18, bold=True).pack(anchor="w", pady=(S(14), S(4)))
        w.label(p, tr("wz.analyze_sub"), 10, w.MUTED).pack(anchor="w")
        self.status = w.label(p, "", 9, w.FAINT)
        self.status.pack(anchor="w", pady=(S(26), S(6)))
        self.bar = w.Bar(p, 8)
        self.bar.pack(fill="x")
        ctx, admin = self.app.ctx, self.app.admin
        cats = [c for c in cleaner.CATEGORIES if c.default and (admin or not c.admin)]

        def work():
            found = []
            for i, cat in enumerate(cats):
                self.app.post(self._progress, tr("wz.scanning", name=_name(cat)),
                              80 * (i + 1) / len(cats))
                size, _ = cleaner.scan(cat)
                found.append((cat, size))
            self.app.post(self._progress, tr("wz.checking"), 92)
            pending = [t for t in TWEAKS if t.is_recommended(ctx) and t.available(ctx)[0] and not t.is_applied(ctx)]
            return found, pending

        self.app.bg(work, self.step_plan)

    def _progress(self, text, pct):
        try:
            self.status.configure(text=text)
            self.bar.set(pct, 101, 101, 400)
        except tk.TclError:
            pass

    # ---------------------------------------------------------------- 2. план

    def step_plan(self, result):
        found, pending = result
        if not self.top.winfo_exists():
            return
        self.cats = [c for c, size in found if size > 0]
        self.found = sum(size for _, size in found)
        self.app.junk_bytes = self.found
        self.tweaks = pending
        p = self._panel()
        self._dots(p, 1)
        w.label(p, tr("wz.plan"), 18, bold=True).pack(anchor="w")
        w.label(p, tr("wz.plan_sub"), 10, w.MUTED).pack(anchor="w", pady=(S(4), S(18)))
        self.do_clean = tk.BooleanVar(value=self.found > 0)
        self.do_tweaks = tk.BooleanVar(value=bool(pending))
        self._option(p, "broom", "teal", tr("wz.clean_title", size=human(self.found)),
                     tr("wz.clean_sub", count=len(self.cats)), self.do_clean, self.found > 0)
        names = ", ".join(_name(t) for t in pending[:4]) + (" …" if len(pending) > 4 else "")
        self._option(p, "bolt", "violet", tr("wz.tweaks_title", count=len(pending)),
                     names or tr("wz.tweaks_all_done"), self.do_tweaks, bool(pending))
        buttons = tk.Frame(p, bg=w.CARD)
        buttons.pack(side="bottom", fill="x")
        w.Button(buttons, tr("wz.improve"), self.step_run, kind="primary", icon="bolt").pack(side="right")
        w.Button(buttons, tr("common.cancel"), self.close).pack(side="right", padx=(0, S(8)))

    def _option(self, parent, icon, grad, title, desc, var, enabled):
        card = w.Card(parent, pad=14, fill=w.SUBTLE)
        card.pack(fill="x", pady=(0, S(10)))
        w.Tile(card.body, icon, grad, 36).pack(side="left", padx=(0, S(12)))
        toggle = w.Toggle(card.body, var)
        toggle.pack(side="right")
        toggle.set_enabled(enabled)
        text = tk.Frame(card.body, bg=card.fill)
        text.pack(side="left", fill="x", expand=True)
        w.label(text, title, 11, bold=True).pack(anchor="w")
        w.label(text, desc, 9, w.MUTED, wrap=True).pack(fill="x")

    # ---------------------------------------------------------------- 3. виконання

    def step_run(self):
        clean, tweaks = self.do_clean.get(), self.do_tweaks.get()
        if not clean and not tweaks:
            self.close()
            return
        p = self._panel()
        self._dots(p, 2)
        spinner = w.Spinner(p, 56)
        spinner.pack(anchor="w")
        spinner.start()
        w.label(p, tr("wz.run"), 18, bold=True).pack(anchor="w", pady=(S(14), S(4)))
        self.status = w.label(p, "", 9, w.FAINT)
        self.status.pack(anchor="w", pady=(S(26), S(6)))
        self.bar = w.Bar(p, 8)
        self.bar.pack(fill="x")
        cats, pending, ctx, history = self.cats, self.tweaks, self.app.ctx, self.app.history

        def work():
            freed = 0
            if clean:
                for i, cat in enumerate(cats):
                    self.app.post(self._progress, tr("wz.cleaning", name=_name(cat)),
                                  60 * (i + 1) / max(len(cats), 1))
                    freed += cleaner.clean(cat)[0]
                history.add("clean", "Швидка оптимізація: очищення", human(freed), bytes=freed)
            results = []
            if tweaks:
                results = apply_changes(ctx, [(t, True) for t in pending],
                                        lambda i, t: self.app.post(
                                            self._progress, tr("wz.applying", name=_name(t)),
                                            60 + 40 * (i + 1) / len(pending)))
                for t, _, err in results:
                    if not err:
                        history.add("tweak_on", _name(t), "Швидка оптимізація", tweak=t.id)
            return freed, results

        self.app.bg(work, self.step_done)

    # ---------------------------------------------------------------- 4. результат

    def step_done(self, result):
        freed, results = result
        if not self.top.winfo_exists():
            return
        ok = sum(1 for *_, err in results if not err)
        failed = [(_name(t), err) for t, _, err in results if err]
        p = self._panel()
        self._dots(p, 3)
        w.Tile(p, "ok", "green", 56).pack(anchor="w")
        w.label(p, tr("wz.done"), 22, bold=True).pack(anchor="w", pady=(S(14), S(4)))
        w.label(p, tr("wz.done_sub"), 10, w.MUTED).pack(anchor="w")
        stats = tk.Frame(p, bg=w.CARD)
        stats.pack(fill="x", pady=(S(22), 0))
        for value, caption in ((human(freed), tr("wz.freed")), (str(ok), tr("wz.applied"))):
            card = w.Card(stats, pad=14, fill=w.SUBTLE)
            card.pack(side="left", fill="x", expand=True, padx=(0, S(10)))
            w.label(card.body, value, 20, bold=True).pack(anchor="w")
            w.label(card.body, caption, 9, w.MUTED).pack(anchor="w")
        if failed:
            w.label(p, tr("wz.failed") + " " + "; ".join(f"{n} ({e})" for n, e in failed), 9, w.WARN_FG,
                    wrap=True).pack(fill="x", pady=(S(12), 0))
        w.Button(p, tr("wz.wonderful"), self.close, kind="primary").pack(side="bottom", anchor="e")
        w.confetti(self.app.root)
        for key in ("overview", "cleaner", "tweaks"):
            page = self.app.pages.get(key)
            if page is not None and hasattr(page, "refresh") and getattr(page, "loaded", True):
                page.refresh()

    def close(self):
        try:
            self.top.grab_release()
            self.top.destroy()
        except tk.TclError:
            pass
