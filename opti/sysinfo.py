"""Інформація про систему та рекомендації."""

import ctypes
import json
import os
import re
import shutil
import string
import time
from dataclasses import dataclass, field
from typing import Optional

from .common import SYSTEM_DRIVE, duration, human, plural, run, run_ps
from .registry import Registry

GB = 1024 ** 3


class MEMORYSTATUSEX(ctypes.Structure):
    _fields_ = [("dwLength", ctypes.c_ulong), ("dwMemoryLoad", ctypes.c_ulong),
                ("ullTotalPhys", ctypes.c_ulonglong), ("ullAvailPhys", ctypes.c_ulonglong),
                ("ullTotalPageFile", ctypes.c_ulonglong), ("ullAvailPageFile", ctypes.c_ulonglong),
                ("ullTotalVirtual", ctypes.c_ulonglong), ("ullAvailVirtual", ctypes.c_ulonglong),
                ("ullAvailExtendedVirtual", ctypes.c_ulonglong)]


@dataclass
class Drive:
    letter: str
    label: str
    total: int
    free: int
    media: str = ""  # «NVMe SSD», «SSD», «HDD» або порожньо

    @property
    def used_pct(self):
        return 100 * (self.total - self.free) / self.total if self.total else 0


@dataclass
class SystemInfo:
    windows: str = ""
    cpu: str = ""
    cores: int = 0
    gpus: list = field(default_factory=list)
    ram_total: int = 0
    ram_used_pct: int = 0
    uptime: float = 0
    drives: list = field(default_factory=list)
    power_plan: str = ""
    power_guid: str = ""
    fresh_days: Optional[int] = None  # Windows встановлено «з нуля» стільки днів тому (None — давно або оновлено)


def windows_version(reg):
    key = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"

    def val(name):
        r = reg.read("HKLM", key, name)
        return r[1] if r else ""

    product = str(val("ProductName") or "Windows")
    build = str(val("CurrentBuildNumber") or "")
    if build.isdigit() and int(build) >= 22000:
        product = product.replace("Windows 10", "Windows 11")  # ProductName у Win11 досі каже «10»
    display = val("DisplayVersion") or val("ReleaseId")
    ubr = val("UBR")
    text = product + (f" {display}" if display else "")
    if build:
        text += f" (збірка {build}{f'.{ubr}' if ubr != '' else ''})"
    return text


FRESH_DAYS = 14


def fresh_install_days(reg, now=None):
    """Скільки днів тому Windows встановлено начисто, якщо менше FRESH_DAYS, інакше None.

    InstallDate скидається й після великого оновлення Windows, тому оновлення відсіюються за ключами
    «Source OS (Updated on …)», які Windows лишає саме в цьому випадку.
    """
    r = reg.read("HKLM", r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "InstallDate")
    if not r or not isinstance(r[1], int) or r[1] <= 0:
        return None
    if any(k.lower().startswith("source os") for k in reg.subkeys("HKLM", r"SYSTEM\Setup")):
        return None
    days = int(((now or time.time()) - r[1]) // 86400)
    return days if 0 <= days < FRESH_DAYS else None


def cpu_name(reg):
    r = reg.read("HKLM", r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString")
    return re.sub(r"\s+", " ", str(r[1])).strip() if r else "Невідомо"


def gpu_names(reg):
    base = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}"
    names = []
    for i in range(10):
        r = reg.read("HKLM", rf"{base}\{i:04d}", "DriverDesc")
        if r and r[1] not in names and "Basic" not in r[1] and "Remote" not in r[1]:
            names.append(r[1])
    return names


def memory():
    m = MEMORYSTATUSEX()
    m.dwLength = ctypes.sizeof(m)
    ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(m))
    return m.ullTotalPhys, m.dwMemoryLoad


class CpuMeter:
    """Завантаження процесора між двома вимірами (через GetSystemTimes)."""

    def __init__(self):
        self.prev = self._times()

    @staticmethod
    def _times():
        idle, kernel, user = (ctypes.c_ulonglong() for _ in range(3))
        ctypes.windll.kernel32.GetSystemTimes(ctypes.byref(idle), ctypes.byref(kernel), ctypes.byref(user))
        return idle.value, kernel.value, user.value

    def percent(self):
        cur = self._times()
        idle, kernel, user = (c - p for c, p in zip(cur, self.prev))
        self.prev = cur
        total = kernel + user  # kernel уже містить idle
        return max(0.0, min(100.0, 100.0 * (total - idle) / total)) if total else 0.0


def uptime_seconds():
    f = ctypes.windll.kernel32.GetTickCount64
    f.restype = ctypes.c_ulonglong
    return f() / 1000


def fixed_drives():
    k32 = ctypes.windll.kernel32
    mask = k32.GetLogicalDrives()
    drives = []
    for i, letter in enumerate(string.ascii_uppercase):
        if not mask & (1 << i):
            continue
        root = f"{letter}:\\"
        if k32.GetDriveTypeW(root) != 3:  # DRIVE_FIXED
            continue
        try:
            usage = shutil.disk_usage(root)
        except OSError:
            continue
        label = ctypes.create_unicode_buffer(261)
        k32.GetVolumeInformationW(root, label, 261, None, None, None, None, 0)
        drives.append(Drive(letter, label.value, usage.total, usage.free))
    return drives


_MEDIA_CACHE = {}  # (літери...) -> {літера: тип носія}; тип диска не змінюється під час роботи


