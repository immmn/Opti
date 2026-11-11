"""Оптимізації Windows.

Кожна зміна оборотна: перед застосуванням початковий стан зберігається в backup,
а відкат повертає саме його (або стандартне значення Windows, якщо backup немає).
"""

import ctypes
import os
import re
import shutil
import tempfile
import winreg
from typing import NamedTuple

from . import hardware
from .backup import decode, encode
from .common import SYSTEM_DRIVE, human, is_admin, log, run, run_ps
from .i18n import t as tr

DWORD, SZ = winreg.REG_DWORD, winreg.REG_SZ
_DETECT = object()  # Context: обладнання ще не визначали

# Українські тексти лишаються в коді як істина для відсутнього ключа й для журналу,
# але весь інтерфейс читає назви через ключі: i18n.t("tweak.<id>.name").
NOTES = {
    "logoff": "Запрацює після повторного входу в Windows",
    "explorer": "Запрацює після перезапуску провідника (розділ «Інструменти»)",
    "reboot": "Запрацює після перезавантаження",
}


def has_battery():
    class SYSTEM_POWER_STATUS(ctypes.Structure):
        _fields_ = [("ACLineStatus", ctypes.c_ubyte), ("BatteryFlag", ctypes.c_ubyte),
                    ("BatteryLifePercent", ctypes.c_ubyte), ("SystemStatusFlag", ctypes.c_ubyte),
                    ("BatteryLifeTime", ctypes.c_ulong), ("BatteryFullLifeTime", ctypes.c_ulong)]
    status = SYSTEM_POWER_STATUS()
    try:
        if ctypes.windll.kernel32.GetSystemPowerStatus(ctypes.byref(status)):
            return status.BatteryFlag not in (128, 255)  # 128 — батареї немає, 255 — невідомо
    except Exception:
        pass
    return False


WIN11 = 22000


