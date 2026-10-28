"""Одне вікно Tk на весь модуль тестів.

Кожен `tk.Tk()` — це окремий інтерпретатор Tcl. Коли в процесі одночасно живуть
десятки інтерпретаторів, а фонові потоки ще й качають їхні `after`, фіналізація
Tcl падає з `Tcl_AsyncDelete: async handler deleted by the wrong thread`.
Крім того, кожен інтерпретатор тримає власні `after` та обробники, які треба
закривати вручну — інакше вони працюють уже після тесту, у наступному.

Тому вікно створюється один раз на модуль, а між тестами прибираються лише
нащадки, які створив тест. Для сторінок `App` прибираються тільки діалоги
(`Toplevel`): головне вікно з `Sidebar` і сторінками належить самому `App`,
знищити його — значить зламати наступний тест.
"""

import tkinter as tk

_root = None


def shared_root(withdraw=False):
    """Повертає вікно модуля, створюючи його за потреби.

    `withdraw=True` лише там, де тесту не потрібні справжні події миші:
    до невідмапленого вікна Tk не надсилає `<Enter>`.
    """
    global _root
    if _root is None:
        _root = tk.Tk()
        if withdraw:
            _root.withdraw()
    return _root


def clear_children(root=None):
    """Знищує всіх нащадків вікна. Для модулів, де вікно — лише тримач віджетів."""
    root = root or shared_root()
    for child in root.winfo_children():
        try:
            child.destroy()
        except tk.TclError:
            pass


def clear_dialogs(root=None):
    """Знищує лише діалоги (`Toplevel`), не торкаючись вмісту `App`."""
    root = root or shared_root()
    for child in root.winfo_children():
        if isinstance(child, tk.Toplevel):
            try:
                child.destroy()
            except tk.TclError:
                pass


def destroy_shared():
    """Закриває вікно модуля. Викликається з `tearDownModule`."""
    global _root
    if _root is not None:
        try:
            _root.destroy()
        except tk.TclError:
            pass
        _root = None