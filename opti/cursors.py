"""Курсори: набір Windows 11 Concept (автор — Jepri Creations) і повернення стандартних.

Лише для поточного користувача, без прав адміністратора: файли копіюються в %LOCALAPPDATA%\\Opti\\cursors,
шляхи записуються в HKCU\\Control Panel\\Cursors, а Windows підхоплює їх одразу (SPI_SETCURSORS).
"""

import ctypes
import os
import shutil
import winreg

from .common import DATA_DIR, log, resource_path

KEY = r"Control Panel\Cursors"
SCHEMES_KEY = KEY + r"\Schemes"
BACKUP_KEY = "cursors"
AUTHOR = "Jepri Creations"
AUTHOR_URL = "https://www.deviantart.com/jepricreations"
SPI_SETCURSORS = 0x0057

# Роль у реєстрі → файл набору (порядок як у списку схеми Windows)
ROLES = [("Arrow", "arrow.cur"), ("Help", "help.cur"), ("AppStarting", "appstarting.ani"), ("Wait", "wait.ani"),
         ("Crosshair", "crosshair.cur"), ("IBeam", "ibeam.cur"), ("NWPen", "nwpen.cur"), ("No", "no.cur"),
         ("SizeNS", "sizens.cur"), ("SizeWE", "sizewe.cur"), ("SizeNWSE", "sizenwse.cur"),
         ("SizeNESW", "sizenesw.cur"), ("SizeAll", "sizeall.cur"), ("UpArrow", "uparrow.cur"), ("Hand", "hand.cur"),
         ("Person", "person.cur"), ("Pin", "pin.cur")]

# ключ → (назва, тека в наборі, назва схеми у Windows)
SCHEMES = {
    "w11_dark": ("Windows 11 — темні", "dark", "Windows 11 Concept Dark (Jepri Creations)"),
    "w11_light": ("Windows 11 — світлі", "light", "Windows 11 Concept Light (Jepri Creations)"),
}


def source_dir(key):
    return resource_path(os.path.join("cursors", "w11-concept", SCHEMES[key][1]))


def preview_path():
    return resource_path(os.path.join("cursors", "w11-concept", "preview.jpg"))


def target_dir(key):
    """Постійна тека для файлів (тимчасова тека exe зникає після закриття програми)."""
    return os.path.join(DATA_DIR, "cursors", key)


def current(reg):
    """Ключ набору Opti, що діє зараз, або None."""
    r = reg.read("HKCU", KEY, "")
    name = str(r[1]) if r else ""
    return next((k for k, (_, _, scheme) in SCHEMES.items() if scheme == name), None)


def _notify():
    try:
        ctypes.windll.user32.SystemParametersInfoW(SPI_SETCURSORS, 0, None, 3)  # SPIF_UPDATEINIFILE|SENDCHANGE
    except (AttributeError, OSError):
        pass


def install(reg, backup, key, copy=True):
    """Вмикає набір. Перший раз зберігає поточні курсори в backup, щоб їх можна було повернути."""
    _, _, scheme = SCHEMES[key]
    folder = target_dir(key)
    if copy:
        os.makedirs(folder, exist_ok=True)
        for _, name in ROLES:
            shutil.copyfile(os.path.join(source_dir(key), name), os.path.join(folder, name))
    if not backup.has(BACKUP_KEY):
        saved = {}
        for role in [""] + [r for r, _ in ROLES]:
            cur = reg.read("HKCU", KEY, role)
            saved[role] = [cur[0], cur[1]] if cur else None
        backup.set(BACKUP_KEY, saved)
    paths = {role: os.path.join(folder, name) for role, name in ROLES}
    for role, path in paths.items():
        reg.write("HKCU", KEY, role, winreg.REG_EXPAND_SZ, path)
    reg.write("HKCU", KEY, "", winreg.REG_SZ, scheme)
    # схема з'являється і в «Параметрах миші» → «Вказівники»
    reg.write("HKCU", SCHEMES_KEY, scheme, winreg.REG_EXPAND_SZ, ",".join(paths[r] for r, _ in ROLES))
    _notify()
    log(f"Курсори: {SCHEMES[key][0]}")


def restore(reg, backup):
    """Повертає курсори, що були до Opti (або стандартні Windows, якщо копії немає)."""
    saved = backup.get(BACKUP_KEY)
    for role in [""] + [r for r, _ in ROLES]:
        value = (saved or {}).get(role)
        if value:
            reg.write("HKCU", KEY, role, value[0], value[1])
        elif saved is not None and role in saved:
            reg.delete("HKCU", KEY, role)
        else:
            reg.write("HKCU", KEY, role, winreg.REG_EXPAND_SZ, "")  # порожньо — стандартний курсор Windows
    for _, _, scheme in SCHEMES.values():
        reg.delete("HKCU", SCHEMES_KEY, scheme)
    backup.remove(BACKUP_KEY)
    _notify()
    log("Курсори: повернуто попередні")