def windows_build(reg):
    """Номер збірки Windows (19045 — Windows 10 22H2, 22000+ — Windows 11). Невідомо — вважаємо найновішою."""
    r = reg.read("HKLM", r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber")
    try:
        return int(r[1])
    except (TypeError, ValueError):
        return 99999


class Context:
    """Усе, що оптимізації читають і змінюють. У тестах — фейкові реєстр і команди."""

    def __init__(self, reg, backup, runner=run, admin=None, battery=None, hardware=_DETECT, build=None):
        self.reg = reg
        self.backup = backup
        self.run = runner
        self.admin = is_admin() if admin is None else admin
        self.battery = has_battery() if battery is None else battery
        self._hardware = hardware
        self.build = windows_build(reg) if build is None else build

    @property
    def hardware(self):
        """hardware.Hardware або None. Визначається один раз і лише коли знадобиться (~1 с)."""
        if self._hardware is _DETECT:
            self._hardware = hardware.detect()
        return self._hardware


class Tweak:
    def __init__(self, id, name, desc, category, admin=False, recommended=False, note=None, min_build=0):
        self.id = id
        self.name = name
        self.desc = desc
        self.category = category
        self.admin = admin
        self.recommended = recommended  # bool або функція(ctx) -> bool
        self.note = note                # ключ із NOTES
        self.min_build = min_build      # найстаріша збірка Windows, де зміна має сенс (22000 — Windows 11)

    def description(self, ctx):
        return self.localized_desc

    @property
    def localized_name(self):
        """Назва з перекладу; ключ «tweak.<id>.name»."""
        return tr("tweak." + self.id + ".name", self.name)

    @property
    def localized_desc(self):
        """Опис з перекладу; ключ «tweak.<id>.desc»."""
        return tr("tweak." + self.id + ".desc", self.desc)

    @property
    def note_text(self):
        """Примітка про перезапуск (ключ «note.<id>») або порожній рядок."""
        return tr("note." + self.note, NOTES.get(self.note, "")) if self.note else ""

    def is_recommended(self, ctx):
        return self.recommended(ctx) if callable(self.recommended) else self.recommended

    def available(self, ctx):
        """(можна_змінювати, причина_якщо_ні)."""
        if ctx.build < self.min_build:
            return False, tr("reason.win11_only" if self.min_build >= WIN11 else "reason.newer_windows")
        if self.admin and not ctx.admin:
            return False, tr("reason.admin")
        return True, ""

    def is_applied(self, ctx):
        raise NotImplementedError

    def apply(self, ctx):
        raise NotImplementedError

    def revert(self, ctx):
        raise NotImplementedError


# ---------------------------------------------------------------- зміни реєстру

class V(NamedTuple):
    hive: str
    key: str
    name: str
    typ: int
    on: object       # значення, коли оптимізація застосована
    default: object  # стандарт Windows; None — значення за замовчуванням відсутнє


def _same(a, b):
    return a == b or str(a) == str(b)


class RegTweak(Tweak):
    def __init__(self, id, name, desc, category, values, **kw):
        super().__init__(id, name, desc, category, **kw)
        self.values = values

    def is_applied(self, ctx):
        for v in self.values:
            cur = ctx.reg.read(v.hive, v.key, v.name)
            if cur is None or not _same(cur[1], v.on):
                return False
        return True

    def _save_values(self, ctx):
        """Початковий стан усіх значень твіка (для backup і відкату при збої)."""
        saved = []
        for v in self.values:
            cur = ctx.reg.read(v.hive, v.key, v.name)
            saved.append({"hive": v.hive, "key": v.key, "name": v.name, "exists": cur is not None,
                          "type": cur[0] if cur else None, "value": encode(cur[1]) if cur else None})
        return saved

    def _restore_entry(self, ctx, e):
        if e["exists"]:
            ctx.reg.write(e["hive"], e["key"], e["name"], e["type"], decode(e["value"]))
        else:
            ctx.reg.delete(e["hive"], e["key"], e["name"])

    def _rollback(self, ctx, saved):
        """Найкраще з можливого: повертає значення до стану saved після збою apply."""
        for e in reversed(saved):
            try:
                self._restore_entry(ctx, e)
            except Exception as ex:
                log(f"не вдалося повернути {e['key']}\\{e['name']}: {ex}")

    def _write_values(self, ctx, saved, pairs):
        """Пише (значення, нове значення); при збої повертає вже записані й кидає далі."""
        done = 0
        try:
            for v, value in pairs:
                ctx.reg.write(v.hive, v.key, v.name, v.typ, value)
                done += 1
        except Exception:
            self._rollback(ctx, saved[:done])
            raise

    def apply(self, ctx):
        if not ctx.backup.has(self.id):
            saved = self._save_values(ctx)
            # backup зберігаємо лише після успішного запису: якщо твік не застосувався,
            # осиротілий запис змусив би «відкат» відновлювати те, що ніколи не змінювалося
            self._write_values(ctx, saved, [(v, v.on) for v in self.values])
            ctx.backup.set(self.id, saved)

    def _write_defaults(self, ctx):
        for v in self.values:
            if v.default is None:
                ctx.reg.delete(v.hive, v.key, v.name)
            else:
                ctx.reg.write(v.hive, v.key, v.name, v.typ, v.default)

    def revert(self, ctx):
        saved = ctx.backup.get(self.id)
        if saved:
            for e in saved:
                self._restore_entry(ctx, e)
        # якщо backup немає або він уже містив «оптимізовані» значення — ставимо стандарт Windows
        if not saved or self.is_applied(ctx):
            self._write_defaults(ctx)
        ctx.backup.remove(self.id)


# ---------------------------------------------------------------- драйвер UCPD

SECEDIT_TYPES = {DWORD: 4, SZ: 1}


def secedit_write(ctx, hive, key, name, typ, value):
    """Записує значення HKLM через шаблон безпеки (secedit.exe).

    Драйвер UCPD («User Choice Protection Driver», Windows 11 24H2+) блокує прямий
    запис певних значень — наприклад AllowNewsAndInterests (віджети) — навіть
    адміністратору ([WinError 5] Access is denied). secedit.exe підписаний Microsoft
    і відсутній у його списку заборонених процесів, тому цей шлях працює тоді,
    коли прямий запис реєстру відмовлено. Видалення значень UCPD не блокує.
    """
    if hive != "HKLM" or typ not in SECEDIT_TYPES:
        raise RuntimeError("через secedit можна записувати лише значення HKLM (DWORD/SZ)")
    kind = SECEDIT_TYPES[typ]
    data = str(int(value)) if typ == DWORD else '"%s"' % str(value).replace('"', '\\"')
    d = tempfile.mkdtemp(prefix="opti-secedit-")
    try:
        inf = os.path.join(d, "opti.inf")
        with open(inf, "w", encoding="utf-8", newline="\r\n") as f:
            f.write("[Version]\nsignature=\"$CHICAGO$\"\n\n[Registry Values]\n"
                    "MACHINE\\%s\\%s=%d,%s\n" % (key, name, kind, data))
        code, out = ctx.run(["secedit", "/configure", "/db", os.path.join(d, "opti.sdb"),
                             "/cfg", inf, "/quiet"])
        if code != 0:
            raise RuntimeError("secedit: код виходу %s %s" % (code, (out or "").strip()))
    finally:
        shutil.rmtree(d, ignore_errors=True)


class UcpdRegTweak(RegTweak):
    """RegTweak для значень, які блокує драйвер UCPD: прямий запис дає «Access is denied»
    навіть адміністратору, тому при відмові значення пишеться через secedit."""

    def _write_values(self, ctx, saved, pairs):
        done = 0
        try:
            for v, value in pairs:
                try:
                    ctx.reg.write(v.hive, v.key, v.name, v.typ, value)
                except PermissionError:
                    secedit_write(ctx, v.hive, v.key, v.name, v.typ, value)
                done += 1
        except Exception:
            self._rollback(ctx, saved[:done])
            raise


# ---------------------------------------------------------------- схема живлення

HIGH = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c"
ULTIMATE = "e9a42b02-d5df-448d-aa00-03f14749eb61"
BALANCED = "381b4222-f694-41f0-9685-ff5bb260df2e"
GUID_RE = re.compile(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}", re.I)
CREATED_PLANS = "_created_power_plans"  # схеми, які Opti створив сам (ключ у backup)


def active_scheme(ctx):
    _, out = ctx.run(["powercfg", "/getactivescheme"])
    m = GUID_RE.search(out)
    return m.group(0).lower() if m else None


class PowerPlanTweak(Tweak):
    def description(self, ctx):
        if ctx.battery:
            return self.localized_desc + " " + tr("tweak.power_plan.battery_note")
        return self.localized_desc

    def _high_plans(self, ctx):
        return {HIGH, ULTIMATE} | set(ctx.backup.get(CREATED_PLANS, []))

    def is_applied(self, ctx):
        return active_scheme(ctx) in self._high_plans(ctx)

    def apply(self, ctx):
        if not ctx.backup.has(self.id):
            ctx.backup.set(self.id, {"previous": active_scheme(ctx)})
        _, listing = ctx.run(["powercfg", "/list"])
        listing = listing.lower()
        created = ctx.backup.get(CREATED_PLANS, [])
        if HIGH in listing:
            target = HIGH
        elif any(g in listing for g in created):
            target = next(g for g in created if g in listing)
        else:
            # на ноутбуках із Modern Standby схема прихована — створюємо її копію
            code, out = ctx.run(["powercfg", "-duplicatescheme", HIGH])
            m = GUID_RE.search(out)
            if code != 0 or not m:
                raise RuntimeError("не вдалося створити схему «Висока продуктивність»: " + out.strip())
            target = m.group(0).lower()
            ctx.backup.set(CREATED_PLANS, created + [target])
        code, out = ctx.run(["powercfg", "/setactive", target])
        if code != 0:
            raise RuntimeError(out.strip() or "powercfg повернув помилку")

    def revert(self, ctx):
        previous = (ctx.backup.get(self.id) or {}).get("previous")
        if not previous or previous in self._high_plans(ctx):
            previous = BALANCED
        code, out = ctx.run(["powercfg", "/setactive", previous])
        if code != 0 and previous != BALANCED:
            code, out = ctx.run(["powercfg", "/setactive", BALANCED])
        if code != 0:
            raise RuntimeError(out.strip() or "powercfg повернув помилку")
        ctx.backup.remove(self.id)
        # схеми, які Opti створив сам, більше не потрібні: видаляємо, щоб не лишались у системі
        listing = ctx.run(["powercfg", "/list"])[1].lower()
        for guid in ctx.backup.get(CREATED_PLANS, []):
            if guid in listing:
                ctx.run(["powercfg", "/delete", guid])
        ctx.backup.remove(CREATED_PLANS)


# ---------------------------------------------------------------- служби

SERVICES = r"SYSTEM\CurrentControlSet\Services"
START_MODES = {2: "auto", 3: "demand", 4: "disabled"}


# Без цих служб ламаються Windows, оновлення, безпека, звук, мережа чи введення тексту.
# Opti їх не змінює ніколи — це перевіряє автотест.
PROTECTED_SERVICES = {
    "wuauserv", "usosvc", "bits", "cryptsvc", "trustedinstaller", "windefend", "wdnissvc", "mpssvc",
    "securityhealthservice", "sppsvc", "rpcss", "dcomlaunch", "rpceptmapper", "eventlog", "schedule", "winmgmt",
    "profsvc", "samss", "plugplay", "power", "gpsvc", "audiosrv", "audioendpointbuilder", "themes", "wsearch",
    "sysmain", "textinputmanagementservice", "tabletinputservice", "dhcp", "dnscache", "nsi", "netprofm",
    "wlansvc", "bfe", "lanmanworkstation", "appxsvc", "clipsvc", "installservice", "staterepository",
}


class ServiceTweak(Tweak):
    """Вимикає одну або кілька служб.

    services — {служба: стандартний режим Windows}; він потрібен для відкату, якщо backup немає.
    needs(ctx) — чому служба на цьому ПК потрібна (тоді вимкнути не можна) або "".
    """

    def __init__(self, id, name, desc, category, services, needs=None, **kw):
        super().__init__(id, name, desc, category, admin=True, **kw)
        self.services = services
        self.needs = needs

    def _read(self, ctx, service, value="Start"):
        r = ctx.reg.read("HKLM", rf"{SERVICES}\{service}", value)
        return r[1] if r else None

    def _present(self, ctx):
        """Служби з переліку, що є в цій Windows (у редакціях N, наприклад, немає WMPNetworkSvc)."""
        return [s for s in self.services if self._read(ctx, s) is not None]

    def _saved(self, ctx):
        saved = ctx.backup.get(self.id) or {}
        if "start" in saved:  # формат до 2.3: одна служба без назви
            saved = {next(iter(self.services)): saved}
        return dict(saved)

    def available(self, ctx):
        if not self._present(ctx):
            return False, "службу не знайдено"
        if self.needs and not self.is_applied(ctx):  # уже вимкнене завжди можна відкотити
            reason = self.needs(ctx)
            if reason:
                return False, reason
        return super().available(ctx)

    def is_applied(self, ctx):
        present = self._present(ctx)
        return bool(present) and all(self._read(ctx, s) == 4 for s in present)

    def apply(self, ctx):
        present = self._present(ctx)
        saved = self._saved(ctx)
        for s in present:
            if s not in saved:
                saved[s] = {"start": self._read(ctx, s), "delayed": self._read(ctx, s, "DelayedAutostart") == 1}
        ctx.backup.set(self.id, saved)
        errors = []
        for s in present:
            code, out = ctx.run(["sc", "config", s, "start=", "disabled"])
            if code != 0:
                errors.append(f"{s}: {out.strip()}")
                continue
            ctx.run(["sc", "stop", s])
        if errors:
            raise RuntimeError("; ".join(errors))

    def revert(self, ctx):
        saved = self._saved(ctx)
        errors = []
        for s in self._present(ctx):
            prev = saved.get(s) or {}
            start = prev.get("start")
            if start == 4:
                mode = "disabled"  # вимкнули ще до Opti — повертаємо вимкненою, а не типовою
            elif start in (2, 3):
                mode = "delayed-auto" if start == 2 and prev.get("delayed") else START_MODES[start]
            else:
                mode = self.services[s]  # backup немає — відкатуємо до типової для Windows
            code, out = ctx.run(["sc", "config", s, "start=", mode])
            if code != 0:
                errors.append(f"{s}: {out.strip()}")
                continue
            if mode in ("auto", "delayed-auto"):
                code, out = ctx.run(["sc", "start", s])
                if code != 0:
                    errors.append(f"{s}: {out.strip()}")
        if errors:
            raise RuntimeError("; ".join(errors))
        ctx.backup.remove(self.id)


def _hardware_reason(ctx, has, reason):
    hw = ctx.hardware
    if hw is None:
        return "не вдалося перевірити обладнання"
    return reason if has(hw) else ""


# ---------------------------------------------------------------- гібернація

def hiberfil_size():
    """Розмір hiberfil.sys або None. Звичайний stat на цей файл заборонений, scandir — ні."""
    drive = os.environ.get("SystemDrive", "C:") + "\\"
    try:
        with os.scandir(drive) as it:
            for e in it:
                if e.name.lower() == "hiberfil.sys":
                    return e.stat(follow_symlinks=False).st_size
    except OSError:
        pass
    return None


class HibernateTweak(Tweak):
    KEY = r"SYSTEM\CurrentControlSet\Control\Power"

    def description(self, ctx):
        size = hiberfil_size()
        extra = " " + tr("tweak.hibernation.frees", size=human(size), drive=SYSTEM_DRIVE) if size else ""
        return self.localized_desc + extra

    def is_applied(self, ctx):
        r = ctx.reg.read("HKLM", self.KEY, "HibernateEnabled")
        return r is not None and r[1] == 0

    def _set(self, ctx, state):
        code, out = ctx.run(["powercfg", "/hibernate", state])
        if code != 0:
            raise RuntimeError(out.strip() or "powercfg повернув помилку")

    def apply(self, ctx):
        if not ctx.backup.has(self.id):
            enabled = ctx.reg.read("HKLM", self.KEY, "HibernateEnabled")
            ctx.backup.set(self.id, {"was": enabled[1] if enabled else None,
                                     "existed": enabled is not None})
        self._set(ctx, "off")

    def revert(self, ctx):
        # якщо гібернацію вимкнули ще до Opti — повертаємо вимкненою, а не вмикаємо
        saved = ctx.backup.get(self.id) or {}
        self._set(ctx, "off" if saved.get("was") == 0 else "on")
        ctx.backup.remove(self.id)


# ---------------------------------------------------------------- налаштування DirectX

DX_KEY = r"Software\Microsoft\DirectX\UserGpuPreferences"
DX_VALUE = "DirectXUserGlobalSettings"


def parse_dx(text):
    """«SwapEffectUpgradeEnable=1;AutoHDREnable=1;» → {"SwapEffectUpgradeEnable": "1", ...} (порядок зберігається)."""
    result = {}
    for part in (text or "").split(";"):
        name, sep, value = part.partition("=")
        if sep and name.strip():
            result[name.strip()] = value.strip()
    return result


def format_dx(settings):
    return "".join(f"{k}={v};" for k, v in settings.items())


class DxSettingTweak(Tweak):
    """Один параметр у рядку DirectXUserGlobalSettings. Інші параметри рядка (Auto HDR, VRR) не зачіпаються."""

    def __init__(self, id, name, desc, category, setting, **kw):
        super().__init__(id, name, desc, category, **kw)
        self.setting = setting

    def _read(self, ctx):
        r = ctx.reg.read("HKCU", DX_KEY, DX_VALUE)
        return parse_dx(r[1] if r else "")

    def is_applied(self, ctx):
        return self._read(ctx).get(self.setting) == "1"

    def apply(self, ctx):
        current = self._read(ctx)
        if not ctx.backup.has(self.id):
            ctx.backup.set(self.id, {"had": self.setting in current, "value": current.get(self.setting)})
        current[self.setting] = "1"
        ctx.reg.write("HKCU", DX_KEY, DX_VALUE, SZ, format_dx(current))

    def revert(self, ctx):
        current = self._read(ctx)
        saved = ctx.backup.get(self.id) or {"had": False}
        if saved.get("had") and saved.get("value") not in (None, "1"):
            current[self.setting] = saved["value"]
        else:
            current.pop(self.setting, None)
        if current:
            ctx.reg.write("HKCU", DX_KEY, DX_VALUE, SZ, format_dx(current))
        else:
            ctx.reg.delete("HKCU", DX_KEY, DX_VALUE)
        ctx.backup.remove(self.id)


# ---------------------------------------------------------------- класичне контекстне меню

class ClassicMenuTweak(Tweak):
    """Windows 11: повне контекстне меню одразу, без «Показати додаткові параметри»."""
    CLSID = r"Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}"
    KEY = CLSID + r"\InprocServer32"

    def is_applied(self, ctx):
        return ctx.reg.key_exists("HKCU", self.KEY)

    def apply(self, ctx):
        if not ctx.backup.has(self.id):
            ctx.backup.set(self.id, {"clsid": self.CLSID})  # маркер: без нього applied_by_opti
        ctx.reg.write("HKCU", self.KEY, "", SZ, "")  # порожнє значення за замовчуванням — у цьому весь трюк

    def revert(self, ctx):
        ctx.reg.delete_tree("HKCU", self.CLSID)
        ctx.backup.remove(self.id)


# ---------------------------------------------------------------- перелік

EXPLORER = r"Software\Microsoft\Windows\CurrentVersion\Explorer"
CDM = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager"

PERF, GAMES, CLEAN, CONV, DISK = "Швидкодія", "Ігри", "Windows без зайвого", "Зручність", "Диск"
SERVICES_CAT, UPDATES, AV = "Служби", "Оновлення Windows", "Екран і звук"
# Ключі словника для категорій. Самі константи лишаються українськими — на них спираються
# CATEGORY_STYLE, підказки сторінки та журнал; інтерфейс бере переклад через category_title().
CATEGORY_KEYS = {PERF: "perf", GAMES: "games", AV: "av", CLEAN: "clean",
                 SERVICES_CAT: "services", UPDATES: "updates", CONV: "conv", DISK: "disk"}


def category_key(category):
    return CATEGORY_KEYS.get(category, category)


def category_title(category):
    return tr("cat." + category_key(category), category)
CATEGORY_ORDER = [PERF, GAMES, AV, CLEAN, SERVICES_CAT, UPDATES, CONV, DISK]
WU_POLICIES = r"SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate"
POLICIES = r"Software\Policies\Microsoft\Windows"

TWEAKS = [
    PowerPlanTweak(
        "power_plan", "Схема живлення «Висока продуктивність»",
        "Процесор не скидає частоту так агресивно, тож програми відгукуються швидше.",
        PERF, recommended=lambda ctx: not ctx.battery,
        admin=True),  # powercfg -duplicatescheme створює нову схему — це потребує підвищених прав
    RegTweak(
        "startup_delay", "Прибрати затримку автозапуску",
        "Windows штучно чекає ~10 секунд після входу, перш ніж запускати програми з автозапуску. "
        "Найкраще працює на SSD.",
        PERF, [V("HKCU", rf"{EXPLORER}\Serialize", "StartupDelayInMSec", DWORD, 0, None)],
        recommended=True),
    RegTweak(
        "menu_delay", "Пришвидшити появу меню",
        "Підменю відкриваються через 100 мс замість 400 мс.",
        PERF, [V("HKCU", r"Control Panel\Desktop", "MenuShowDelay", SZ, "100", "400")],
        recommended=True, note="logoff"),
    RegTweak(
        "web_search", "Пошук у «Пуску» без Bing",
        "Пошук шукає лише на комп'ютері: швидше, без інтернет-підказок і реклами.",
        PERF, [V("HKCU", r"Software\Policies\Microsoft\Windows\Explorer", "DisableSearchBoxSuggestions",
                 DWORD, 1, None),
               V("HKCU", r"Software\Microsoft\Windows\CurrentVersion\Search", "BingSearchEnabled",
                 DWORD, 0, None)],
        recommended=True, note="explorer"),
    RegTweak(
        "animations", "Вимкнути анімації вікон",
        "Вікна згортаються й розгортаються миттєво. Справа смаку: інтерфейс стає швидшим, але різкішим.",
        PERF, [V("HKCU", r"Control Panel\Desktop\WindowMetrics", "MinAnimate", SZ, "0", "1"),
               V("HKCU", rf"{EXPLORER}\Advanced", "TaskbarAnimations", DWORD, 0, 1)],
        note="logoff"),
    RegTweak(
        "transparency", "Вимкнути ефекти прозорості",
        "Панель завдань і меню стають непрозорими. Помітно на слабких відеокартах.",
        PERF, [V("HKCU", r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                 "EnableTransparency", DWORD, 0, 1)]),
    RegTweak(
        "game_dvr", "Вимкнути фоновий запис ігор",
        "Xbox Game Bar перестає постійно записувати геймплей у фоні, що може піднімати FPS.",
        GAMES, [V("HKCU", r"System\GameConfigStore", "GameDVR_Enabled", DWORD, 0, 1),
                V("HKCU", r"Software\Microsoft\Windows\CurrentVersion\GameDVR", "AppCaptureEnabled",
                  DWORD, 0, None)],
        recommended=True),
    RegTweak(
        "game_mode", "Увімкнути ігровий режим",
        "Windows віддає грі пріоритет і не встановлює оновлення під час гри.",
        GAMES, [V("HKCU", r"Software\Microsoft\GameBar", "AutoGameModeEnabled", DWORD, 1, None)],
        recommended=True),
    RegTweak(
        "mouse_accel", "Вимкнути прискорення миші",
        "Курсор рухається рівно стільки, скільки рухається миша. Потрібно для точного прицілювання.",
        GAMES, [V("HKCU", r"Control Panel\Mouse", "MouseSpeed", SZ, "0", "1"),
                V("HKCU", r"Control Panel\Mouse", "MouseThreshold1", SZ, "0", "6"),
                V("HKCU", r"Control Panel\Mouse", "MouseThreshold2", SZ, "0", "10")],
        note="logoff"),
    RegTweak(
        "gpu_scheduling", "Апаратне планування GPU",
        "Відеокарта сама керує своєю пам'яттю. На сучасних відеокартах може зменшити затримки.",
        GAMES, [V("HKLM", r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers", "HwSchMode", DWORD, 2, None)],
        admin=True, note="reboot", min_build=19041),
    RegTweak(
        "ads", "Без рекламних програм і порад",
        "Windows перестає сама встановлювати «рекомендовані» програми та ігри "
        "і показувати поради й пропозиції.",
        CLEAN, [V("HKCU", CDM, "SilentInstalledAppsEnabled", DWORD, 0, 1),
                V("HKCU", CDM, "SystemPaneSuggestionsEnabled", DWORD, 0, 1),
                V("HKCU", CDM, "SoftLandingEnabled", DWORD, 0, 1),
                V("HKCU", CDM, "SubscribedContent-338388Enabled", DWORD, 0, 1),
                V("HKCU", CDM, "SubscribedContent-338389Enabled", DWORD, 0, 1),
                V("HKCU", CDM, "SubscribedContent-353694Enabled", DWORD, 0, 1),
                V("HKCU", CDM, "SubscribedContent-353696Enabled", DWORD, 0, 1),
                V("HKCU", r"Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement",
                  "ScoobeSystemSettingEnabled", DWORD, 0, None)],
        recommended=True),
    RegTweak(
        "ad_id", "Вимкнути рекламний ідентифікатор",
        "Програми не зможуть відстежувати вас для персоналізованої реклами.",
        CLEAN, [V("HKCU", r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo", "Enabled", DWORD, 0, 1)],
        recommended=True),
    RegTweak(
        "copilot", "Вимкнути Copilot",
        "Прибирає вбудований помічник Copilot із Windows (політика Microsoft).",
        CLEAN, [V("HKCU", rf"{POLICIES}\WindowsCopilot", "TurnOffWindowsCopilot", DWORD, 1, None)],
        recommended=True, note="explorer"),
    RegTweak(
        "recall", "Вимкнути Recall",
        "Recall періодично робить знімки екрана, щоб «пам'ятати» вашу роботу. Вимкнення — приватність і "
        "менше фонового навантаження.",
        CLEAN, [V("HKCU", rf"{POLICIES}\WindowsAI", "DisableAIDataAnalysis", DWORD, 1, None)],
        recommended=True, min_build=26100),
    UcpdRegTweak(
        "widgets", "Вимкнути віджети",
        "Панель новин і погоди на панелі завдань більше не завантажується у фоні.",
        CLEAN, [V("HKLM", r"SOFTWARE\Policies\Microsoft\Dsh", "AllowNewsAndInterests", DWORD, 0, None)],
        admin=True, note="explorer", min_build=WIN11),
    DxSettingTweak(
        "windowed_opt", "Оптимізації для ігор у вікні",
        "Ігри у вікні й «вікні без рамки» отримують меншу затримку та змінну частоту оновлення (G-Sync, "
        "FreeSync) — як у повноекранному режимі.",
        AV, "SwapEffectUpgradeEnable", recommended=True, min_build=WIN11),
    RegTweak(
        "no_ducking", "Не приглушувати звук під час дзвінків",
        "Коли в Discord чи Teams починається розмова, Windows за замовчуванням тихшає все інше на 80%. "
        "Після зміни гра й музика звучать як були.",
        AV, [V("HKCU", r"Software\Microsoft\Multimedia\Audio", "UserDuckingPreference", DWORD, 3, None)],
        recommended=True),
    RegTweak(
        "wu_no_reboot", "Не перезавантажувати, поки ви за ПК",
        "Windows не перезавантажить комп'ютер сама, щоб встановити оновлення, поки ви в системі — лише нагадає. "
        "Оновлення безпеки й далі встановлюються.",
        UPDATES, [V("HKLM", rf"{WU_POLICIES}\AU", "NoAutoRebootWithLoggedOnUsers", DWORD, 1, None)],
        admin=True, recommended=True),
    RegTweak(
        "wu_no_drivers", "Не замінювати драйвери через Windows Update",
        "Windows Update перестає ставити свої драйвери поверх ваших (наприклад, старіший драйвер відеокарти). "
        "Вмикайте, коли вже встановили драйвери з сайтів виробників.",
        UPDATES, [V("HKLM", WU_POLICIES, "ExcludeWUDriversInQualityUpdate", DWORD, 1, None)],
        admin=True),
    RegTweak(
        "delivery_opt", "Не роздавати оновлення іншим ПК",
        "Оптимізація доставки може віддавати вже завантажені оновлення іншим комп'ютерам через ваш інтернет. "
        "Після зміни оновлення завантажуються лише з серверів Microsoft і ваш канал не використовується.",
        CLEAN, [V("HKLM", r"SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization", "DODownloadMode",
                  DWORD, 0, None)],
        admin=True),
    ServiceTweak(
        "diagtrack", "Вимкнути службу телеметрії",
        "Служба DiagTrack постійно збирає й надсилає дані в Microsoft. Безпеки та оновлень не стосується.",
        SERVICES_CAT, {"DiagTrack": "auto"}, recommended=True),
    ServiceTweak(
        "svc_rare", "Вимкнути рідко потрібні служби",
        "Факс, демо-режим для магазинів, менеджер офлайн-карт, доступ до бібліотеки Windows Media по мережі "
        "та відстеження ярликів на мережевих дисках. Удома вони не потрібні: менше фонової активності.",
        SERVICES_CAT, {"Fax": "demand", "RetailDemo": "demand", "MapsBroker": "delayed-auto",
                       "WMPNetworkSvc": "demand", "TrkWks": "auto"},
        recommended=True),
    ServiceTweak(
        "svc_print", "Вимкнути диспетчер друку",
        "Без принтера служба друку лише працює у фоні, а в ній були серйозні вразливості (PrintNightmare). "
        "Пропонується, лише коли принтера немає. "
        "Увага: «Друк у PDF» теж перестане працювати.",
        SERVICES_CAT, {"Spooler": "auto"},
        needs=lambda ctx: _hardware_reason(ctx, lambda hw: hw.printers, "є принтер — служба потрібна")),
    ServiceTweak(
        "svc_bluetooth", "Вимкнути служби Bluetooth",
        "Без Bluetooth-адаптера ці служби нічого не роблять. Пропонується, лише коли адаптера немає.",
        SERVICES_CAT, {"bthserv": "demand", "BTAGService": "demand"},
        needs=lambda ctx: _hardware_reason(ctx, lambda hw: hw.bluetooth, "є Bluetooth — служба потрібна")),
    ServiceTweak(
        "svc_biometric", "Вимкнути біометричну службу",
        "Потрібна лише для сканера відбитків чи камери Windows Hello. Пропонується, лише коли їх немає.",
        SERVICES_CAT, {"WbioSrvc": "demand"},
        needs=lambda ctx: _hardware_reason(ctx, lambda hw: hw.biometric, "є Windows Hello — служба потрібна")),
    ServiceTweak(
        "svc_xbox", "Вимкнути служби Xbox Live",
        "Потрібні лише для ігор з Xbox / Game Pass і входу в Xbox-акаунт (зокрема Minecraft з Microsoft Store). "
        "Steam, Epic та інших лаунчерів не стосується.",
        SERVICES_CAT, {"XblAuthManager": "demand", "XblGameSave": "demand", "XboxNetApiSvc": "demand"}),
    RegTweak(
        "sticky_keys", "Вимкнути залипання клавіш",
        "П'ятикратне натискання Shift більше не вискакує вікном залипання клавіш посеред гри.",
        GAMES, [V("HKCU", r"Control Panel\Accessibility\StickyKeys", "Flags", SZ, "506", "510"),
                V("HKCU", r"Control Panel\Accessibility\ToggleKeys", "Flags", SZ, "58", "62"),
                V("HKCU", r"Control Panel\Accessibility\Keyboard Response", "Flags", SZ, "122", "126")],
        recommended=True, note="logoff"),
    RegTweak(
        "dark_mode", "Темна тема Windows",
        "Темні вікна, «Пуск», панель завдань і програми, що підтримують тему.",
        CONV, [V("HKCU", r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme",
                 DWORD, 0, 1),
               V("HKCU", r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "SystemUsesLightTheme",
                 DWORD, 0, 1)]),
    ClassicMenuTweak(
        "classic_menu", "Класичне контекстне меню",
        "Правий клік одразу показує повне меню, без «Показати додаткові параметри».",
        CONV, note="explorer", min_build=WIN11),
    RegTweak(
        "show_ext", "Показувати розширення файлів",
        "Видно справжній тип файлу — так легше помітити підозрілий «фото.jpg.exe».",
        CONV, [V("HKCU", rf"{EXPLORER}\Advanced", "HideFileExt", DWORD, 0, 1)],
        recommended=True, note="explorer"),
    HibernateTweak(
        "hibernation", "Вимкнути гібернацію",
        "Видаляє файл hiberfil.sys. Режим глибокого сну та «швидкий запуск» стануть недоступні.",
        DISK, admin=True),
]

TWEAK_BY_ID = {t.id: t for t in TWEAKS}

# Профілі: що увімкнути (on) і що відкотити (off); решта лишається як є.
PROFILES = {
    "gaming": {"name": "Ігровий", "icon": "game", "grad": "violet",
               "desc": "Максимум FPS і мінімум відволікань",
               "on": ["power_plan", "game_dvr", "game_mode", "mouse_accel", "sticky_keys", "startup_delay",
                      "menu_delay", "gpu_scheduling", "windowed_opt", "no_ducking"], "off": []},
    "work": {"name": "Робочий", "icon": "apps", "grad": "blue",
             "desc": "Швидкий інтерфейс без реклами та підказок",
             "on": ["startup_delay", "menu_delay", "web_search", "ads", "ad_id", "copilot", "recall",
                    "classic_menu", "show_ext", "wu_no_reboot", "no_ducking"], "off": []},
    "laptop": {"name": "Ноутбук", "icon": "flash", "grad": "teal",
               "desc": "Довше від батареї, без зайвого у фоні",
               "on": ["startup_delay", "ads", "ad_id", "recall", "game_dvr", "transparency"],
               "off": ["power_plan"]},
    "max": {"name": "Максимум", "icon": "bolt", "grad": "orange",
            "desc": "Усе рекомендоване одразу",
            "on": "recommended", "off": []},
}


def profile_name(pid):
    """Назва профілю з перекладу («profile.<id>.name»)."""
    profile = PROFILES.get(pid)
    return tr(f"profile.{pid}.name", profile["name"] if profile else pid)


def profile_desc(pid):
    """Опис профілю з перекладу («profile.<id>.desc»)."""
    profile = PROFILES.get(pid)
    return tr(f"profile.{pid}.desc", profile["desc"] if profile else "")


def profile_targets(profile_id, ctx):
    """{tweak_id: бажаний стан} для профілю (лише доступні зміни)."""
    p = PROFILES[profile_id]
    on = [t.id for t in TWEAKS if t.is_recommended(ctx)] if p["on"] == "recommended" else p["on"]
    targets = {tid: True for tid in on}
    targets.update({tid: False for tid in p["off"]})
    return {tid: want for tid, want in targets.items()
            if tid in TWEAK_BY_ID and TWEAK_BY_ID[tid].available(ctx)[0]}


def applied_by_opti(ctx, events=()):
    """Зміни, що зараз діють і які застосував саме Opti: є запис у backup або останній запис історії —
    «увімкнено». events — записи історії від старих до нових."""
    last = {}
    for e in events:
        tid = (e.get("data") or {}).get("tweak")
        if tid and e.get("kind") in ("tweak_on", "tweak_off"):
            last[tid] = e["kind"]
    return [t for t in TWEAKS if (ctx.backup.has(t.id) or last.get(t.id) == "tweak_on") and t.is_applied(ctx)]


# ---------------------------------------------------------------- застосування

def apply_changes(ctx, changes, progress=None):
    """changes — список (tweak, увімкнути: bool). Повертає список (tweak, увімкнути, помилка|None)."""
    results = []
    for i, (tweak, enable) in enumerate(changes):
        if progress:
            progress(i, tweak)
        try:
            (tweak.apply if enable else tweak.revert)(ctx)
            log(f"{'Застосовано' if enable else 'Відкочено'}: {tweak.id}")
            results.append((tweak, enable, None))
        except Exception as e:
            log(f"ПОМИЛКА {tweak.id}: {e}")
            results.append((tweak, enable, str(e) or e.__class__.__name__))
    return results


def create_restore_point():
    """Створює точку відновлення Windows. Повертає (успіх, повідомлення)."""
    # Checkpoint-Computer навіть при помилці («Access denied» тощо) лишає код виходу 0:
    # це не-термінуюча помилка. Піднімаємо її через -ErrorAction Stop і читаємо результат
    # зі виводу, а не з коду виходу.
    code, out = run_ps('try { Checkpoint-Computer -Description "Opti" -RestorePointType '
                       '"MODIFY_SETTINGS" -ErrorAction Stop } catch { Write-Output ("ERR: " '
                       '+ $_.Exception.Message) }', timeout=600)
    out = out.strip()
    if "1440" in out:  # «точку вже створено протягом останніх 1440 хвилин»
        return True, "Windows дозволяє одну точку відновлення на добу — сьогоднішня вже є"
    if code == 0 and "ERR" not in out and "WARN" not in out:
        log("Створено точку відновлення")
        return True, "Точку відновлення створено"
    log(f"Точка відновлення не створена: {out or 'код виходу ' + str(code)}")
    return False, "Не вдалося створити точку відновлення (можливо, захист системи вимкнено)"
