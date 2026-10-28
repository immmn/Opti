"""Встановлення Opti без стороннього інсталятора і видалення.

Встановлення — для поточного користувача, без прав адміністратора:
копія в %LOCALAPPDATA%\\Programs\\Opti, ярлики в «Пуску» (і на робочому столі), запис у «Програмах».
"""

import os
import shutil
import subprocess
import sys
import winreg

from . import APP_NAME, VERSION
from .common import CREATE_NO_WINDOW, log, run_ps

INSTALL_DIR = os.path.join(os.environ.get("LOCALAPPDATA") or os.path.expanduser("~"), "Programs", "Opti")
INSTALLED_EXE = os.path.join(INSTALL_DIR, "Opti.exe")
UNINSTALL_KEY = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Opti"
RUN_KEY = r"Software\Microsoft\Windows\CurrentVersion\Run"
DETACHED_PROCESS = 0x00000008

# Ярлики: «Пуск» і робочий стіл (шлях до нього беремо в Windows — він буває перенесений в OneDrive)
_LINKS_PS = ("$start = Join-Path ([Environment]::GetFolderPath('Programs')) 'Opti.lnk'; "
             "$desk = Join-Path ([Environment]::GetFolderPath('Desktop')) 'Opti.lnk'; ")


def _q(text):
    return "'" + text.replace("'", "''") + "'"


def can_install():
    """Встановлюється лише зібраний Opti.exe (не запуск із вихідного коду)."""
    return bool(getattr(sys, "frozen", False))


def _same(a, b):
    return os.path.normcase(os.path.abspath(a)) == os.path.normcase(os.path.abspath(b))


def running_installed(exe=None):
    return _same(exe or sys.executable, INSTALLED_EXE)


def installed_version(reg):
    """Версія встановленої Opti або None."""
    r = reg.read("HKCU", UNINSTALL_KEY, "DisplayVersion")
    return str(r[1]) if r and os.path.isfile(INSTALLED_EXE) else None


def is_installed(reg):
    return reg.read("HKCU", UNINSTALL_KEY, "DisplayName") is not None and os.path.isfile(INSTALLED_EXE)


def _copy_exe(source):
    os.makedirs(INSTALL_DIR, exist_ok=True)
    if os.path.exists(INSTALLED_EXE):
        try:
            os.remove(INSTALLED_EXE)
        except OSError:
            # запущений exe не можна перезаписати, але можна перейменувати; Opti.old.exe прибирається при старті
            old = os.path.join(INSTALL_DIR, "Opti.old.exe")
            if os.path.exists(old):
                os.remove(old)
            os.rename(INSTALLED_EXE, old)
    tmp = INSTALLED_EXE + ".new"
    shutil.copy2(source, tmp)
    os.replace(tmp, INSTALLED_EXE)


def shortcuts_script(desktop):
    targets = "@($start, $desk)" if desktop else "@($start)"
    return (_LINKS_PS + "$sh = New-Object -ComObject WScript.Shell; "
            f"foreach ($p in {targets}) {{ $l = $sh.CreateShortcut($p); $l.TargetPath = {_q(INSTALLED_EXE)}; "
            f"$l.WorkingDirectory = {_q(INSTALL_DIR)}; $l.IconLocation = {_q(INSTALLED_EXE + ',0')}; "
            "$l.Description = 'Оптимізація та очищення Windows'; $l.Save() }")


def remove_shortcuts_script():
    return _LINKS_PS + "Remove-Item -LiteralPath $start, $desk -Force -ErrorAction SilentlyContinue"


def uninstall_values(size_bytes):
    """Значення для запису в «Програмах і компонентах» (ім'я, тип, значення)."""
    return [("DisplayName", winreg.REG_SZ, APP_NAME), ("DisplayVersion", winreg.REG_SZ, VERSION),
            ("Publisher", winreg.REG_SZ, APP_NAME), ("DisplayIcon", winreg.REG_SZ, INSTALLED_EXE + ",0"),
            ("InstallLocation", winreg.REG_SZ, INSTALL_DIR),
            ("UninstallString", winreg.REG_SZ, f'"{INSTALLED_EXE}" --uninstall'),
            ("NoModify", winreg.REG_DWORD, 1), ("NoRepair", winreg.REG_DWORD, 1),
            ("EstimatedSize", winreg.REG_DWORD, max(1, size_bytes // 1024))]


def install(reg, desktop=True, source=None, runner=run_ps):
    """Копіює exe, створює ярлики й запис у «Програмах». Повертає (успіх, текст)."""
    source = source or sys.executable
    if not _same(source, INSTALLED_EXE):
        try:
            _copy_exe(source)
        except OSError as e:
            # файл зайнятий антивірусом або запущеною копією — це не виняток, а повідомлення
            return False, f"не вдалося записати програму ({e})"
    code, out = runner(shortcuts_script(desktop), timeout=60)
    for name, typ, value in uninstall_values(os.path.getsize(INSTALLED_EXE)):
        reg.write("HKCU", UNINSTALL_KEY, name, typ, value)
    # автозапуск через реєстр переводимо на встановлену копію (через Планувальник — оновить heal_autostart)
    if reg.read("HKCU", RUN_KEY, "Opti") is not None:
        reg.write("HKCU", RUN_KEY, "Opti", winreg.REG_SZ, f'"{INSTALLED_EXE}" --tray')
    log(f"Opti встановлено в {INSTALL_DIR}")
    if code != 0:
        return False, "Opti скопійовано, але ярлики створити не вдалося"
    return True, f"Opti встановлено в {INSTALL_DIR}"


def schedule_delete(path):
    """Видаляє теку через кілька секунд після виходу Opti (свій exe, поки працює, видалити не можна)."""
    path = os.path.abspath(path)
    allowed = {os.path.normcase(INSTALL_DIR)}
    from .common import DATA_DIR
    allowed.add(os.path.normcase(os.path.abspath(DATA_DIR)))
    if os.path.normcase(path) not in allowed:  # захист від помилки: видаляємо лише теки Opti
        raise ValueError(path)
    subprocess.Popen(["cmd.exe", "/c", f'ping 127.0.0.1 -n 4 >nul & rmdir /s /q "{path}"'],
                     creationflags=CREATE_NO_WINDOW | DETACHED_PROCESS, close_fds=True)


def uninstall(reg, runner=run_ps, remove_files=True):
    """Прибирає ярлики, запис у «Програмах», автозапуск через реєстр і (після виходу) теку програми."""
    runner(remove_shortcuts_script(), timeout=60)
    reg.delete_tree("HKCU", UNINSTALL_KEY)
    entry = reg.read("HKCU", RUN_KEY, "Opti")
    if entry is not None and INSTALL_DIR.lower() in str(entry[1]).lower():
        reg.delete("HKCU", RUN_KEY, "Opti")
    if remove_files and os.path.isdir(INSTALL_DIR):
        schedule_delete(INSTALL_DIR)
    log("Opti видалено")
