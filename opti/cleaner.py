"""Очищення тимчасових файлів, кешів і сміття (логіка без інтерфейсу)."""

import ctypes
import glob
import os
import stat
import time

from .i18n import t as tr

LOCAL = os.environ.get("LOCALAPPDATA") or os.path.expanduser("~") + r"\AppData\Local"
ROAMING = os.environ.get("APPDATA") or os.path.expanduser("~") + r"\AppData\Roaming"
TEMP = os.environ.get("TEMP") or os.path.expanduser("~") + r"\AppData\Local\Temp"
WINDIR = os.environ.get("SystemRoot", r"C:\Windows")
PROGDATA = os.environ.get("ProgramData", r"C:\ProgramData")

REPARSE_POINT = 0x400  # FILE_ATTRIBUTE_REPARSE_POINT: симлінки та junction-и не чіпаємо



# ---------------------------------------------------------------- шляхи

def chromium_caches(user_data):
    """Кеші всіх профілів браузера на рушії Chromium."""
    paths = []
    if not os.path.isdir(user_data):
        return paths
    for profile in os.listdir(user_data):
        if profile == "Default" or profile.startswith("Profile ") or profile == "Guest Profile":
            for sub in ("Cache", "Code Cache", "GPUCache", r"Service Worker\CacheStorage"):
                paths.append(os.path.join(user_data, profile, sub))
    for sub in ("GrShaderCache", "ShaderCache"):
        paths.append(os.path.join(user_data, sub))
    return paths


def browser_paths():
    paths = []
    for user_data in (
        rf"{LOCAL}\Google\Chrome\User Data",
        rf"{LOCAL}\Microsoft\Edge\User Data",
        rf"{LOCAL}\BraveSoftware\Brave-Browser\User Data",
        rf"{LOCAL}\Yandex\YandexBrowser\User Data",
        rf"{LOCAL}\Vivaldi\User Data",
        rf"{LOCAL}\Chromium\User Data",
    ):
        paths += chromium_caches(user_data)
    for opera in ("Opera Stable", "Opera GX Stable"):
        for root in (LOCAL, ROAMING):
            base = rf"{root}\Opera Software\{opera}"
            for sub in ("Cache", "Code Cache", "GPUCache", r"Default\Cache", r"Default\Code Cache"):
                paths.append(os.path.join(base, sub))
    paths += glob.glob(rf"{LOCAL}\Mozilla\Firefox\Profiles\*\cache2")
    paths += glob.glob(rf"{LOCAL}\Mozilla\Firefox\Profiles\*\startupCache")
    return paths


def app_cache_paths():
    paths = []
    for app in ("discord", "Slack", "Code", "Microsoft Teams", "Spotify"):
        for sub in ("Cache", "Code Cache", "GPUCache"):
            paths.append(rf"{ROAMING}\{app}\{sub}")
    paths += [
        rf"{LOCAL}\Spotify\Data",
        rf"{LOCAL}\Steam\htmlcache",
        rf"{LOCAL}\pip\cache",
        rf"{LOCAL}\npm-cache\_cacache",
        rf"{ROAMING}\npm-cache\_cacache",
    ]
    return paths


def crash_paths():
    paths = [
        rf"{LOCAL}\CrashDumps",
        rf"{LOCAL}\Microsoft\Windows\WER",
        rf"{PROGDATA}\Microsoft\Windows\WER\ReportArchive",
        rf"{PROGDATA}\Microsoft\Windows\WER\ReportQueue",
        rf"{WINDIR}\Minidump",
        rf"{WINDIR}\LiveKernelReports",
        rf"{WINDIR}\MEMORY.DMP",
    ]
    return paths


def steam_path():
    try:
        import winreg
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\Valve\Steam") as k:
            return os.path.normpath(winreg.QueryValueEx(k, "SteamPath")[0])
    except OSError:
        return None


def launcher_paths():
    """Веб-кеші ігрових лаунчерів (не ігри й не кеш шейдерів)."""
    paths = glob.glob(rf"{LOCAL}\EpicGamesLauncher\Saved\webcache*")
    paths += [rf"{LOCAL}\Battle.net\Cache", rf"{LOCAL}\Blizzard Entertainment\Battle.net\Cache",
              rf"{PROGDATA}\Battle.net\Agent\data\cache", rf"{LOCAL}\Riot Games\Riot Client\Cache",
              rf"{LOCAL}\EA Desktop\cache", rf"{LOCAL}\GOG.com\Galaxy\webcache"]
    steam = steam_path()
    if steam:
        paths += [os.path.join(steam, "appcache", "httpcache"), os.path.join(steam, "logs")]
    return paths


