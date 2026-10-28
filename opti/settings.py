"""Налаштування програми (settings.json у %LOCALAPPDATA%\\Opti)."""

import json
import os
import sys
import winreg

from .common import DATA_DIR, log
from .i18n import normalize as normalize_lang

DEFAULTS = {
    "theme": "dark",            # dark / light / system
    "accent": "brand",
    "animations": True,
    "language": "uk",           # мова інтерфейсу; невідома мова з файлу повертається до uk
    "tray": True,               # значок у треї
    "minimize_to_tray": True,   # закриття вікна ховає програму в трей
    "autostart": False,         # запуск разом з Windows (у треї)
    "auto_clean": "off",        # off / daily / weekly
    "last_auto_clean": 0,
    "low_disk_alert": True,
    "last_disk_alert": 0,
    "first_run_done": False,
    "run_as_admin": False,      # завжди запускати з правами адміністратора
    "autostart_cmd": "",        # команда, з якою зареєстровано автозапуск (щоб помітити переміщення exe)
    "game_mode": False,         # ігровий режим Opti
    "game_power": True,
    "game_priority": True,
    "game_background": True,
    "game_extra": [],           # додаткові exe, які вважати іграми
    "always_on_top": False,     # глобальна комбінація «активне вікно поверх усіх»
    "always_on_top_combo": "win+ctrl+t",
    "tray_hint_shown": False,
}

RUN_KEY = r"Software\Microsoft\Windows\CurrentVersion\Run"
RUN_NAME = "Opti"


class Settings:
    def __init__(self, path=None):
        self.path = path or os.path.join(DATA_DIR, "settings.json")
        self.data = dict(DEFAULTS)
        try:
            with open(self.path, encoding="utf-8") as f:
                stored = json.load(f)
            if isinstance(stored, dict):
                self.data.update({k: v for k, v in stored.items() if k in DEFAULTS})
        except (OSError, ValueError):
            pass
        self.data["language"] = normalize_lang(self.data.get("language"))

    def __getitem__(self, key):
        return self.data[key]

    def get(self, key, default=None):
        return self.data.get(key, default)

    def __setitem__(self, key, value):
        self.data[key] = value
        self.save()

    def save(self):
        if not self.path:
            return
        try:
            os.makedirs(os.path.dirname(self.path), exist_ok=True)
            tmp = self.path + ".tmp"
            with open(tmp, "w", encoding="utf-8") as f:
                json.dump(self.data, f, ensure_ascii=False, indent=2)
            os.replace(tmp, self.path)
        except OSError as e:
            log(f"Не вдалося зберегти налаштування: {e}")


def system_theme():
    """«light» або «dark» — як у налаштуваннях Windows."""
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER,
                            r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize") as k:
            return "light" if winreg.QueryValueEx(k, "AppsUseLightTheme")[0] else "dark"
    except OSError:
        return "dark"


def launch_parts(tray=True):
    """(програма, аргументи) для запуску Opti."""
    args = "--tray" if tray else ""
    if getattr(sys, "frozen", False):
        return sys.executable, args
    exe = sys.executable
    pythonw = os.path.join(os.path.dirname(exe), "pythonw.exe")
    script = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "opti.py")
    return (pythonw if os.path.exists(pythonw) else exe), f'"{script}" {args}'.strip()


def launch_command(tray=True):
    """Команда запуску Opti (для автозапуску з Windows)."""
    exe, args = launch_parts(tray)
    return f'"{exe}" {args}'.strip()


TASK_PATH, TASK_NAME = "\\Opti\\", "Opti"


def _quote(text):
    return "'" + text.replace("'", "''") + "'"


def _task_register_script():
    exe, args = launch_parts()
    return ('$u = "$env:USERDOMAIN\\$env:USERNAME"; '
            f"$a = New-ScheduledTaskAction -Execute {_quote(exe)} -Argument {_quote(args)}; "
            "$t = New-ScheduledTaskTrigger -AtLogOn -User $u; "
            "$p = New-ScheduledTaskPrincipal -UserId $u -LogonType Interactive -RunLevel Highest; "
            "$s = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries "
            "-ExecutionTimeLimit ([TimeSpan]::Zero); "
            f"Register-ScheduledTask -TaskPath {_quote(TASK_PATH)} -TaskName {_quote(TASK_NAME)} -Action $a "
            "-Trigger $t -Principal $p -Settings $s -Force -Description 'Opti: запуск у треї' | Out-Null")


