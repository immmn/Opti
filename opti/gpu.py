"""Перезапуск графічного драйвера та керування автоперезапуском після входу в Windows.

Повний перезапуск і автоперезапуск виконує скрипт gpu-autorestart/GpuAutoRestart.ps1 —
той самий, що працює окремо від Opti. Програма лише запускає його з потрібною командою.
"""

import ctypes
import json
import os

from .common import log, resource_path, run_elevated

SCRIPT = resource_path(os.path.join("gpu-autorestart", "GpuAutoRestart.ps1"))
DATA_DIR = os.path.join(os.environ.get("ProgramData", r"C:\ProgramData"), "Opti")
STATE_FILE = os.path.join(DATA_DIR, "gpu-autorestart.json")
LOG_FILE = os.path.join(DATA_DIR, "gpu-restart.log")

VK_LWIN, VK_CONTROL, VK_SHIFT, VK_B = 0x5B, 0x11, 0x10, 0x42
KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP = 0x1, 0x2


def quick_restart():
    """Win+Ctrl+Shift+B — системна комбінація Windows, що скидає графічну підсистему.

    Не потребує прав адміністратора, програми не закриваються, екран блимає на мить.
    """
    user32 = ctypes.windll.user32
    user32.keybd_event(VK_LWIN, 0, KEYEVENTF_EXTENDEDKEY, 0)
    for vk in (VK_CONTROL, VK_SHIFT, VK_B):
        user32.keybd_event(vk, 0, 0, 0)
    for vk in (VK_B, VK_SHIFT, VK_CONTROL):
        user32.keybd_event(vk, 0, KEYEVENTF_KEYUP, 0)
    user32.keybd_event(VK_LWIN, 0, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP, 0)
    log("Швидкий перезапуск графічного драйвера (Win+Ctrl+Shift+B)")


def script_params(action, delay=None):
    params = f'-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File "{SCRIPT}" -Action {action}'
    if delay is not None:
        params += f" -Delay {int(delay)}"
    return params


def run_script(action, delay=None):
    return run_elevated("powershell.exe", script_params(action, delay))


def full_restart():
    """Справжній перезапуск драйвера (pnputil). Повертає (успіх, повідомлення)."""
    code = run_script("RestartNow")
    if code is None:
        return False, "Скасовано"
    if code == 0:
        return True, "Графічний драйвер перезапущено"
    return False, f"Не вдалося перезапустити (код {code}). Подробиці в журналі."


def set_autorestart(enabled, delay=15):
    code = run_script("Enable" if enabled else "Disable", delay if enabled else None)
    if code is None:
        return False, "Скасовано"
    if code == 0:
        return True, "Автоперезапуск увімкнено" if enabled else "Автоперезапуск вимкнено"
    return False, f"Помилка (код {code})"


def remove_autorestart():
    code = run_script("Remove")
    if code is None:
        return False, "Скасовано"
    return code == 0, "Автоперезапуск видалено" if code == 0 else f"Помилка (код {code})"


# ---------------------------------------------------------------- стан

def read_state(path=STATE_FILE):
    """{'enabled': bool, 'delay': int} або None, якщо не встановлено."""
    try:
        with open(path, encoding="utf-8-sig") as f:
            data = json.load(f)
        if not isinstance(data, dict):
            return None  # масив/null — не наш формат
        return {"enabled": bool(data.get("enabled")), "delay": int(data.get("delay", 15))}
    except (OSError, ValueError, TypeError):
        return None


def last_log_lines(n=3, path=LOG_FILE):
    try:
        with open(path, encoding="utf-8-sig", errors="replace") as f:
            return [line.rstrip() for line in f.readlines()[-n:] if line.strip()]
    except OSError:
        return []
