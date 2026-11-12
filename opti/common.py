"""Спільні утиліти: права адміністратора, запуск команд, журнал, форматування."""

import base64
import ctypes
import os
import shutil
import subprocess
import sys
import time
from ctypes import wintypes

from . import i18n

DATA_DIR = os.path.join(os.environ.get("LOCALAPPDATA") or os.path.expanduser("~"), "Opti")
LOG_PATH = os.path.join(DATA_DIR, "opti.log")
CREATE_NO_WINDOW = 0x08000000  # консольні команди не відкривають вікно


def is_admin():
    try:
        return bool(ctypes.windll.shell32.IsUserAnAdmin())
    except Exception:
        return False


def log(message):
    try:
        os.makedirs(DATA_DIR, exist_ok=True)
        with open(LOG_PATH, "a", encoding="utf-8") as f:
            f.write(time.strftime("%Y-%m-%d %H:%M:%S  ") + message + "\n")
    except OSError:
        pass


# ---------------------------------------------------------------- legacy VPN cleanup
# Після видалення VPN-модуля старі версії могли залишити систему в застосованому
# стані (проксі, DNS, правила брандмауера). Ця функція один раз відновлює їх
# за маркерами в backup.json і видаляє маркери. Ідемпотентна.

_LEGACY_VPN_RULE_PREFIX = "OptiVPN_KillSwitch"


def _legacy_write_proxy(values):
    import winreg
    view = getattr(winreg, "KEY_WOW64_64KEY", 0)
    with winreg.CreateKeyEx(winreg.HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Internet Settings",
                            0, winreg.KEY_SET_VALUE | view) as k:
        for name in ("ProxyEnable", "ProxyServer", "ProxyOverride"):
            if name in values:
                winreg.SetValueEx(k, name, 0, winreg.REG_SZ, str(values[name]))


def _legacy_reset_dns():
    code, out = run(["netsh", "interface", "show", "interface"], timeout=15)
    if code != 0:
        return
    for line in out.splitlines():
        parts = line.split()
        if len(parts) >= 4 and parts[0].isdigit():
            name = " ".join(parts[4:])
            if name and name != "Loopback Pseudo-Interface 1":
                run(["netsh", "interface", "ip", "set", "dns", f"name={name}", "dhcp"], timeout=15)


def _legacy_write_dns(servers):
    if not servers:
        _legacy_reset_dns()
        return
    code, out = run(["netsh", "interface", "show", "interface"], timeout=15)
    if code != 0:
        return
    adapters = []
    for line in out.splitlines():
        parts = line.split()
        if len(parts) >= 4 and parts[0].isdigit():
            name = " ".join(parts[4:])
            if name and name != "Loopback Pseudo-Interface 1":
                adapters.append(name)
    if not adapters:
        return
    for adapter in adapters:
        run(["netsh", "interface", "ip", "set", "dns", f"name={adapter}", "static", servers[0]], timeout=15)
        for i, srv in enumerate(servers[1:], 2):
            run(["netsh", "interface", "ip", "add", "dns", f"name={adapter}", srv, f"index={i}"], timeout=15)


def _legacy_delete_rules():
    code, out = run(["netsh", "advfirewall", "firewall", "show", "rule", "name=all", "verbose"], timeout=30)
    if code != 0:
        return 0
    names = []
    for line in out.splitlines():
        if "Rule Name:" in line:
            name = line.split("Rule Name:", 1)[1].strip()
            if name.startswith(_LEGACY_VPN_RULE_PREFIX) and name not in names:
                names.append(name)
    for name in names:
        run(["netsh", "advfirewall", "firewall", "delete", "rule", f"name={name}"], timeout=30)
    return len(names)


def cleanup_legacy_vpn(backup):
    """Одноразове очищення legacy-стану VPN. Ідемпотентне, не кидає винятків."""
    if backup is None:
        return
    PROXY_KEY = "vpn_proxy"
    DNS_KEY = "vpn_dns"
    KILL_KEY = "vpn_kill"
    try:
        saved = backup.get(PROXY_KEY)
        if saved is not None or backup.has(PROXY_KEY):
            if isinstance(saved, dict):
                _legacy_write_proxy({
                    "ProxyEnable": saved.get("enable", ""),
                    "ProxyServer": saved.get("server", ""),
                    "ProxyOverride": saved.get("override", ""),
                })
            backup.remove(PROXY_KEY)
    except Exception as e:
        log(f"Legacy VPN cleanup proxy: {e}")
    try:
        if backup.has(DNS_KEY):
            dns = backup.get(DNS_KEY)
            if dns:
                _legacy_write_dns(list(dns))
            else:
                _legacy_reset_dns()
            backup.remove(DNS_KEY)
        elif backup.has(DNS_KEY):
            _legacy_reset_dns()
            backup.remove(DNS_KEY)
    except Exception as e:
        log(f"Legacy VPN cleanup dns: {e}")
    try:
        if backup.has(KILL_KEY):
            _legacy_delete_rules()
            backup.remove(KILL_KEY)
    except Exception as e:
        log(f"Legacy VPN cleanup kill: {e}")


