"""Командна палітра (Ctrl+K): швидкий пошук розділів і дій."""

import ctypes
import tkinter as tk

from .. import gpu, i18n, tools
from . import widgets as w
from .widgets import S


def commands(app):
    """[(назва, підказка, іконка, градієнт, дія, ключові слова)]."""
    from .app import PAGES, page_title
    items = [(page_title(key), i18n.t("pal.goto"), icon, "slate", (lambda k=key: app.show(k)), key)
             for key, title, icon in PAGES]
    items += [
        (i18n.t("pal.quick"), i18n.t("pal.quick_hint"), "bolt", "brand",
         app.quick_optimize, "оптимізувати майстер швидко"),
        (i18n.t("pal.scan"), i18n.t("pal.scan_hint"), "broom", "teal", lambda: app.show("cleaner"),
         "кеш тимчасові файли очистити"),
        (i18n.t("pal.gpu_quick"), "Win+Ctrl+Shift+B", "monitor", "green",
         lambda: (gpu.quick_restart(), app.toast(i18n.t("pal.gpu_done"))), "відеокарта gpu драйвер"),
        (i18n.t("pal.gpu_full"), i18n.t("pal.gpu_full_hint"), "sync", "green", lambda: app.show("tools"),
         "відеокарта gpu драйвер pnputil"),
        (i18n.t("pal.gpu_auto"), i18n.t("pal.gpu_auto_hint"), "monitor", "green", lambda: app.show("tools"),
         "відеокарта gpu драйвер автоматично"),
        (i18n.t("nav.processes"), i18n.t("pal.processes_hint"), "diag", "pink", lambda: app.show("processes"),
         "диспетчер гальмує завершити"),
        (i18n.t("nav.disk"), i18n.t("pal.disk_hint"), "hdd", "teal", lambda: app.show("disk"),
         "місце папки великі файли"),
        (i18n.t("pal.dups"), i18n.t("pal.dups_hint"), "copy", "pink", lambda: _open_disk(app, "dups"),
         "дублікати копії"),
        (i18n.t("pal.dns"), i18n.t("pal.dns_hint"), "globe", "cyan", lambda: _open_network(app),
         "інтернет мережа dns днс швидкість"),
        (i18n.t("pal.explorer"), i18n.t("pal.explorer_hint"), "folder", "amber",
         lambda: app.bg(tools.restart_explorer, lambda r: app.toast(r)), "explorer"),
        (i18n.t("pal.dns_flush"), "ipconfig /flushdns", "globe", "cyan",
         lambda: app.bg(tools.flush_dns, lambda r: app.toast(r)), "dns днс кеш"),
        (i18n.t("pal.report"), i18n.t("pal.report_hint"), "report", "violet",
         lambda: _report(app), "експорт звіт html"),
        (i18n.t("set.dark"), i18n.t("set.appearance"), "color", "slate", lambda: _theme(app, "dark"),
         "тема темна dark"),
        (i18n.t("set.light"), i18n.t("set.appearance"), "color", "amber", lambda: _theme(app, "light"),
         "тема світла light"),
    ]
    return items


def _open_disk(app, tab):
    app.show("disk")
    app.pages["disk"].select_tab(tab)


def _open_network(app):
    app.show("network")
    app.pages["network"].run_dns_test()


def _report(app):
    app.show("settings")
    app.pages["settings"].make_report()


def _theme(app, theme):
    app.settings["theme"] = theme
    app.apply_appearance()


