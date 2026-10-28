"""Встановлення програм через winget — тихо, з офіційних джерел, без реклами в інсталяторах.

Модуль також надає багаторівневе виявлення встановлених програм:
1. Реєстр деінсталяції (HKLM + HKLM\\WOW6432Node + HKCU) — DisplayName, Publisher, InstallLocation
2. Перевірка шляхів на диску (ProgramFiles, LocalAppData, AppData, InstallLocation з реєстру)
3. Зіставлення з `winget list` (id та назва пакета)
"""

import json
import os
import re
import shutil
import tempfile

from .common import log, run, run_ps
from .i18n import t as tr
from .registry import Registry


def _slug(pid):
    """Ключ словника для опису програми: «Google.Chrome» → «apps.desc.google_chrome»."""
    return "apps.desc." + re.sub(r"[^a-z0-9]+", "_", pid.lower()).strip("_")


def category_title(index, fallback):
    """Назва категорії каталогу поточною мовою (ключ «apps.cat.<index>»)."""
    return tr(f"apps.cat.{index}", fallback)


def app_desc(pid, fallback):
    """Опис програми поточною мовою (ключ «apps.desc.<slug>»)."""
    return tr(_slug(pid), fallback)

# Категорія → [(ідентифікатор winget, назва, короткий опис)]. Ідентифікатори звірені з `winget show`.
# Spotify немає свідомо: його інсталятор відмовляється працювати з правами адміністратора.
CATALOG = [
    ("Браузери", "globe", "blue", [
        ("Google.Chrome", "Google Chrome", "Найпопулярніший браузер"),
        ("Mozilla.Firefox", "Firefox", "Незалежний браузер, багато розширень"),
        ("Brave.Brave", "Brave", "Вбудоване блокування реклами"),
        ("Opera.OperaGX", "Opera GX", "Браузер для геймерів з обмеженням ресурсів"),
        ("Vivaldi.Vivaldi", "Vivaldi", "Гнучко налаштовується під себе"),
    ]),
    ("Спілкування", "apps", "violet", [
        ("Telegram.TelegramDesktop", "Telegram", "Месенджер"),
        ("Discord.Discord", "Discord", "Голосовий чат для ігор і спільнот"),
        ("Rakuten.Viber", "Viber", "Месенджер і дзвінки"),
        ("OpenWhisperSystems.Signal", "Signal", "Захищений месенджер"),
        ("Zoom.Zoom", "Zoom", "Відеозустрічі"),
    ]),
    ("Ігрові лаунчери", "game", "violet", [
        ("Valve.Steam", "Steam", ""),
        ("EpicGames.EpicGamesLauncher", "Epic Games", ""),
        ("ElectronicArts.EADesktop", "EA app", ""),
        ("Ubisoft.Connect", "Ubisoft Connect", ""),
        ("GOG.Galaxy", "GOG Galaxy", ""),
    ]),
    ("Потрібне іграм і програмам", "chip", "teal", [
        ("Microsoft.VCRedist.2015+.x64", "Visual C++ Redistributable", "Без нього не запускається багато ігор"),
        ("Microsoft.DirectX", "DirectX (старі компоненти)", "Для ігор, яким потрібен DirectX 9–11"),
        ("Microsoft.DotNet.DesktopRuntime.8", ".NET Desktop Runtime 8", "Для сучасних програм на .NET"),
    ]),
    ("Відеокарта й охолодження", "monitor", "green", [
        ("Guru3D.Afterburner", "MSI Afterburner", "Частоти, вентилятори й моніторинг відеокарти"),
        ("Guru3D.RTSS", "RivaTuner", "FPS в іграх і обмеження кадрів"),
        ("Rem0o.FanControl", "FanControl", "Криві вентиляторів корпусу й відеокарти"),
        ("Wagnardsoft.DisplayDriverUninstaller", "DDU", "Чисте видалення драйвера відеокарти"),
        ("TechPowerUp.NVCleanstall", "NVCleanstall", "Драйвер NVIDIA без зайвих компонентів"),
    ]),
    ("Звук", "play", "cyan", [
        ("File-New-Project.EarTrumpet", "EarTrumpet", "Гучність кожної програми окремо"),
        ("AntoineAflalo.SoundSwitch", "SoundSwitch", "Перемикання навушників і колонок клавішами"),
    ]),
    ("Мультимедіа", "play", "pink", [
        ("VideoLAN.VLC", "VLC", "Відтворює будь-яке відео й аудіо"),
        ("OBSProject.OBSStudio", "OBS Studio", "Запис екрана й стріми"),
        ("ShareX.ShareX", "ShareX", "Знімки й записи екрана"),
    ]),
    ("Утиліти", "repair", "orange", [
        ("7zip.7zip", "7-Zip", "Безкоштовний архіватор"),
        ("RARLab.WinRAR", "WinRAR", "Архіватор"),
        ("voidtools.Everything", "Everything", "Миттєвий пошук файлів"),
        ("Microsoft.PowerToys", "PowerToys", "Корисні дрібниці від Microsoft"),
        ("Notepad++.Notepad++", "Notepad++", "Текстовий редактор"),
        ("qBittorrent.qBittorrent", "qBittorrent", "Торент-клієнт без реклами"),
        ("AnyDesk.AnyDesk", "AnyDesk", "Віддалений доступ"),
    ]),
    ("Система й безпека", "shield", "blue", [
        ("RevoUninstaller.RevoUninstaller", "Revo Uninstaller", "Видаляє програми разом із залишками"),
        ("Klocman.BulkCrapUninstaller", "BCUninstaller", "Видалення багатьох програм за раз"),
        ("Malwarebytes.Malwarebytes", "Malwarebytes", "Друга думка після Defender"),
        ("Rufus.Rufus", "Rufus", "Завантажувальна флешка з Windows"),
        ("Ventoy.Ventoy", "Ventoy", "Флешка з кількома образами одразу"),
    ]),
    ("Документи", "report", "amber", [
        ("TheDocumentFoundation.LibreOffice", "LibreOffice", "Безкоштовний офіс"),
        ("Adobe.Acrobat.Reader.64-bit", "Adobe Acrobat Reader", "PDF"),
        ("SumatraPDF.SumatraPDF", "SumatraPDF", "Легкий переглядач PDF"),
    ]),
    ("Діагностика", "diag", "cyan", [
        ("CPUID.CPU-Z", "CPU-Z", "Процесор, пам'ять, материнська плата"),
        ("TechPowerUp.GPU-Z", "GPU-Z", "Відеокарта"),
        ("CrystalDewWorld.CrystalDiskInfo", "CrystalDiskInfo", "Стан дисків"),
        ("REALiX.HWiNFO", "HWiNFO", "Усі датчики й температури"),
        ("CPUID.HWMonitor", "HWMonitor", "Температури й напруги просто"),
        ("Resplendence.LatencyMon", "LatencyMon", "Чому тріщить звук і смикається картинка"),
    ]),
    ("Розробка", "keyboard", "slate", [
        ("Microsoft.VisualStudioCode", "Visual Studio Code", "Редактор коду"),
        ("Git.Git", "Git", "Система контролю версій"),
    ]),
]
APP_BY_ID = {pid.lower(): (pid, name, desc) for _, _, _, items in CATALOG for pid, name, desc in items}