def drive_media(letters=()):
    """{літера: «NVMe SSD»/«SSD»/«HDD»} через PowerShell (займає ~1–2 с).

    Результат кешується на весь сеанс: тип носія не змінюється без перезавантаження
    або під'єднання нового диска, а свіжий powershell.exe на кожен виклик навантажує
    систему (сторінка «Огляд» викликає це кожні 2,5 с). Ключ — набір літер дисків,
    тому з під'єднанням нового диска дані оновляться самі.
    """
    key = tuple(letters) or tuple(d.letter for d in fixed_drives())
    cached = _MEDIA_CACHE.get(key)
    if cached is not None:
        return cached
    script = ("$pd = Get-PhysicalDisk; Get-Partition | Where-Object DriveLetter | ForEach-Object { "
              "$n = [string]$_.DiskNumber; $d = $pd | Where-Object DeviceId -eq $n | Select-Object -First 1; "
              "[pscustomobject]@{L=[string]$_.DriveLetter; M=[string]$d.MediaType; B=[string]$d.BusType} } "
              "| ConvertTo-Json -Compress")
    code, out = run_ps(script, timeout=30)
    try:
        data = json.loads(out[out.index("["):] if "[" in out else out[out.index("{"):])
    except ValueError:
        data = None  # помилка запуску/парсингу — теж кешуємо порожній результат, щоб не ретраїти щотіка
    if isinstance(data, dict):
        data = [data]
    result = {}
    for d in (data or []):
        media, bus = d.get("M", ""), d.get("B", "")
        if media == "SSD" or bus == "NVMe":
            result[d["L"]] = "NVMe SSD" if bus == "NVMe" else "SSD"
        elif media == "HDD":
            result[d["L"]] = "HDD"
    _MEDIA_CACHE[key] = result
    return result


_POWER_TTL = 60  # с; схему живлення змінюють рідко (твік, ігровий режим)
_POWER_CACHE = (0.0, ("", ""))


def power_plan():
    """(guid, назва) активної схеми живлення; кеш 60 с.

    powercfg — легкий процес, але сторінка «Огляд» збирає показники кожні 2,5 с,
    і без кешу це був би новий процес на кожен тік.
    """
    global _POWER_CACHE
    stamp, cached = _POWER_CACHE
    now = time.time()
    if now - stamp < _POWER_TTL:
        return cached
    _, out = run(["powercfg", "/getactivescheme"])
    guid = re.search(r"[0-9a-f]{8}-[0-9a-f-]{27}", out, re.I)
    name = re.search(r"\((.+)\)", out)
    plan = (guid.group(0).lower() if guid else ""), (name.group(1).strip() if name else "")
    _POWER_CACHE = (now, plan)
    return plan


def collect(reg=None, with_media=True):
    reg = reg or Registry()
    info = SystemInfo()
    info.windows = windows_version(reg)
    info.cpu = cpu_name(reg)
    info.cores = os.cpu_count() or 0
    info.gpus = gpu_names(reg)
    info.ram_total, info.ram_used_pct = memory()
    info.uptime = uptime_seconds()
    info.drives = fixed_drives()
    if with_media:
        media = drive_media([d.letter for d in info.drives])
        for d in info.drives:
            d.media = media.get(d.letter, "")
    info.power_guid, info.power_plan = power_plan()
    info.fresh_days = fresh_install_days(reg)
    return info


# ---------------------------------------------------------------- рекомендації

POWER_SAVER = "a1841308-3541-4fab-bc81-f71556f20b4a"


def recommendations(info, startup_enabled=None, pending_tweaks=0):
    """Список (рівень, текст, сторінка). Рівень: «warn», «info», «ok»."""
    recs = []
    for d in info.drives:
        if d.total and (d.free < 15 * GB or d.free / d.total < 0.10):
            recs.append(("warn", f"На диску {d.letter}: лишилось лише {human(d.free)} — очистіть сміття.",
                         "cleaner"))
    system = next((d for d in info.drives if d.letter + ":" == SYSTEM_DRIVE.upper()), None)
    if system and system.media == "HDD":
        recs.append(("info", "Windows стоїть на HDD. Перехід на SSD дасть найбільший приріст швидкості "
                             "з усіх можливих змін.", None))
    if startup_enabled is not None and startup_enabled > 10:
        recs.append(("warn", f"В автозапуску {startup_enabled} програм — це сповільнює вхід у Windows.",
                     "startup"))
    if pending_tweaks:
        recs.append(("info", f"Доступно рекомендованих оптимізацій: {pending_tweaks}.", "tweaks"))
    if info.uptime > 7 * 86400:
        recs.append(("warn", f"Комп'ютер працює без перезавантаження {duration(info.uptime)}. "
                             "Перезавантаження звільнить пам'ять і встановить оновлення.", None))
    if info.ram_used_pct >= 85:
        recs.append(("warn", f"Пам'ять заповнена на {info.ram_used_pct}%. Закрийте зайві програми "
                             "або вимкніть їх з автозапуску.", "startup"))
    if info.ram_total and info.ram_total < 7.5 * GB:
        recs.append(("info", f"Встановлено {human(info.ram_total)} пам'яті. Для сучасної Windows "
                             "комфортно від 8 ГБ, а для ігор від 16 ГБ.", None))
    if info.power_guid == POWER_SAVER:
        recs.append(("warn", "Увімкнено схему «Економія енергії» — вона сильно знижує швидкодію.", "tweaks"))
    if info.fresh_days is not None:
        when = "сьогодні" if info.fresh_days == 0 else f"{info.fresh_days} {plural(info.fresh_days, 'день', 'дні', 'днів')} тому"
        recs.insert(0, ("info", f"Windows встановлено {when}. Почніть з «Драйверів», далі — «Програми» та "
                                "«Екран і звук» (усі кроки — у картці «З чого почати» нижче).", "drivers"))
    if not recs:
        recs.append(("ok", "Усе гаразд — серйозних проблем не знайдено.", None))
    return recs