def _oem_encoding():
    try:
        return f"cp{ctypes.windll.kernel32.GetOEMCP()}"
    except Exception:
        return "utf-8"


def run(args, timeout=120):
    """Запускає консольну програму без вікна. Повертає (код_виходу, вивід)."""
    try:
        p = subprocess.run(args, capture_output=True, timeout=timeout, creationflags=CREATE_NO_WINDOW)
    except (OSError, subprocess.TimeoutExpired) as e:
        return -1, str(e)
    return p.returncode, (p.stdout + p.stderr).decode(_oem_encoding(), "replace")


def run_ps(script, timeout=120):
    """Виконує команду PowerShell, вивід у UTF-8."""
    args = ["powershell", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command",
            "[Console]::OutputEncoding=[Text.Encoding]::UTF8; " + script]
    try:
        p = subprocess.run(args, capture_output=True, timeout=timeout, creationflags=CREATE_NO_WINDOW)
    except (OSError, subprocess.TimeoutExpired) as e:
        return -1, str(e)
    return p.returncode, (p.stdout + p.stderr).decode("utf-8", "replace")


def relaunch_as_admin(args=()):
    """Перезапускає програму з правами адміністратора (з'явиться запит UAC)."""
    extra = " ".join(f'"{a}"' for a in args)
    if getattr(sys, "frozen", False):
        params = extra
    else:
        params = f'"{os.path.abspath(sys.argv[0])}" {extra}'.strip()
    return ctypes.windll.shell32.ShellExecuteW(None, "runas", sys.executable, params, None, 1) > 32


class SHELLEXECUTEINFOW(ctypes.Structure):
    _fields_ = [("cbSize", wintypes.DWORD), ("fMask", wintypes.ULONG), ("hwnd", wintypes.HWND),
                ("lpVerb", wintypes.LPCWSTR), ("lpFile", wintypes.LPCWSTR),
                ("lpParameters", wintypes.LPCWSTR), ("lpDirectory", wintypes.LPCWSTR),
                ("nShow", ctypes.c_int), ("hInstApp", wintypes.HINSTANCE), ("lpIDList", ctypes.c_void_p),
                ("lpClass", wintypes.LPCWSTR), ("hkeyClass", wintypes.HKEY), ("dwHotKey", wintypes.DWORD),
                ("hIconOrMonitor", wintypes.HANDLE), ("hProcess", wintypes.HANDLE)]


SEE_MASK_NOCLOSEPROCESS, SEE_MASK_NOASYNC = 0x40, 0x100


def run_elevated(exe, params, timeout_ms=180_000):
    """Запускає програму з правами адміністратора (запит UAC), чекає завершення.

    Повертає код виходу або None, якщо користувач відмовився в UAC.
    """
    shell32, kernel32 = ctypes.windll.shell32, ctypes.windll.kernel32
    shell32.ShellExecuteExW.argtypes = [ctypes.POINTER(SHELLEXECUTEINFOW)]
    kernel32.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
    kernel32.GetExitCodeProcess.argtypes = [wintypes.HANDLE, ctypes.POINTER(wintypes.DWORD)]
    kernel32.CloseHandle.argtypes = [wintypes.HANDLE]

    info = SHELLEXECUTEINFOW()
    info.cbSize = ctypes.sizeof(info)
    info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC
    info.lpVerb = "runas"
    info.lpFile = exe
    info.lpParameters = params
    info.nShow = 0  # приховане вікно
    if not shell32.ShellExecuteExW(ctypes.byref(info)) or not info.hProcess:
        return None
    try:
        kernel32.WaitForSingleObject(info.hProcess, timeout_ms)
        code = wintypes.DWORD()
        kernel32.GetExitCodeProcess(info.hProcess, ctypes.byref(code))
        return code.value
    finally:
        kernel32.CloseHandle(info.hProcess)


def run_ps_elevated(script, timeout_ms=180_000):
    """Виконує PowerShell-команду з правами адміністратора (запит UAC). Повертає код або None."""
    encoded = base64.b64encode(script.encode("utf-16-le")).decode("ascii")
    return run_elevated("powershell.exe", f"-NoProfile -NonInteractive -ExecutionPolicy Bypass "
                        f"-WindowStyle Hidden -EncodedCommand {encoded}", timeout_ms)


def open_admin_console(title, command):
    """Відкриває вікно консолі адміністратора, яке виконує команду й лишається відкритим."""
    verb = "open" if is_admin() else "runas"
    params = f'/k title {title} & {command}'
    return ctypes.windll.shell32.ShellExecuteW(None, verb, "cmd.exe", params, None, 1) > 32