# Набори: один натиск позначає рекомендовані програми (вже встановлені пропускаються, зайве можна зняти)
SETS = [
    ("basic", "Базовий", "star", "blue", "Те, що потрібно майже всім",
     ["Google.Chrome", "7zip.7zip", "VideoLAN.VLC", "SumatraPDF.SumatraPDF", "Microsoft.VCRedist.2015+.x64",
      "Microsoft.DotNet.DesktopRuntime.8"]),
    ("gamer", "Геймер", "game", "violet", "Лаунчери, компоненти для ігор, FPS і температури",
     ["Valve.Steam", "EpicGames.EpicGamesLauncher", "Discord.Discord", "Microsoft.VCRedist.2015+.x64",
      "Microsoft.DirectX", "Microsoft.DotNet.DesktopRuntime.8", "Guru3D.Afterburner", "Guru3D.RTSS",
      "REALiX.HWiNFO"]),
    ("study", "Навчання й офіс", "report", "amber", "Документи, PDF, зустрічі",
     ["Google.Chrome", "TheDocumentFoundation.LibreOffice", "SumatraPDF.SumatraPDF", "Zoom.Zoom",
      "Telegram.TelegramDesktop", "7zip.7zip"]),
    ("stream", "Стрімер", "play", "pink", "Запис, стріми і звук",
     ["OBSProject.OBSStudio", "Discord.Discord", "ShareX.ShareX", "File-New-Project.EarTrumpet",
      "AntoineAflalo.SoundSwitch", "VideoLAN.VLC"]),
    ("dev", "Розробник", "keyboard", "slate", "Код, термінал і корисні утиліти",
     ["Microsoft.VisualStudioCode", "Git.Git", "Notepad++.Notepad++", "Microsoft.PowerToys",
      "voidtools.Everything", "7zip.7zip"]),
]

