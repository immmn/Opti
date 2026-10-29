"""Сторінка «Вигляд»: курсори Windows 11 Concept, темна тема Windows та інші дрібниці оформлення."""

import tkinter as tk

from PIL import Image, ImageTk

from .. import cursors
from ..common import shell_open
from ..i18n import t as tr
from . import widgets as w
from .tweakrows import TweakList
from .widgets import S


def scheme_name(key):
    """Назва набору курсорів поточною мовою: у «Наборі» українська, в іншій — назва як є."""
    return tr("look.scheme_" + key, cursors.SCHEMES[key][0])


class LookPage(tk.Frame):
    def __init__(self, parent, app, embedded=False):
        super().__init__(parent, bg=w.BG)
        self.app = app
        self.embedded = embedded
        if not embedded:
            w.page_header(self, "Вигляд", "Теми, акценти, курсори та вигляд Windows", "color", "violet", page="look")

        scroll = w.ScrollFrame(self)
        scroll.pack(fill="both", expand=True)
        body = scroll.inner

        card = w.Card(body, tr("look.cursors"), "star", "violet", subtitle=tr("look.cursors_sub"))
        card.pack(fill="x", pady=(0, S(16)))
        self.cur_chip = w.Chip(card.actions, "", "neutral")
        self.cur_chip.pack(side="right")
        row = tk.Frame(card.content, bg=w.CARD)
        row.pack(fill="x")
        try:
            img = Image.open(cursors.preview_path())
            img.thumbnail((S(440), S(440)))
            self.preview = ImageTk.PhotoImage(img)
            tk.Label(row, image=self.preview, bg=w.CARD, bd=0).pack(side="left", padx=(0, S(16)))
        except OSError:
            pass
        right = tk.Frame(row, bg=w.CARD)
        right.pack(side="left", fill="both", expand=True)
        self.scheme_cards = {}
        for key, (_, variant, _) in cursors.SCHEMES.items():
            cell = w.Card(right, pad=12, fill=w.SUBTLE)
            cell.pack(fill="x", pady=(0, S(8)))
            w.label(cell.body, scheme_name(key), 11, bold=True).pack(anchor="w")
            w.label(cell.body, tr("look.cursor_light") if variant == "light" else tr("look.cursor_dark"),
                    8, w.MUTED).pack(anchor="w")
            cell.hover_border()
            w.clickable(cell, lambda e, key=key: self.install(key))
            self.scheme_cards[key] = cell
        self.restore_btn = w.Button(right, tr("look.restore"), self.restore, small=True, kind="ghost",
                                    icon="restore")
        self.restore_btn.pack(anchor="w", pady=(S(4), 0))
        credit = tk.Frame(card.content, bg=w.CARD)
        credit.pack(fill="x", pady=(S(10), 0))
        w.label(credit, tr("look.credit", author=cursors.AUTHOR), 9, w.FAINT).pack(side="left")
        w.Button(credit, tr("look.author_page"), lambda: shell_open(cursors.AUTHOR_URL), small=True, kind="ghost",
                 icon="open").pack(side="right")
        w.Button(credit, tr("look.pointer_size"), lambda: shell_open("ms-settings:easeofaccess-mousepointer"),
                 small=True, kind="ghost", icon="settings").pack(side="right", padx=S(6))

        look = w.Card(body, tr("look.win_look"), "color", "pink", subtitle=tr("look.win_look_sub"))
        look.pack(fill="x", pady=(0, S(24)))
        self.tweaks = TweakList(look.content, app, ["dark_mode", "transparency", "classic_menu", "show_ext"])
        self.tweaks.pack(fill="x")
        self._update()

    def on_show(self):
        self.tweaks.refresh()
        self._update()

    def _update(self):
        active = cursors.current(self.app.reg)
        for key, cell in self.scheme_cards.items():
            cell.set_border(w.ACCENT if key == active else w.BORDER)
        self.cur_chip.set(f"✓ {scheme_name(active)}" if active else tr("look.standard"),
                           "ok" if active else "neutral")
        self.restore_btn.set_enabled(bool(active) or self.app.backup.has(cursors.BACKUP_KEY))

    def install(self, key):
        try:
            cursors.install(self.app.reg, self.app.backup, key)
        except OSError as e:
            self.app.toast(tr("look.install_failed", error=e), "error")
            return
        self.app.history.add("look", tr("look.history_set", name=scheme_name(key)),
                             tr("look.history_author", author=cursors.AUTHOR))
        self.app.toast(tr("look.installed", name=scheme_name(key)))
        self._update()

    def restore(self):
        cursors.restore(self.app.reg, self.app.backup)
        self.app.history.add("look", tr("look.history"))
        self.app.toast(tr("look.restored"))
        self._update()
