"""Програми в автозапуску.

Вмикання/вимикання працює так само, як у Диспетчері завдань: через ключі StartupApproved.
Сам запис автозапуску не видаляється, тому все можна повернути.
"""

import ctypes
import os
import shutil
import struct
import time
import winreg
from dataclasses import dataclass

from .common import log

RUN = r"Software\Microsoft\Windows\CurrentVersion\Run"
RUN32 = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run"
APPROVED = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved"

USER_FOLDER = os.path.join(os.environ.get("APPDATA", ""), r"Microsoft\Windows\Start Menu\Programs\Startup")
COMMON_FOLDER = os.path.join(os.environ.get("ProgramData", r"C:\ProgramData"),
                             r"Microsoft\Windows\Start Menu\Programs\StartUp")

# (вулик, ключ Run, ключ StartupApproved, підпис)
REGISTRY_SOURCES = [
    ("HKCU", RUN, APPROVED + r"\Run", "Реєстр — поточний користувач"),
    ("HKLM", RUN, APPROVED + r"\Run", "Реєстр — усі користувачі"),
    ("HKLM", RUN32, APPROVED + r"\Run32", "Реєстр — усі користувачі (32-біт)"),
]
# (тека, вулик StartupApproved, ключ, підпис)
FOLDER_SOURCES = [
    (USER_FOLDER, "HKCU", APPROVED + r"\StartupFolder", "Тека автозапуску"),
    (COMMON_FOLDER, "HKLM", APPROVED + r"\StartupFolder", "Тека автозапуску (усі)"),
]


@dataclass
class StartupItem:
    name: str            # ім'я значення в реєстрі або ім'я файлу в теці
    command: str
    source: str
    approved_hive: str
    approved_key: str
    enabled: bool
    path: str = ""       # виконуваний файл
    exists: bool = True
    company: str = ""
    description: str = ""

    @property
    def title(self):
        return os.path.splitext(self.name)[0] if self.name.lower().endswith(".lnk") else self.name

    @property
    def needs_admin(self):
        return self.approved_hive == "HKLM"


# ---------------------------------------------------------------- StartupApproved

def is_enabled_bytes(data):
    """Перший байт: парний — увімкнено (0x02, 0x06), непарний — вимкнено (0x03, 0x07)."""
    if not data:
        return True
    return data[0] & 1 == 0


def state_bytes(enabled, now=None):
    if enabled:
        return b"\x02" + b"\x00" * 11
    # як Диспетчер завдань: 03 00 00 00 + FILETIME моменту вимкнення
    filetime = int(((now if now is not None else time.time()) + 11644473600) * 10_000_000)
    return b"\x03\x00\x00\x00" + struct.pack("<Q", filetime)


# ---------------------------------------------------------------- виконуваний файл

def exe_from_command(command):
    cmd = os.path.expandvars(command.strip())
    if cmd.startswith('"'):
        end = cmd.find('"', 1)
        return cmd[1:end] if end > 0 else cmd[1:]
    low = cmd.lower()
    for ext in (".exe", ".cmd", ".bat", ".com", ".lnk", ".vbs"):
        i = low.find(ext)
        if i >= 0:
            return cmd[:i + len(ext)]
    return cmd.split(" ")[0]


def file_exists(path):
    if not path:
        return False
    if os.path.isabs(path):
        return os.path.isfile(path)
    return shutil.which(path) is not None  # rundll32, cmd тощо без повного шляху


def version_strings(path):
    """(видавець, опис) з ресурсу версії exe-файлу."""
    try:
        ver = ctypes.windll.version
        size = ver.GetFileVersionInfoSizeW(path, None)
        if not size:
            return "", ""
        buf = ctypes.create_string_buffer(size)
        if not ver.GetFileVersionInfoW(path, 0, size, buf):
            return "", ""
        ptr, length = ctypes.c_void_p(), ctypes.c_uint()
        langs = []
        if ver.VerQueryValueW(buf, "\\VarFileInfo\\Translation", ctypes.byref(ptr), ctypes.byref(length)) \
                and length.value >= 4:
            pair = (ctypes.c_ushort * 2).from_address(ptr.value)
            langs.append(f"{pair[0]:04X}{pair[1]:04X}")
        langs += ["040904B0", "040904E4", "000004B0"]

        def query(field):
            for lang in langs:
                if ver.VerQueryValueW(buf, f"\\StringFileInfo\\{lang}\\{field}",
                                      ctypes.byref(ptr), ctypes.byref(length)) and length.value:
                    return ctypes.wstring_at(ptr.value, length.value).rstrip("\x00").strip()
            return ""

        return query("CompanyName"), query("FileDescription")
    except Exception:
        return "", ""


# ---------------------------------------------------------------- список і зміни

def _approved_states(reg, hive, key):
    return {name.lower(): value for name, typ, value in reg.values(hive, key)
            if typ == winreg.REG_BINARY}


def list_items(reg, with_details=True):
    items = []
    for hive, run_key, approved_key, label in REGISTRY_SOURCES:
        states = _approved_states(reg, hive, approved_key)
        for name, typ, value in reg.values(hive, run_key):
            if typ not in (winreg.REG_SZ, winreg.REG_EXPAND_SZ) or not name:
                continue
            items.append(StartupItem(name, str(value), label, hive, approved_key,
                                     is_enabled_bytes(states.get(name.lower()))))
    for folder, hive, approved_key, label in FOLDER_SOURCES:
        states = _approved_states(reg, hive, approved_key)
        try:
            names = sorted(os.listdir(folder))
        except OSError:
            continue
        for name in names:
            if name.lower() == "desktop.ini" or os.path.isdir(os.path.join(folder, name)):
                continue
            items.append(StartupItem(name, os.path.join(folder, name), label, hive, approved_key,
                                     is_enabled_bytes(states.get(name.lower()))))
    for item in items:
        item.path = exe_from_command(item.command)
        item.exists = file_exists(item.path)
        if with_details and item.exists and item.path.lower().endswith(".exe"):
            exe = item.path if os.path.isabs(item.path) else shutil.which(item.path) or item.path
            item.company, item.description = version_strings(exe)
    return items


def set_enabled(reg, item, enabled):
    reg.write(item.approved_hive, item.approved_key, item.name, winreg.REG_BINARY, state_bytes(enabled))
    item.enabled = enabled
    log(f"Автозапуск {'увімкнено' if enabled else 'вимкнено'}: {item.name} ({item.source})")