# Як програма називається в «Програмах» Windows (DisplayName у реєстрі) — regex, без урахування регістру.
# Так знаходяться й програми, встановлені звичайним інсталятором із сайту, а не через winget.
DISPLAY_NAMES = {
    "Google.Chrome": r"^Google Chrome\b",
    "Mozilla.Firefox": r"^Mozilla Firefox\b",
    "Brave.Brave": r"^Brave\b",
    "Opera.OperaGX": r"^Opera GX\b",
    "Vivaldi.Vivaldi": r"^Vivaldi\b",
    "Telegram.TelegramDesktop": r"^Telegram Desktop\b",
    "Discord.Discord": r"^Discord$",
    "Rakuten.Viber": r"^Viber\b",
    "OpenWhisperSystems.Signal": r"^Signal\b",
    "Zoom.Zoom": r"^Zoom( Workplace)?\b",
    "Valve.Steam": r"^Steam$",
    "EpicGames.EpicGamesLauncher": r"^Epic Games Launcher\b",
    "ElectronicArts.EADesktop": r"^EA app\b",
    "Ubisoft.Connect": r"^Ubisoft (Connect|Game Launcher)\b",
    "GOG.Galaxy": r"^GOG GALAXY\b",
    "Microsoft.VCRedist.2015+.x64": r"Visual C\+\+ (v14|2015-20\d\d) Redistributable \(x64\)",
    "Microsoft.DotNet.DesktopRuntime.8": r"^Microsoft Windows Desktop Runtime - 8\.",
    "VideoLAN.VLC": r"^VLC media player\b",
    "OBSProject.OBSStudio": r"^OBS Studio\b",
    "ShareX.ShareX": r"^ShareX\b",
    "7zip.7zip": r"^7-Zip\b",
    "RARLab.WinRAR": r"^WinRAR\b",
    "voidtools.Everything": r"^Everything\b",
    "Microsoft.PowerToys": r"^PowerToys\b",
    "Notepad++.Notepad++": r"^Notepad\+\+",
    "qBittorrent.qBittorrent": r"^qBittorrent\b",
    "AnyDesk.AnyDesk": r"^AnyDesk\b",
    "TheDocumentFoundation.LibreOffice": r"^LibreOffice\b",
    "Adobe.Acrobat.Reader.64-bit": r"^Adobe Acrobat\b",
    "SumatraPDF.SumatraPDF": r"^SumatraPDF\b",
    "CPUID.CPU-Z": r"^(CPUID )?CPU-Z\b",
    "TechPowerUp.GPU-Z": r"^(TechPowerUp )?GPU-Z\b",
    "CrystalDewWorld.CrystalDiskInfo": r"^CrystalDiskInfo\b",
    "REALiX.HWiNFO": r"^HWiNFO",
    "Microsoft.VisualStudioCode": r"^Microsoft Visual Studio Code\b",
    "Git.Git": r"^Git( version .*)?$",
    "Guru3D.Afterburner": r"^MSI Afterburner\b",
    "Guru3D.RTSS": r"^RivaTuner Statistics Server\b",
    "Rem0o.FanControl": r"^FanControl\b",
    "Wagnardsoft.DisplayDriverUninstaller": r"^Display Driver Uninstaller\b",
    "TechPowerUp.NVCleanstall": r"^NVCleanstall\b",
    "File-New-Project.EarTrumpet": r"^EarTrumpet\b",
    "AntoineAflalo.SoundSwitch": r"^SoundSwitch\b",
    "RevoUninstaller.RevoUninstaller": r"^Revo Uninstaller\b",
    "Klocman.BulkCrapUninstaller": r"^(BCUninstaller|Bulk Crap Uninstaller)\b",
    "Malwarebytes.Malwarebytes": r"^Malwarebytes\b",
    "Rufus.Rufus": r"^Rufus\b",
    "Ventoy.Ventoy": r"^Ventoy\b",
    "CPUID.HWMonitor": r"^(CPUID )?HWMonitor\b",
    "Resplendence.LatencyMon": r"^LatencyMon\b",
}
# Версії з Microsoft Store (назва пакета AppX → id у каталозі)
STORE_PACKAGES = {
    "TelegramMessengerLLP.TelegramDesktop": "Telegram.TelegramDesktop",
    "2414FC7A.Viber": "Rakuten.Viber",
    "VideoLAN.VLC": "VideoLAN.VLC",
    "Mozilla.Firefox": "Mozilla.Firefox",
    "Microsoft.PowerToys": "Microsoft.PowerToys",
    "40459File-New-Project.EarTrumpet": "File-New-Project.EarTrumpet",
}
# Компоненти без запису в «Програмах»: перевіряємо файл (відносно теки Windows)
FILES = {"Microsoft.DirectX": r"System32\d3dx9_43.dll"}