SYSTEM_DRIVE = os.environ.get("SystemDrive", "C:")


class Category:
    def __init__(self, key, name, desc, paths, default=True, admin=False, min_age_hours=0):
        self.key = key
        self.name = name
        self.desc = desc
        self.paths = paths            # функція, що повертає список шляхів
        self.default = default
        self.admin = admin            # для повного очищення потрібні права адміністратора
        self.min_age = min_age_hours * 3600  # свіжіші файли пропускаємо (можуть бути в роботі)

    @property
    def localized_name(self):
        """Назва категорії поточною мовою («clean.<key>.name»)."""
        return tr(f"clean.{self.key}.name", self.name)

    @property
    def localized_desc(self):
        """Опис категорії поточною мовою («clean.<key>.desc»)."""
        return tr(f"clean.{self.key}.desc", self.desc)


CATEGORIES = [
    Category("temp", "Тимчасові файли користувача",
             "%TEMP% — залишки інсталяторів і програм (старші за 1 год)",
             lambda: [TEMP], min_age_hours=1),
    Category("wintemp", "Тимчасові файли Windows",
             r"C:\Windows\Temp", lambda: [rf"{WINDIR}\Temp"], admin=True, min_age_hours=1),
    Category("browsers", "Кеш браузерів",
             "Chrome, Edge, Firefox, Opera, Brave, Yandex, Vivaldi (паролі та історія не чіпаються)",
             browser_paths),
    Category("apps", "Кеш програм",
             "Discord, Slack, VS Code, Teams, Spotify, Steam, pip, npm",
             app_cache_paths),
    Category("inet", "Кеш Інтернету Windows",
             "INetCache, WebCache-тимчасові файли",
             lambda: [rf"{LOCAL}\Microsoft\Windows\INetCache"]),
    Category("thumbs", "Кеш мініатюр",
             "Мініатюри провідника (перебудуються автоматично)",
             lambda: glob.glob(rf"{LOCAL}\Microsoft\Windows\Explorer\thumbcache_*.db")
             + glob.glob(rf"{LOCAL}\Microsoft\Windows\Explorer\iconcache_*.db")),
    Category("crash", "Дампи збоїв і звіти про помилки",
             "CrashDumps, WER, Minidump, MEMORY.DMP", crash_paths),
    Category("update", "Кеш завантажень Windows Update",
             "Вже встановлені оновлення в SoftwareDistribution\\Download",
             lambda: [rf"{WINDIR}\SoftwareDistribution\Download"], admin=True, min_age_hours=24),
    Category("delivery", "Кеш оптимізації доставки",
             "Delivery Optimization — копії оновлень для роздачі іншим ПК",
             lambda: [rf"{WINDIR}\ServiceProfiles\NetworkService\AppData\Local\Microsoft\Windows\DeliveryOptimization\Cache"],
             admin=True),
    Category("logs", "Старі логи Windows",
             "Panther, DISM та інші журнали (старші за 7 днів)",
             lambda: [rf"{WINDIR}\Logs", rf"{WINDIR}\Panther", rf"{WINDIR}\debug"],
             admin=True, min_age_hours=24 * 7),
    Category("launchers", "Кеш ігрових лаунчерів",
             "Steam, Epic, Battle.net, Riot, EA, GOG — веб-кеш і логи (ігри не чіпаються)",
             launcher_paths),
    Category("nvidia", "Залишки інсталяторів драйверів",
             r"C:\NVIDIA, C:\AMD — розпаковані файли старих інсталяторів",
             lambda: [rf"{SYSTEM_DRIVE}\NVIDIA", rf"{SYSTEM_DRIVE}\AMD"], admin=True),
    Category("shaders", "Кеш шейдерів",
             "DirectX / NVIDIA / AMD. Безпечно, але ігри перший раз можуть підвисати",
             lambda: [rf"{LOCAL}\D3DSCache", rf"{LOCAL}\NVIDIA\DXCache", rf"{LOCAL}\NVIDIA\GLCache",
                      rf"{LOCAL}\AMD\DxCache", rf"{LOCAL}\AMD\DxcCache", rf"{LOCAL}\AMD\VkCache"],
             default=False),
    Category("recycle", "Кошик",
             "Остаточно видаляє все з кошика на всіх дисках",
             None, default=False),
]

