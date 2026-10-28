"""OptiSetup.exe — інсталятор Opti. Усередині лежить зібраний Opti.exe.

    OptiSetup.exe            — вікно встановлення
    OptiSetup.exe --silent   — встановити без запитань (з ярликом на робочому столі)

Встановлення — для поточного користувача, без прав адміністратора (див. opti/installer.py).
"""

import ctypes
import os
import socket
import subprocess
import sys
import threading
import tkinter as tk

from opti import APP_NAME, VERSION, installer
from opti.common import log, resource_path
from opti.registry import Registry
from opti.settings import system_theme
from opti.ui import widgets as w
from opti.ui.instance import PORT
from opti.ui.widgets import S


def payload():
    """Opti.exe, вбудований в інсталятор."""
    return resource_path("Opti.exe")


def opti_running():
    """Чи працює зараз Opti (наприклад, у треї). Лише перевірка порту, вікно не показується."""
    try:
        with socket.create_connection(("127.0.0.1", PORT), timeout=0.4):
            return True
    except OSError:
        return False


class SetupWindow:
    def __init__(self, root, source=None):
        self.root = root
        self.source = source or payload()
        self.reg = Registry()
        self.current = installer.installed_version(self.reg)
        root.title(f"Встановлення {APP_NAME}")
        try:
            root.iconbitmap(resource_path("icon.ico"))
        except tk.TclError:
            pass
        w.apply_theme(system_theme())
        w.setup(root)
        root.resizable(False, False)
        self.width = S(560)
        self.body = tk.Frame(root, bg=w.BG, padx=S(28), pady=S(24), width=self.width)
        self.body.pack(fill="both", expand=True)
        self.placed = False
        self.show_start()
        w.dark_titlebar(root)

    def _fit(self):
        """Висота вікна — під вміст поточного екрана (текст із переносами знає висоту лише після розкладки)."""
        self.root.geometry(f"{self.width}x{S(300)}")
        for _ in range(2):
            self.root.update_idletasks()
        height = self.body.winfo_reqheight()
        if self.placed:
            self.root.geometry(f"{self.width}x{height}")
        else:
            sw, sh = self.root.winfo_screenwidth(), self.root.winfo_screenheight()
            self.root.geometry(f"{self.width}x{height}+{(sw - self.width) // 2}+{(sh - height) // 3}")
            self.placed = True

    def _clear(self):
        for child in self.body.winfo_children():
            child.destroy()

    def _header(self, title, subtitle, icon="bolt", grad="brand"):
        head = tk.Frame(self.body, bg=w.BG)
        head.pack(fill="x", pady=(0, S(18)))
        w.Tile(head, icon, grad, 52).pack(side="left", padx=(0, S(16)))
        text = tk.Frame(head, bg=w.BG)
        text.pack(side="left", fill="x", expand=True)
        w.label(text, title, 18, bold=True).pack(anchor="w")
        w.label(text, subtitle, 10, w.MUTED, wrap=True).pack(fill="x")

    def _option(self, parent, var, title, hint):
        row = tk.Frame(parent, bg=w.CARD, pady=S(6))
        row.pack(fill="x")
        w.Toggle(row, var, width=40, height=22).pack(side="right")
        text = tk.Frame(row, bg=w.CARD)
        text.pack(side="left", fill="x", expand=True)
        w.label(text, title, 10, bold=True).pack(anchor="w")
        w.label(text, hint, 9, w.MUTED).pack(anchor="w")

    # ---------------------------------------------------------------- екрани

    def show_start(self):
        self._clear()
        if self.current == VERSION:
            subtitle = "Цю версію вже встановлено. Можна перевстановити — налаштування збережуться."
        elif self.current:
            subtitle = f"Встановлено версію {self.current}. Її буде замінено на {VERSION}; налаштування збережуться."
        else:
            subtitle = "Оптимізація та очищення Windows. Права адміністратора не потрібні."
        self._header(f"{APP_NAME} {VERSION}", subtitle)
        card = w.Card(self.body, pad=16)
        card.pack(fill="x")
        w.label(card.body, "Куди", 8, w.FAINT, bold=True).pack(anchor="w")
        w.label(card.body, installer.INSTALL_DIR, 10).pack(anchor="w", pady=(0, S(10)))
        w.separator(card.body, pady=(0, S(4)))
        self.desktop = tk.BooleanVar(value=True)
        self.launch = tk.BooleanVar(value=True)
        self._option(card.body, self.desktop, "Ярлик на робочому столі", "Ярлик у «Пуску» створюється завжди")
        self._option(card.body, self.launch, f"Запустити {APP_NAME} після встановлення", "")
        if opti_running():
            w.label(self.body, f"{APP_NAME} зараз запущено — нова версія запрацює після його перезапуску.", 9,
                    w.WARN_FG, wrap=True).pack(fill="x", pady=(S(12), 0))
        buttons = tk.Frame(self.body, bg=w.BG)
        buttons.pack(fill="x", pady=(S(20), 0))
        action = "Перевстановити" if self.current == VERSION else "Оновити" if self.current else "Встановити"
        self.install_btn = w.Button(buttons, action, self.start_install, kind="primary", icon="download")
        self.install_btn.pack(side="right")
        w.Button(buttons, "Скасувати", self.root.destroy).pack(side="right", padx=(0, S(8)))
        self.root.bind("<Return>", lambda e: self.start_install())
        self.root.bind("<Escape>", lambda e: self.root.destroy())
        self._fit()

    def start_install(self):
        self.root.unbind("<Return>")
        desktop, launch = self.desktop.get(), self.launch.get()
        self._clear()
        self._header("Встановлюю…", "Копіюю програму, створюю ярлики й запис у «Програмах» Windows.")
        spinner = w.Spinner(self.body)
        spinner.pack(anchor="w")
        spinner.start()
        self._fit()
        result = {}

        def work():
            try:
                result["value"] = installer.install(self.reg, desktop, source=self.source)
            except Exception as e:  # файл зайнятий, немає місця тощо
                result["value"] = (None, str(e) or e.__class__.__name__)

        thread = threading.Thread(target=work, daemon=True)
        thread.start()

        def wait():
            if thread.is_alive():
                self.root.after(100, wait)
            else:
                spinner.stop()
                self.show_done(*result["value"], launch=launch)
        wait()

    def show_done(self, ok, text, launch):
        self._clear()
        if ok is None:
            self._header("Не вдалося встановити", text, "warn", "red")
        elif not ok:
            self._header("Встановлено частково", text, "warn", "amber")
        else:
            self._header("Готово!", f"{APP_NAME} є в меню «Пуск» і в «Програмах» Windows.", "ok", "green")
        buttons = tk.Frame(self.body, bg=w.BG)
        buttons.pack(fill="x", pady=(S(8), 0))
        w.Button(buttons, "Закрити", self.root.destroy, kind="secondary" if ok else "primary").pack(side="right")
        if ok is not None:
            w.Button(buttons, f"Відкрити {APP_NAME}", self.open_opti, kind="primary", icon="open").pack(
                side="right", padx=(0, S(8)))
        self.root.bind("<Escape>", lambda e: self.root.destroy())
        self._fit()
        if ok is not None and launch:
            self.open_opti()

    def open_opti(self):
        subprocess.Popen([installer.INSTALLED_EXE], close_fds=True)
        self.root.destroy()


def main(argv):
    if not os.path.isfile(payload()):
        # перевіряємо до будь-якої гілки: інакше --silent падає з FileNotFoundError без повідомлення
        ctypes.windll.user32.MessageBoxW(None, "Інсталятор пошкоджено: усередині немає Opti.exe.", APP_NAME, 0x10)
        return 1
    if "--silent" in argv:
        try:
            ok, _ = installer.install(Registry(), desktop=True, source=payload())
        except OSError as e:
            log(f"Тиха установка не вдалася: {e}")
            return 1
        return 0 if ok else 1
    try:
        ctypes.windll.shcore.SetProcessDpiAwareness(1)
    except (AttributeError, OSError):
        pass
    root = tk.Tk()
    SetupWindow(root)
    root.mainloop()
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