UNINSTALL_KEYS = [("HKLM", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
                  ("HKLM", r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
                  ("HKCU", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall")]
STORE_PS = "Get-AppxPackage | ForEach-Object { $_.Name }"

# Коди winget (HRESULT). Python отримує їх як беззнакове 32-бітне число.
# Звірено з microsoft/winget-cli: doc/windows/package-manager/winget/returnCodes.md
ALREADY_INSTALLED = {0x8A150061,  # PACKAGE_ALREADY_INSTALLED
                    0x8A15002B,  # UPDATE_NOT_APPLICABLE
                    0x8A15010D,  # INSTALL_ALREADY_INSTALLED — саме це віддає `winget install`
                    0x8A15010E}  # INSTALL_DOWNGRADE — встановлено новішу версію
ERRORS = {
    0x8A150014: "пакет не знайдено в каталозі winget",
    0x8A150015: "не налаштовано жодного джерела winget",
    0x8A15000F: "немає зв'язку з каталогом winget (перевірте інтернет)",
    0x8A15004B: "не вдалося відкрити джерело каталогу winget",
    0x8A150011: "інсталятор не збігається з маніфестом (хеш) — перевірте мережу або джерело",
    0x8A150049: "помилка встановлення MSI — подивіться у журнал подій",
    0x8A150056: "інсталятор не може запускатися з правами адміністратора — запустіть Opti без прав адміна",
    0x8A150102: "інша програма зараз встановлюється — спробуйте пізніше",
    0x8A150103: "файл зайнятий іншою програмою — закрийте її і спробуйте ще раз",
    0x8A150101: "програма зараз запущена — закрийте її перед встановленням",
    0x8A15010A: "потрібне перезавантаження, щоб завершити встановлення",
    0x8A150109: "потрібне перезавантаження, щоб завершити встановлення",
}
COMMON = ["--source", "winget", "--accept-source-agreements", "--disable-interactivity"]


def winget_path():
    """Шлях до winget.exe або None. У процесів, запущених не з провідника, WindowsApps часто немає в PATH."""
    found = shutil.which("winget")
    if found:
        return found
    local = os.path.join(os.environ.get("LOCALAPPDATA", ""), "Microsoft", "WindowsApps", "winget.exe")
    return local if os.path.exists(local) else None


def parse_export(text):
    """Множина ідентифікаторів (у нижньому регістрі) з файлу `winget export`."""
    try:
        data = json.loads(text)
    except ValueError:
        return set()
    return {p.get("PackageIdentifier", "").lower() for s in data.get("Sources") or []
            for p in s.get("Packages") or [] if p.get("PackageIdentifier")}


def display_names(reg):
    """Назви всіх програм з «Програм» Windows: 64- і 32-бітні, для всіх користувачів і для поточного."""
    names = set()
    for hive, key in UNINSTALL_KEYS:
        for sub in reg.subkeys(hive, key):
            r = reg.read(hive, rf"{key}\{sub}", "DisplayName")
            if r and str(r[1]).strip():
                names.add(str(r[1]).strip())
    return names


def display_names_detailed(reg):
    """Детальна інформація про програми з реєстру деінсталяції.

    Повертає список словників: {name, publisher, install_location, uninstall_string, version, subkey}.
    """
    apps = []
    for hive, key in UNINSTALL_KEYS:
        for sub in reg.subkeys(hive, key):
            display_name = reg.read(hive, rf"{key}\{sub}", "DisplayName")
            if not display_name or not str(display_name[1]).strip():
                continue
            name = str(display_name[1]).strip()
            publisher = reg.read(hive, rf"{key}\{sub}", "Publisher")
            install_location = reg.read(hive, rf"{key}\{sub}", "InstallLocation")
            uninstall_string = reg.read(hive, rf"{key}\{sub}", "UninstallString")
            version = reg.read(hive, rf"{key}\{sub}", "DisplayVersion")
            apps.append({
                "name": name,
                "publisher": str(publisher[1]).strip() if publisher else "",
                "install_location": str(install_location[1]).strip() if install_location else "",
                "uninstall_string": str(uninstall_string[1]).strip() if uninstall_string else "",
                "version": str(version[1]).strip() if version else "",
                "subkey": sub,
                "hive": hive,
            })
    return apps


def get_filesystem_paths():
    """Типові директорії для перевірки наявності програм на диску."""
    paths = set()
    for env in ("ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA", "APPDATA"):
        val = os.environ.get(env)
        if val:
            paths.add(val)
    paths.add(os.path.join(os.environ.get("LOCALAPPDATA", ""), "Programs"))
    return [p for p in paths if os.path.isdir(p)]


def winget_list_ids(runner=run):
    """Отримати список встановлених пакетів через `winget list` (id та назва).

    Повертає множину id (lowercase) та словник {id: name}.
    """
    wg = winget_path()
    if not wg:
        return set(), {}
    try:
        code, out = run([wg, "list", "--source", "winget"], timeout=60)
    except OSError:
        return set(), {}
    ids = set()
    name_map = {}
    for line in out.splitlines():
        line = line.strip()
        if not line or line.startswith("Name") or line.startswith("---") or line.startswith("Id"):
            continue
        parts = line.split()
        if len(parts) >= 2:
            pid = parts[1].strip().lower()
            name = parts[0].strip()
            ids.add(pid)
            name_map[pid] = name
    return ids, name_map


def match(names=(), store=(), windows_dir=None, detailed_apps=(), winget_list=(), winget_names={}):
    """id каталогу (у нижньому регістрі), знайдені за назвами програм, пакетами Store і файлами.

    Аргументи:
        names — DisplayName з реєстру (прості рядки)
        store — пакети Microsoft Store (імена пакетів)
        windows_dir — системна директорія Windows
        detailed_apps — детальна інформація з реєстру (display_names_detailed)
        winget_list — множина id з `winget list`
        winget_names — словник {id: name} з `winget list`
    """
    found = set()
    # 1. Збіг за DisplayName (реєстр)
    for pid, pattern in DISPLAY_NAMES.items():
        rx = re.compile(pattern, re.I)
        if any(rx.search(n) for n in names):
            found.add(pid.lower())
    # 2. Microsoft Store пакети
    store = {s.lower() for s in store}
    found |= {pid.lower() for pkg, pid in STORE_PACKAGES.items() if pkg.lower() in store}
    # 3. Файлові перевірки (System32 тощо)
    windows_dir = windows_dir or os.environ.get("SystemRoot", r"C:\Windows")
    found |= {pid.lower() for pid, rel in FILES.items() if os.path.isfile(os.path.join(windows_dir, rel))}
    # 4. Детальний перебір реєстру (InstallLocation, Publisher, subkey)
    for app in detailed_apps:
        name = app["name"]
        install_loc = app["install_location"]
        publisher = app["publisher"]
        subkey = app["subkey"]
        for pid, pattern in DISPLAY_NAMES.items():
            rx = re.compile(pattern, re.I)
            if rx.search(name):
                found.add(pid.lower())
                continue
            # Частковий збіг по subkey/id
            if pid.lower() in subkey.lower() or subkey.lower() in pid.lower():
                found.add(pid.lower())
                continue
            # Перевірка InstallLocation (якщо там є підрядок id)
            if install_loc and pid.lower() in install_loc.lower():
                found.add(pid.lower())
    # 5. Перевірка шляхів на диску (InstallLocation з реєстру + типових папок)
    if detailed_apps:
        disk_paths = get_filesystem_paths()
        for app in detailed_apps:
            loc = app.get("install_location", "")
            if loc and os.path.isdir(loc):
                for pid in APP_BY_ID:
                    pid_lower = pid.lower()
                    # Перевірка наявності бінарника в InstallLocation
                    try:
                        for root, dirs, files in os.walk(loc):
                            for f in files:
                                if f.lower().endswith(".exe") and pid.lower() in f.lower():
                                    found.add(pid_lower)
                                    break
                    except OSError:
                        pass
    # 6. winget list
    if winget_list:
        found |= {pid for pid in winget_list if pid in APP_BY_ID}
        # також збіг по назві з winget list
        for pid, wname in winget_names.items():
            for cat_pid in APP_BY_ID:
                if cat_pid.lower() in wname.lower() or wname.lower() in cat_pid.lower():
                    found.add(cat_pid.lower())
    return found


def installed(reg=None, runner=run, ps=run_ps):
    """Які програми з каталогу вже встановлено (множина id у нижньому регістрі) або None, якщо немає winget.

    Головне джерело — «Програми» Windows (реєстр) і пакети Store: winget бачить лише те, що зміг зіставити
    зі своїм каталогом, і пропускає, наприклад, Chrome чи Discord, встановлені з сайту.

    Використовує багаторівневе виявлення:
    1. Реєстр деінсталяції (HKLM + HKLM\\WOW6432Node + HKCU) — DisplayName, Publisher, InstallLocation
    2. Перевірка шляхів на диску (ProgramFiles, LocalAppData, AppData, InstallLocation з реєстру)
    3. Зіставлення з `winget list` (id та назва пакета)
    """
    if not winget_path():
        return None
    reg = reg or Registry()
    _, out = ps(STORE_PS, timeout=60)
    names = display_names(reg)
    store = out.split()
    detailed = display_names_detailed(reg)
    winget_ids_set, winget_name_map = winget_list_ids()
    found = match(names, store, detailed_apps=detailed, winget_list=winget_ids_set, winget_names=winget_name_map)
    return found | (winget_ids(run) or set())


def winget_ids(runner=run):
    """Пакети, які winget зіставив зі своїм каталогом (множина id у нижньому регістрі) або None."""
    wg = winget_path()
    if not wg:
        return None
    fd, path = tempfile.mkstemp(suffix=".json", prefix="opti-winget-")
    os.close(fd)
    try:
        code, _ = runner([wg, "export", "-o", path, *COMMON], timeout=180)
        with open(path, encoding="utf-8-sig") as f:
            text = f.read()
    except OSError:
        return None
    finally:
        try:
            os.remove(path)
        except OSError:
            pass
    return parse_export(text) if text else None


def explain(code, output):
    """(успіх, текст) для коду завершення `winget install`."""
    code &= 0xFFFFFFFF
    if code == 0:
        return True, "встановлено"
    if code in ALREADY_INSTALLED:
        return True, "уже встановлено"
    if code in ERRORS:
        return False, ERRORS[code]
    # відкидаємо рамки winget (─│╭╮╰╯ та ASCII) і порожні рядки — у detail має потрапити текст
    lines = [ln.strip() for ln in output.splitlines()
             if ln.strip().strip("-|\\/_ ═║╔╗╚╝╠╣═╦╩╬▓▒░█") and any(c.isalnum() for c in ln)]
    detail = lines[-1] if lines else ""
    return False, f"помилка 0x{code:08X}" + (f": {detail}" if detail else "")


def install(package_id, runner=None, install_dir=None):
    """Встановлює пакет через winget.

    Args:
        package_id: ідентифікатор пакета (наприклад, "Google.Chrome")
        runner: функція запуску (за замовчуванням `common.run`)
        install_dir: необов'язкова директорія встановлення (передається як `--location`)

    Returns:
        (ok, text) — успіх і текст результату
    """
    if runner is None:
        from .common import run as _run
        runner = _run
    wg = winget_path()
    if not wg:
        return False, "winget не знайдено"
    args = [wg, "install", "--id", package_id, "--exact", "--silent", "--accept-package-agreements", *COMMON]
    if install_dir:
        args.extend(["--location", install_dir])
    code, out = runner(args, timeout=1800)
    ok, text = explain(code, out)
    log(f"winget install {package_id}: {text}")
    return ok, text


def install_many(ids, progress=None, runner=None, install_dir=None):
    """Встановлює пакети по черзі.

    Args:
        ids: список ідентифікаторів пакетів
        progress: callback(i, pid) — викликається перед кожним пакетом
        runner: функція запуску (за замовчуванням `common.run`)
        install_dir: необов'язкова директорія встановлення для всіх пакетів

    Returns:
        [(id, успіх, текст), ...]
    """
    if runner is None:
        from .common import run as _run
        runner = _run
    results = []
    for i, pid in enumerate(ids):
        if progress:
            progress(i, pid)
        results.append((pid, *install(pid, runner, install_dir)))
    return results


# ---------------------------------------------------------------- «Мої програми»

def export_list(ids, path, computer=""):
    """Зберігає список програм у форматі `winget export` — файл розуміє й сам winget (`winget import`)."""
    import datetime
    packages = [{"PackageIdentifier": APP_BY_ID.get(i.lower(), (i,))[0]} for i in sorted(ids)]
    data = {"$schema": "https://aka.ms/winget-packages.schema.2.0.json",
            "CreationDate": datetime.datetime.now().isoformat(timespec="seconds"),
            "Opti": {"computer": computer},
            "Sources": [{"Packages": packages,
                         "SourceDetails": {"Argument": "https://cdn.winget.microsoft.com/cache",
                                           "Identifier": "Microsoft.Winget.Source_8wekyb3d8bbwe",
                                           "Name": "winget", "Type": "Microsoft.PreIndexed.Package"}}]}
    with open(path, "w", encoding="utf-8") as f:
        json.dump(data, f, ensure_ascii=False, indent=2)
    log(f"Список програм збережено: {path} ({len(packages)})")
    return len(packages)


def import_list(path):
    """Ідентифікатори програм із файлу (формат `winget export`) у початковому написанні."""
    with open(path, encoding="utf-8-sig") as f:
        data = json.load(f)
    return [p["PackageIdentifier"] for s in data.get("Sources") or [] for p in s.get("Packages") or []
            if isinstance(p, dict) and p.get("PackageIdentifier")]