def shell_open(target, params=None):
    return ctypes.windll.shell32.ShellExecuteW(None, "open", target, params, None, 1) > 32


def splash_windows():
    """HWND видимих заставок PyInstaller (вікна Tk із типовим заголовком 'tk')."""
    import ctypes
    from ctypes import wintypes

    user32 = ctypes.windll.user32
    enum_proc = ctypes.WINFUNCTYPE(ctypes.c_bool, wintypes.HWND, wintypes.LPARAM)
    found = []

    def cb(hwnd, _):
        cls = ctypes.create_unicode_buffer(64)
        user32.GetClassNameW(hwnd, cls, 64)
        if cls.value != "TkTopLevel":
            return True
        title = ctypes.create_unicode_buffer(64)
        user32.GetWindowTextW(hwnd, title, 64)
        if title.value == "tk" and user32.IsWindowVisible(hwnd):
            found.append(hwnd)
        return True

    user32.EnumWindows(enum_proc(cb), 0)
    return found


def wait_for_new_splash(before, timeout=1.2, poll=0.02):
    """Чекає, поки зʼявиться нова заставка — такої, якої не було в списку before.

    Коли програма перезапускається з правами адміністратора, показуються
    дві заставки: спершу в поточній копії, потім у копії з правами. Якщо
    перша зникне раніше, ніж зʼявиться друга, користувач на мить побачить
    порожній стіл — заставка зʼявляється «ривками». Тому першу затримуємо,
    поки друга не встане (вона того самого розміру й у тому самому місці,
    тож перекриття не видно).
    """
    known = set(before)
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if set(splash_windows()) - known:
            return True
        time.sleep(poll)
    return False


def close_splash():
    """Прибирає екран завантаження (його показує завантажувач Opti.exe, поки розпаковує програму)."""
    try:
        import pyi_splash  # є лише в зібраному exe
        pyi_splash.close()
    except Exception:
        pass


def resource_path(name):
    """Шлях до файлу, що лежить поруч із програмою (або всередині exe)."""
    base = getattr(sys, "_MEIPASS", os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    return os.path.join(base, name)


UNIT_KEYS = ("size.b", "size.kb", "size.mb", "size.gb", "size.tb")  # одиниці розміру, за порядком зростання


def human(n):
    """Розмір людиничитабельно: 1.2 МБ. Одиниці беруться зі словника поточної мови."""
    units = [i18n.t(key) for key in UNIT_KEYS]
    for i, unit in enumerate(units):
        if n < 1024 or i == len(units) - 1:
            return f"{n:.0f} {unit}" if i == 0 else f"{n:.1f} {unit}"
        n /= 1024


def plural(n, one, few, many):
    """Українська множина: 1 файл, 2 файли, 5 файлів."""
    if n % 10 == 1 and n % 100 != 11:
        return one
    if 2 <= n % 10 <= 4 and not 12 <= n % 100 <= 14:
        return few
    return many


def files_word(n):
    """Українське правило множини для файлу; в іншій мові — просто «files»."""
    return i18n.plural(n, "count.file.one", "count.file.few", "count.file.many")


def items_word(n):
    """Те саме для об'єктів кошика."""
    return i18n.plural(n, "count.item.one", "count.item.few", "count.item.many")


def ago(days):
    """«5 днів тому», «3 місяці тому», «2 роки тому»."""
    days = int(days)
    if days < 60:
        word = i18n.plural(days, "count.day.one", "count.day.few", "count.day.many")
        return f"{days} {word} {i18n.t('unit.ago')}"
    if days < 365:
        months = days // 30
        word = i18n.plural(months, "count.month.one", "count.month.few", "count.month.many")
        return f"{months} {word} {i18n.t('unit.ago')}"
    years = days // 365
    word = i18n.plural(years, "count.year.one", "count.year.few", "count.year.many")
    return f"{years} {word} {i18n.t('unit.ago')}"


# Диск, на якому стоїть Windows: «C:» або інший
SYSTEM_DRIVE = (os.environ.get("SystemDrive") or "C:").rstrip("\\")
SYSTEM_ROOT = SYSTEM_DRIVE + "\\"


def free_space(drive=SYSTEM_ROOT):
    try:
        return shutil.disk_usage(drive).free
    except OSError:
        return 0


def duration(seconds):
    """«2 дні 3 год», «5 хв». Одиниці беруться зі словника поточної мови."""
    days, rest = divmod(int(seconds), 86400)
    hours, rest = divmod(rest, 3600)
    minutes = rest // 60
    day_word = i18n.plural(days, "count.day.one", "count.day.few", "count.day.many")
    if days:
        return f"{days} {day_word} {hours} {i18n.t('unit.hour')}"
    if hours:
        return f"{hours} {i18n.t('unit.hour')} {minutes} {i18n.t('unit.minute')}"
    return f"{minutes} {i18n.t('unit.minute')}"