CATEGORY_BY_KEY = {c.key: c for c in CATEGORIES}


# ---------------------------------------------------------------- обхід файлів

def walk(root):
    """Повертає (файли, теки) під root, не заходячи в симлінки та junction-и.

    файли — список (шлях, розмір, час_зміни); теки — у порядку від найглибших.
    Якщо root — файл, повертає лише його.
    """
    files, dirs = [], []
    try:
        st = os.lstat(root)
    except OSError:
        return files, dirs
    if getattr(st, "st_file_attributes", 0) & REPARSE_POINT:
        return files, dirs
    if stat.S_ISREG(st.st_mode):
        return [(root, st.st_size, st.st_mtime)], dirs
    stack = [root]
    while stack:
        d = stack.pop()
        try:
            with os.scandir(d) as it:
                for e in it:
                    try:
                        s = e.stat(follow_symlinks=False)
                        if getattr(s, "st_file_attributes", 0) & REPARSE_POINT:
                            continue
                        if stat.S_ISDIR(s.st_mode):
                            stack.append(e.path)
                            dirs.append(e.path)
                        else:
                            files.append((e.path, s.st_size, s.st_mtime))
                    except OSError:
                        pass
        except OSError:
            pass
    dirs.sort(key=lambda p: p.count(os.sep), reverse=True)
    return files, dirs


def unique_paths(cat):
    seen, result = set(), []
    for p in cat.paths():
        if not p or not os.path.splitdrive(p)[0]:
            continue  # шлях без кореня диска — відносний до поточного тому, видаляти не можна
        key = os.path.normcase(os.path.abspath(p))
        if key not in seen and os.path.exists(p):
            seen.add(key)
            result.append(p)
    return result


# ---------------------------------------------------------------- кошик

class SHQUERYRBINFO(ctypes.Structure):
    _fields_ = [("cbSize", ctypes.c_uint32), ("i64Size", ctypes.c_int64), ("i64NumItems", ctypes.c_int64)]


def recycle_bin_info():
    info = SHQUERYRBINFO()
    info.cbSize = ctypes.sizeof(info)
    if ctypes.windll.shell32.SHQueryRecycleBinW(None, ctypes.byref(info)) != 0:
        return 0, 0
    return info.i64Size, info.i64NumItems


def empty_recycle_bin():
    size, count = recycle_bin_info()
    if count == 0:
        return 0, 0, 0
    flags = 0x1 | 0x2 | 0x4  # без підтвердження, без прогресу, без звуку
    rc = ctypes.windll.shell32.SHEmptyRecycleBinW(None, None, flags)
    return (size, count, 0) if rc == 0 else (0, 0, count)


# ---------------------------------------------------------------- сканування й очищення

def scan(cat):
    """Повертає (байти, кількість_файлів), які можна звільнити."""
    if cat.key == "recycle":
        return recycle_bin_info()
    now = time.time()
    total = count = 0
    for root in unique_paths(cat):
        files, _ = walk(root)
        for _, size, mtime in files:
            if not cat.min_age or now - mtime >= cat.min_age:
                total += size
                count += 1
    return total, count


def remove_file(path):
    try:
        os.remove(path)
        return True
    except PermissionError:
        try:
            os.chmod(path, stat.S_IWRITE)  # знімаємо «лише для читання»
            os.remove(path)
            return True
        except OSError:
            return False
    except FileNotFoundError:
        return True
    except OSError:
        return False


def clean(cat):
    """Повертає (звільнено_байт, видалено_файлів, пропущено_зайнятих)."""
    if cat.key == "recycle":
        return empty_recycle_bin()
    now = time.time()
    freed = deleted = skipped = 0
    for root in unique_paths(cat):
        files, dirs = walk(root)
        for path, size, mtime in files:
            if cat.min_age and now - mtime < cat.min_age:
                continue
            if remove_file(path):
                freed += size
                deleted += 1
            else:
                skipped += 1
        for d in dirs:  # порожні підтеки прибираємо, саму кореневу теку залишаємо
            try:
                os.rmdir(d)
            except OSError:
                pass
    return freed, deleted, skipped
