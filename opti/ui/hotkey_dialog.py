"""Діалог «Натисніть комбінацію» для функції «Активне вікно поверх усіх».

Звичайні події клавіатури Tk не підходять: події з клавішею Win губляться. Тому ставимо
низькорівневий хук WH_KEYBOARD_LL — він бачить усі клавіші в усіх програмах.
"""

import tkinter as tk

from ..topmost import ComboListener, format_combo
from . import widgets as w
from .widgets import S

HINT = "Натисніть комбінацію — хоча б один модифікатор (Win, Ctrl, Alt або Shift) і звичайну клавішу."
BARE = "Потрібен ще й модифікатор: Win, Ctrl, Alt або Shift."
NO_HOOK = "Не вдалося перехопити клавіатуру. Закрийте вікно й спробуйте ще раз."


class HotkeyCapture:
    """Модальне вікно. run() повертає робочий рядок комбінації (наприклад «Win+Ctrl+T») або None."""

    def __init__(self, app):
        self.app = app
        self.combo = None

    def run(self):
        root = self.app.root
        top = tk.Toplevel(root)
        top.withdraw()
        top.title("Нова комбінація")
        top.configure(bg=w.CARD)
        top.resizable(False, False)
        top.transient(root)

        body = tk.Frame(top, bg=w.CARD, padx=S(26), pady=S(22))
        body.pack(fill="both", expand=True)
        w.Tile(body, "keyboard", w.GRAD["violet"], 44).grid(row=0, column=0, sticky="n", padx=(0, S(16)))
        text = tk.Frame(body, bg=w.CARD)
        text.grid(row=0, column=1, sticky="w")
        w.label(text, "Натисніть нову комбінацію", 14, bold=True).pack(anchor="w")
        w.label(text, HINT, 10, w.MUTED, wrap=True).pack(fill="x", pady=(S(6), 0))
        self.status = w.label(text, "Очікування на клавіші…", 10, w.ACCENT)
        self.status.pack(anchor="w", pady=(S(10), 0))
        row = tk.Frame(body, bg=w.CARD)
        row.grid(row=1, column=1, sticky="e", pady=(S(18), 0))
        w.Button(row, "Скасувати", self.cancel, kind="secondary").pack(side="right")
        top.bind("<Escape>", lambda e: self.cancel())

        def close():
            if top.winfo_exists():
                top.grab_release()
                top.destroy()

        def finish(value):
            self.combo = value
            close()

        self._finish, self._close = finish, close
        top.protocol("WM_DELETE_WINDOW", self.cancel)

        self.listener = ComboListener(on_combo=lambda mods, vk: self._caught(mods, vk),
                                      on_bare=self._bare)
        self.listener.start()

        top.update_idletasks()
        width, height = top.winfo_reqwidth(), top.winfo_reqheight()
        x = root.winfo_rootx() + (root.winfo_width() - width) // 2
        y = root.winfo_rooty() + (root.winfo_height() - height) // 2
        top.geometry(f"+{x}+{y + S(14)}")
        top.deiconify()
        w.dark_titlebar(top, w.CARD)
        top.grab_set()
        top.focus_force()
        root.wait_window(top)
        self.listener.stop()
        return self.combo

    # ------------------------------------------------------------------ події (потік хука → ui)

    def _caught(self, mods, vk):
        combo = format_combo(mods, vk)
        if combo:  # невідома клавіша — на всяк випадок не підходимо
            self.app.post(self._finish, combo)

    def _bare(self, reason=None):
        self.app.post(self._hint, {"no_hook": NO_HOOK}.get(reason, BARE))

    def _hint(self, text):
        try:
            self.status.configure(text=text)
        except tk.TclError:
            pass  # вікно вже зачинено

    def cancel(self):
        self.combo = None
        self.listener.stop()
        self._close()
