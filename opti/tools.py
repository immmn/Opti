"""Вбудовані інструменти Windows."""

import subprocess
from dataclasses import dataclass
from typing import Callable, Optional

from .common import CREATE_NO_WINDOW, log, open_admin_console, run, shell_open
from .i18n import t as tr


@dataclass
class Tool:
    id: str
    name: str
    desc: str
    action: Callable[[], Optional[str]]  # повертає текст результату або None
    admin_console: bool = False           # відкриває окреме вікно адміністратора
    duration: str = ""

    @property
    def localized_name(self):
        """Назва інструмента поточною мовою (ключ «tools.<id>.name»)."""
        return tr("tools." + self.id + ".name", self.name)

    @property
    def localized_desc(self):
        """Опис інструмента поточною мовою (ключ «tools.<id>.desc»)."""
        return tr("tools." + self.id + ".desc", self.desc)

    @property
    def localized_duration(self):
        """Оцінна тривалість — переклад не потребує, але ключ дає змогу локалізувати."""
        return tr("tools." + self.id + ".duration", self.duration) if self.duration else ""


def _console(title_key, command):
    def action():
        if not open_admin_console(tr(title_key), command):
            return tr("tools.cancelled")
        log(f"Запущено: {command}")
        return tr("tools.console_opened")
    return action


def flush_dns():
    code, out = run(["ipconfig", "/flushdns"])
    log("Очищено DNS-кеш")
    return tr("tools.dns_done") if code == 0 else tr("tools.error", text=out.strip())


def restart_explorer():
    run(["taskkill", "/f", "/im", "explorer.exe"])
    subprocess.Popen(["explorer.exe"], creationflags=CREATE_NO_WINDOW)
    log("Перезапущено провідник")
    return tr("tools.explorer_done")


def _open(target, params=None):
    def action():
        shell_open(target, params)
        return None
    return action


MAINTENANCE = [  # перезапуск графічного драйвера — окрема картка, див. gpu.py
    Tool("sfc", "Перевірка системних файлів",
         "Шукає пошкоджені файли Windows і відновлює їх (sfc /scannow).",
         _console("tools.sfc.name", "sfc /scannow"), True, "10–20 хв"),
    Tool("dism", "Відновлення образу Windows",
         "Лагодить сховище, з якого SFC бере справні файли. Запускайте, якщо SFC не допоміг. Потрібен інтернет.",
         _console("tools.dism.name", "DISM /Online /Cleanup-Image /RestoreHealth"), True, "10–30 хв"),
    Tool("components", "Очищення старих компонентів",
         "Видаляє застарілі версії системних файлів після оновлень (WinSxS). Часто звільняє кілька ГБ.",
         _console("tools.components.name", "DISM /Online /Cleanup-Image /StartComponentCleanup"), True, "5–15 хв"),
    Tool("defrag", "Оптимізація дисків",
         "Для SSD — TRIM, для HDD — дефрагментація. Windows сама обирає потрібне.",
         _console("tools.defrag.name", "defrag /C /O /U /V"), True, "1–60 хв"),
    Tool("dns", "Очистити DNS-кеш",
         "Допомагає, коли сайти не відкриваються або відкриваються старі версії.", flush_dns),
    Tool("netfix", "Виправити мережу",
         "Скидає DNS-кеш, Winsock і налаштування IP — допомагає, коли інтернет зник або працює дивно після "
         "«оптимізаторів». Прискорення не дає. Потрібне перезавантаження; статичну IP-адресу, якщо вона "
         "є, краще записати заздалегідь.",
         _console("tools.netfix.name", "chcp 65001 >nul & ipconfig /flushdns & netsh winsock reset & "
                  "netsh int ip reset & echo. & echo Готово. Перезавантажте ПК, щоб завершити."), True, "1 хв"),
    Tool("explorer", "Перезапустити провідник",
         "Оновлює панель завдань і «Пуск», наприклад після змін в «Оптимізації».", restart_explorer),
]

SHORTCUTS = [
    Tool("taskmgr", "Диспетчер завдань", "Процеси, навантаження, автозапуск.", _open("taskmgr.exe")),
    Tool("cleanmgr", "Очищення диска", "Стандартне очищення Windows.", _open("cleanmgr.exe")),
    Tool("rstrui", "Відновлення системи", "Повернення до точки відновлення.", _open("rstrui.exe")),
    Tool("apps", "Встановлені програми", "Видалення непотрібних програм.", _open("ms-settings:appsfeatures")),
    Tool("storage", "Пам'ять пристрою", "Налаштування сховища та Контроль пам'яті.", _open("ms-settings:storagesense")),
    Tool("resmon", "Монітор ресурсів", "Детально: диск, мережа, пам'ять.", _open("resmon.exe")),
]