def _task_remove_script():
    return (f"Unregister-ScheduledTask -TaskPath {_quote(TASK_PATH)} -TaskName {_quote(TASK_NAME)} "
            "-Confirm:$false -ErrorAction SilentlyContinue")


def _run_admin_ps(script):
    """PowerShell з правами адміністратора: напряму, якщо вони вже є, інакше — через запит UAC."""
    from .common import is_admin, run_ps, run_ps_elevated
    if is_admin():
        code, _ = run_ps("try { " + script + "; exit 0 } catch { exit 5 }", timeout=60)
        return code
    return run_ps_elevated("try { " + script + "; exit 0 } catch { exit 5 }")


def set_autostart(reg, enabled, elevated=False, had_task=False):
    """Вмикає/вимикає запуск Opti разом з Windows. Повертає True, якщо вдалося.

    elevated=True — через Планувальник із найвищими правами: Opti стартує адміністратором без запиту UAC.
    had_task — чи було раніше зареєстроване завдання (тоді його треба прибрати).
    """
    reg.delete("HKCU", RUN_KEY, RUN_NAME)
    if had_task and not (enabled and elevated):
        # Успіх — лише код 0. None = відмова від UAC, 5 = помилка PowerShell,
        # -1 = таймаут: у всіх цих випадках завдання лишається зареєстрованим.
        if _run_admin_ps(_task_remove_script()) != 0:
            return False
    if enabled and elevated:
        code = _run_admin_ps(_task_register_script())
        if code != 0:
            return False
    elif enabled:
        reg.write("HKCU", RUN_KEY, RUN_NAME, winreg.REG_SZ, launch_command())
    log(f"Автозапуск Opti {'увімкнено' if enabled else 'вимкнено'}" + (" (Планувальник, адміністратор)" if
                                                                      enabled and elevated else ""))
    return True


def autostart_enabled(reg, settings=None):
    if reg.read("HKCU", RUN_KEY, RUN_NAME) is not None:
        return True
    return bool(settings and settings["autostart"] and settings["run_as_admin"])


def _target_missing(command):
    """Чи зник файл, на який вказує команда автозапуску (exe перемістили або видалили)."""
    from .startup import exe_from_command
    exe = exe_from_command(command or "")
    return bool(exe) and not os.path.isfile(exe)


def heal_autostart(reg, settings):
    """Якщо exe перемістили, оновлює запис автозапуску. Повертає текст для сповіщення або None.

    Лише коли файл за старим шляхом зник: інша копія Opti (наприклад, запуск із вихідного коду) не має
    перехоплювати автозапуск у тієї, що встановлена.
    """
    current = launch_command()
    entry = reg.read("HKCU", RUN_KEY, RUN_NAME)
    if entry is not None and str(entry[1]) != current and _target_missing(str(entry[1])):
        reg.write("HKCU", RUN_KEY, RUN_NAME, winreg.REG_SZ, current)
        settings["autostart_cmd"] = current
        log("Автозапуск Opti: оновлено шлях до програми")
        return "Opti переміщено — шлях в автозапуску оновлено"
    if (settings["autostart"] and settings["run_as_admin"] and settings["autostart_cmd"] not in ("", current)
            and _target_missing(settings["autostart_cmd"])):
        from .common import is_admin
        if is_admin() and _run_admin_ps(_task_register_script()) == 0:
            settings["autostart_cmd"] = current
            log("Автозапуск Opti (Планувальник): оновлено шлях до програми")
            return "Opti переміщено — завдання автозапуску оновлено"
        return "Opti переміщено — увімкніть автозапуск у Налаштуваннях ще раз, щоб оновити шлях"
    return None