class CommandPalette:
    MAX = 8

    def __init__(self, app):
        self.app = app
        root = app.root
        self.items = commands(app)
        self.selected = 0
        top = self.top = tk.Toplevel(root)
        top.withdraw()
        top.overrideredirect(True)
        top.configure(bg=w.BORDER_HI)
        top.transient(root)
        frame = tk.Frame(top, bg=w.CARD, padx=S(14), pady=S(12))
        frame.pack(fill="both", expand=True, padx=1, pady=1)

        search = tk.Frame(frame, bg=w.CARD)
        search.pack(fill="x")
        w.glyph(search, "search", 13, w.MUTED).pack(side="left", padx=(S(4), S(10)))
        self.query = tk.StringVar()
        entry = tk.Entry(search, textvariable=self.query, bg=w.CARD, fg=w.TEXT, insertbackground=w.TEXT,
                         relief="flat", font=(w.FONT, 13), highlightthickness=0, bd=0)
        entry.pack(side="left", fill="x", expand=True, ipady=S(6))
        w.Chip(search, "Esc", "neutral", 7).pack(side="right")
        w.separator(frame, pady=(S(10), S(6)))
        self.list = tk.Frame(frame, bg=w.CARD)
        self.list.pack(fill="both", expand=True)

        self.query.trace_add("write", lambda *_: self._render())
        entry.bind("<Down>", lambda e: self._move(1))
        entry.bind("<Up>", lambda e: self._move(-1))
        entry.bind("<Return>", lambda e: self._run())
        top.bind("<Escape>", lambda e: self.close())
        top.bind("<FocusOut>", lambda e: top.after(100, self._check_focus))

        width = S(580)
        x = root.winfo_rootx() + (root.winfo_width() - width) // 2
        y = root.winfo_rooty() + S(90)
        self._render()
        top.update_idletasks()
        top.geometry(f"{width}x{top.winfo_reqheight()}+{x}+{y}")
        top.attributes("-alpha", 0.0)
        top.deiconify()
        self._round_corners()
        entry.focus_force()
        w.animate(top, "appear", 180, lambda t: (top.attributes("-alpha", t),
                                                top.geometry(f"+{x}+{y - int(S(10) * (1 - t))}")))

    def _round_corners(self):
        try:
            hwnd = ctypes.windll.user32.GetParent(self.top.winfo_id())
            pref = ctypes.c_int(2)  # DWMWCP_ROUND — заокруглені кути на Windows 11
            ctypes.windll.dwmapi.DwmSetWindowAttribute(hwnd, 33, ctypes.byref(pref), 4)
        except Exception:
            pass

    def _filtered(self):
        words = self.query.get().lower().split()
        return [it for it in self.items if all(word in (it[0] + " " + it[5]).lower() for word in words)][:self.MAX]

    def _render(self):
        for child in self.list.winfo_children():
            child.destroy()
        self.visible = self._filtered()
        self.selected = min(self.selected, max(len(self.visible) - 1, 0))
        if not self.visible:
            w.label(self.list, i18n.t("pal.empty"), 10, w.MUTED).pack(pady=S(14))
        for i, (title, hint, icon, grad, _, _) in enumerate(self.visible):
            bg = w.CARD_HI if i == self.selected else w.CARD
            row = tk.Frame(self.list, bg=bg, padx=S(8), pady=S(6))
            row.pack(fill="x", pady=1)
            w.Tile(row, icon, grad, 28).pack(side="left", padx=(0, S(12)))
            w.label(row, title, 10, bold=True).pack(side="left")
            w.label(row, hint, 9, w.FAINT).pack(side="right")
            w.clickable(row, lambda e, i=i: self._run(i))
            row.bind("<Enter>", lambda e, i=i: self._select(i), add="+")
        try:
            self.top.update_idletasks()
            self.top.geometry(f"{self.top.winfo_width()}x{self.top.winfo_reqheight()}")
        except tk.TclError:
            pass

    def _select(self, i):
        if i != self.selected:
            self.selected = i
            for j, row in enumerate(self.list.winfo_children()):
                w.recolor(row, w.CARD_HI if j == i else w.CARD)

    def _move(self, delta):
        if self.visible:
            self._select((self.selected + delta) % len(self.visible))

    def _run(self, i=None):
        if not self.visible:
            return
        action = self.visible[self.selected if i is None else i][4]
        self.close()
        self.app.root.after(50, action)

    def _check_focus(self):
        try:
            focus = self.top.focus_get()
        except (tk.TclError, KeyError):
            focus = None
        if focus is None or not str(focus).startswith(str(self.top)):
            self.close()

    def close(self):
        try:
            self.top.destroy()
        except tk.TclError:
            pass
