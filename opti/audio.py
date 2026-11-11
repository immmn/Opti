"""Профілі еквалайзера від Opti для Equalizer APO.

Equalizer APO читає config.txt і сам перечитує його після кожної зміни — звук змінюється одразу.
Opti кладе свій профіль у opti-preset.txt і підключає його з config.txt; попередній config.txt
(наприклад, від Peace) зберігається в config.before-opti.txt і повертається кнопкою «Вимкнути».
"""

import os
import shutil

from .common import log, run_ps_elevated

SITE = "https://sourceforge.net/projects/equalizerapo/"
PEACE_SITE = "https://sourceforge.net/projects/peace-equalizer-apo-extension/"
PRESET_FILE = "opti-preset.txt"
BACKUP_FILE = "config.before-opti.txt"
CONFIG_FILE = "config.txt"
MARKER = "# Opti: "

# (ключ, назва, опис, фільтри). Підсилення компенсується Preamp, щоб не було перевантаження (хрипу).
PRESETS = [
    ("flat", "Рівний", "Без змін — чистий звук пристрою", "Preamp: 0 dB\n"),
    ("steps", "Ігри — кроки", "Чіткіші кроки й постріли, менше гулу вибухів",
     "Preamp: -6 dB\n"
     "Filter: ON LSC Fc 100 Hz Gain -3 dB Q 0.71\n"
     "Filter: ON PK Fc 2500 Hz Gain 4 dB Q 1.2\n"
     "Filter: ON PK Fc 4500 Hz Gain 3 dB Q 1.5\n"
     "Filter: ON HSC Fc 10000 Hz Gain 1 dB Q 0.71\n"),
    ("voice", "Діалоги", "Розбірливіші голоси у фільмах, стрімах і дзвінках",
     "Preamp: -4 dB\n"
     "Filter: ON LSC Fc 120 Hz Gain -4 dB Q 0.71\n"
     "Filter: ON PK Fc 250 Hz Gain -2 dB Q 1.0\n"
     "Filter: ON PK Fc 1000 Hz Gain 1 dB Q 1.0\n"
     "Filter: ON PK Fc 2500 Hz Gain 3 dB Q 1.0\n"),
    ("bass", "Бас", "Більше низьких частот для музики й фільмів",
     "Preamp: -6 dB\n"
     "Filter: ON LSC Fc 105 Hz Gain 6 dB Q 0.71\n"),
    ("music", "Музика", "Яскравіші верхи й щільніший бас («V-подібний»)",
     "Preamp: -5 dB\n"
     "Filter: ON LSC Fc 105 Hz Gain 4 dB Q 0.71\n"
     "Filter: ON PK Fc 1000 Hz Gain -2 dB Q 0.8\n"
     "Filter: ON HSC Fc 8000 Hz Gain 3 dB Q 0.71\n"),
]
PRESET_BY_KEY = {p[0]: p for p in PRESETS}


def config_dir(reg):
    """Тека config Equalizer APO або None, якщо його не встановлено."""
    for key in (r"SOFTWARE\EqualizerAPO", r"SOFTWARE\WOW6432Node\EqualizerAPO"):
        for name in ("ConfigPath", "InstallPath"):
            r = reg.read("HKLM", key, name)
            if r and r[1]:
                path = str(r[1]) if name == "ConfigPath" else os.path.join(str(r[1]), "config")
                if os.path.isdir(path):
                    return path
    default = os.path.join(os.environ.get("ProgramFiles", r"C:\Program Files"), "EqualizerAPO", "config")
    return default if os.path.isdir(default) else None


def preset_text(key):
    _, name, _, filters = PRESET_BY_KEY[key]
    return f"{MARKER}{key}\n# {name} — профіль Opti. Змінюйте в Opti: «Екран і звук» → «Еквалайзер».\n{filters}"


def config_text():
    return (f"# Цим файлом керує Opti. Попередні налаштування — у {BACKUP_FILE}; кнопка «Вимкнути» в Opti "
            f"їх поверне.\nInclude: {PRESET_FILE}\n")


def current(folder):
    """Ключ активного профілю Opti або None (Opti не керує еквалайзером)."""
    try:
        with open(os.path.join(folder, CONFIG_FILE), encoding="utf-8-sig") as f:
            if f"Include: {PRESET_FILE}" not in f.read():
                return None
        with open(os.path.join(folder, PRESET_FILE), encoding="utf-8-sig") as f:
            first = f.readline().strip()
    except OSError:
        return None
    key = first[len(MARKER):] if first.startswith(MARKER) else None
    return key if key in PRESET_BY_KEY else None


def _q(text):
    return "'" + text.replace("'", "''") + "'"


def _write(folder, files, admin, staging):
    """Записує {ім'я: текст} у теку Program Files: напряму з правами адміністратора, інакше — через UAC."""
    if admin:
        for name, text in files.items():
            with open(os.path.join(folder, name), "w", encoding="utf-8") as f:
                f.write(text)
        return True
    os.makedirs(staging, exist_ok=True)
    copies = []
    for name, text in files.items():
        src = os.path.join(staging, name)
        with open(src, "w", encoding="utf-8") as f:
            f.write(text)
        copies.append(f"Copy-Item -LiteralPath {_q(src)} -Destination {_q(os.path.join(folder, name))} -Force")
    return run_ps_elevated("$ErrorActionPreference='Stop'; " + "; ".join(copies)) == 0


def apply(folder, key, admin, staging):
    """Вмикає профіль. Перший раз зберігає config.txt користувача в config.before-opti.txt."""
    files = {PRESET_FILE: preset_text(key)}
    config_path = os.path.join(folder, CONFIG_FILE)
    if current(folder) is None:
        if not os.path.exists(os.path.join(folder, BACKUP_FILE)):
            try:
                with open(config_path, encoding="utf-8-sig") as f:
                    files[BACKUP_FILE] = f.read()
            except OSError:
                files[BACKUP_FILE] = ""
        files[CONFIG_FILE] = config_text()
    else:
        # Перезаписуємо config.txt, щоб Equalizer APO перечитав змінений пресет
        # (інакше він може не помітити зміну включеного файлу і профілі накладаються).
        files[CONFIG_FILE] = config_text()
    ok = _write(folder, files, admin, staging)
    log(f"Еквалайзер: профіль «{PRESET_BY_KEY[key][1]}» — {'так' if ok else 'помилка'}")
    return ok


def disable(folder, admin, staging):
    """Повертає config.txt, який був до Opti."""
    try:
        with open(os.path.join(folder, BACKUP_FILE), encoding="utf-8-sig") as f:
            before = f.read()
    except OSError:
        before = ""
    ok = _write(folder, {CONFIG_FILE: before, PRESET_FILE: "# Профіль Opti вимкнено\n"}, admin, staging)
    log(f"Еквалайзер: профіль Opti вимкнено — {'так' if ok else 'помилка'}")
    shutil.rmtree(staging, ignore_errors=True)
    return ok