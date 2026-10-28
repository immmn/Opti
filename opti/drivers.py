"""Які драйвери потрібні: пристрої з проблемами, відеокарта, материнська плата / модель ноутбука.

Opti нічого не завантажує сам — лише показує, чого бракує, і веде на офіційні сайти виробників.
"""

import json
import re

from .common import run_ps
from .i18n import t as tr

SCAN_PS = (
    "$p = @(Get-CimInstance Win32_PnPEntity -Filter 'ConfigManagerErrorCode <> 0' -ErrorAction Stop | "
    "ForEach-Object { [pscustomobject]@{ Name = [string]$_.Name; Class = [string]$_.PNPClass; "
    "Code = [int]$_.ConfigManagerErrorCode; Id = [string]($_.HardwareID | Select-Object -First 1) } }); "
    "$g = @(Get-CimInstance Win32_VideoController | ForEach-Object { [pscustomobject]@{ Name = [string]$_.Name; "
    "Id = [string]$_.PNPDeviceID; Version = [string]$_.DriverVersion; "
    "Date = $(if ($_.DriverDate) { $_.DriverDate.ToString('yyyy-MM-dd') } else { '' }) } }); "
    "$b = Get-CimInstance Win32_BaseBoard | Select-Object -First 1; $c = Get-CimInstance Win32_ComputerSystem; "
    "$cp = Get-CimInstance Win32_ComputerSystemProduct; $cpu = Get-CimInstance Win32_Processor | Select-Object -First 1; "
    "[pscustomobject]@{ Problems = $p; Gpus = $g; BoardVendor = [string]$b.Manufacturer; Board = [string]$b.Product; "
    "Vendor = [string]$c.Manufacturer; Model = [string]$c.Model; Family = [string]$cp.Version; "
    "Type = [int]$c.PCSystemType; Cpu = [string]$cpu.Manufacturer } | ConvertTo-Json -Compress -Depth 4")

# ConfigManagerErrorCode → пояснення. 22 (вимкнено вручну) і 45 (не під'єднано) — не проблема.
IGNORED_CODES = {22, 45}
NO_DRIVER = 28
CODE_TEXT = {
    NO_DRIVER: "drv.code.no_driver", 1: "drv.code.bad_config", 3: "drv.code.broken",
    10: "drv.code.not_started", 14: "drv.code.needs_reboot", 18: "drv.code.reinstall",
    31: "drv.code.not_working", 37: "drv.code.no_start", 39: "drv.code.no_load",
    43: "drv.code.reported_error", 48: "drv.code.blocked",
    52: "drv.code.unsigned",
}

GPU_VENDORS = {  # PCI VEN → (виробник, програма з драйверами, посилання)
    "10de": ("NVIDIA", "NVIDIA App", "https://www.nvidia.com/en-us/software/nvidia-app/"),
    "1002": ("AMD", "AMD Software: Adrenalin Edition", "https://www.amd.com/en/support/download/drivers.html"),
    "8086": ("Intel", "Intel Driver & Support Assistant", "https://www.intel.com/content/www/us/en/support/detect.html"),
}

# Ключове слово в назві виробника → (назва, сторінка підтримки / завантаження драйверів)
SUPPORT = [
    ("asus", "ASUS", "https://www.asus.com/support/download-center/"),
    ("micro-star", "MSI", "https://www.msi.com/support/download"),
    ("msi", "MSI", "https://www.msi.com/support/download"),
    ("gigabyte", "Gigabyte", "https://www.gigabyte.com/Support"),
    ("asrock", "ASRock", "https://www.asrock.com/support/index.asp"),
    ("lenovo", "Lenovo", "https://pcsupport.lenovo.com/"),
    ("hewlett", "HP", "https://support.hp.com/drivers"),
    ("hp", "HP", "https://support.hp.com/drivers"),
    ("dell", "Dell", "https://www.dell.com/support/home"),
    ("acer", "Acer", "https://www.acer.com/support"),
    ("microsoft", "Microsoft Surface", "https://support.microsoft.com/surface/download-drivers-and-firmware-for-surface"),
    ("samsung", "Samsung", "https://www.samsung.com/support/"),
    ("huawei", "Huawei", "https://consumer.huawei.com/support/"),
    ("biostar", "Biostar", "https://www.biostar.com.tw/app/en/support/download.php"),
]
CHIPSET = {
    "amd": ("drv.chip_amd.title", "drv.chip_amd.desc",
            "https://www.amd.com/en/support/download/drivers.html"),
    "intel": ("drv.chip_intel.title", "drv.chip_intel.desc",
              "https://www.intel.com/content/www/us/en/support/detect.html"),
}
# Значення-заглушки, які збирачі ПК лишають замість виробника/моделі
PLACEHOLDER = re.compile(r"to be filled|system manufacturer|system product|default string|o\.e\.m|^\s*$", re.I)


class Device:
    def __init__(self, name, cls, code, hardware_id):
        self.name = name or tr("drv.unknown_device")
        self.cls = cls
        self.code = code
        self.hardware_id = hardware_id

    @property
    def problem(self):
        return tr(CODE_TEXT.get(self.code, ""), tr("drv.code_other", code=self.code))


class Gpu:
    def __init__(self, name, pnp_id, version, date):
        self.name = name
        m = re.search(r"VEN_([0-9A-F]{4})", pnp_id or "", re.I)
        self.vendor_id = m.group(1).lower() if m else ""
        self.version = version
        self.date = date

    @property
    def basic(self):
        """Стандартний драйвер Windows — справжній драйвер відеокарти не встановлено."""
        return "basic display" in self.name.lower() or "базов" in self.name.lower() or self.vendor_id == "1414"

    @property
    def vendor(self):
        return GPU_VENDORS.get(self.vendor_id, ("", "", ""))[0]

    @property
    def friendly_version(self):
        """NVIDIA: 32.0.16.1714 → 617.14 (як у панелі NVIDIA). Інші — як є."""
        if self.vendor_id == "10de":
            digits = self.version.replace(".", "")[-5:]
            if len(digits) == 5 and digits.isdigit():
                return f"{digits[:3]}.{digits[3:]}"
        return self.version


class Link:
    def __init__(self, title, desc, url, icon="download", urgent=False):
        self.title = title
        self.desc = desc
        self.url = url
        self.icon = icon
        self.urgent = urgent


class Report:
    def __init__(self, problems=(), gpus=(), board_vendor="", board="", vendor="", model="", family="",
                 laptop=False, cpu_vendor=""):
        self.problems = list(problems)
        self.gpus = list(gpus)
        self.board_vendor = board_vendor
        self.board = board
        self.vendor = vendor
        self.model = model
        self.family = family
        self.laptop = laptop
        self.cpu_vendor = cpu_vendor

    @property
    def missing(self):
        return [d for d in self.problems if d.code == NO_DRIVER]

    @property
    def machine(self):
        """(виробник, модель), за якими шукати драйвери, і чи це материнська плата.

        Ноутбук чи готовий ПК — за моделлю ПК; саморобний ПК (модель — заглушка на кшталт «System Product
        Name») — за материнською платою.
        """
        if not PLACEHOLDER.search(self.vendor) and not PLACEHOLDER.search(self.model) and (
                self.laptop or self.model.lower() != self.board.lower()):
            lenovo = "lenovo" in self.vendor.lower() and not PLACEHOLDER.search(self.family)
            return self.vendor, self.family if lenovo else self.model, False  # у Lenovo Model — це код типу
        if not PLACEHOLDER.search(self.board_vendor):
            return self.board_vendor, self.board, True
        return "", "", False


def _what(laptop, board):
    """Що саме шукаємо драйвери для: ноутбука, материнської плати чи всього ПК."""
    return tr("drv.what_laptop") if laptop else tr("drv.what_board") if board else tr("drv.what_pc")


def _support(vendor):
    # збіг по префксу, а не по \b: реальні значення виробників — «ASUSTeK COMPUTER INC.»,
    # «Hewlett-Packard», тож \b{key}\b не збігається
    v = (vendor or "").lower()
    for key, name, url in SUPPORT:
        if key.lower() in v:
            return name, url
    return None


def parse(out):
    start = out.find("{")
    if start < 0:
        return None
    try:
        data = json.loads(out[start:])
    except ValueError:
        return None

    def items(key):
        v = data.get(key) or []
        return [v] if isinstance(v, dict) else v

    problems = [Device(p.get("Name"), p.get("Class"), p.get("Code", 0), p.get("Id"))
                for p in items("Problems") if p.get("Code", 0) not in IGNORED_CODES]
    gpus = [Gpu(g.get("Name", ""), g.get("Id", ""), g.get("Version", ""), g.get("Date", "")) for g in items("Gpus")]
    cpu = (data.get("Cpu") or "").lower()
    return Report(problems, gpus, data.get("BoardVendor") or "", data.get("Board") or "", data.get("Vendor") or "",
                  data.get("Model") or "", data.get("Family") or "", data.get("Type") == 2,
                  "amd" if "amd" in cpu else "intel" if "intel" in cpu else "")


def scan():
    code, out = run_ps(SCAN_PS, timeout=60)
    return parse(out) if code == 0 else None


def links(report):
    """Що й звідки встановити — список Link, найважливіше спершу."""
    result = []
    for g in report.gpus:
        vendor = GPU_VENDORS.get(g.vendor_id)
        if vendor:
            name, app, url = vendor
            if g.basic:
                result.append(Link(tr("drv.gpu_title", vendor=name), tr("drv.gpu_basic", app=app), url,
                                   "monitor", True))
            else:
                result.append(Link(f"{name}: {app}", tr("drv.gpu_have", name=g.name, version=g.friendly_version,
                                                        date=g.date) if g.date
                                   else tr("drv.gpu_have_nodate", name=g.name, version=g.friendly_version),
                                   url, "monitor"))
        elif g.basic:
            result.append(Link(tr("drv.gpu_title", vendor=""), tr("drv.gpu_basic_generic"), "ms-settings:windowsupdate",
                               "monitor", True))
    vendor, model, board = report.machine
    support = _support(vendor)
    what = _what(report.laptop, board)
    if support:
        name, url = support
        result.append(Link(tr("drv.support_title", what=what, vendor=name, model=model).strip(), tr("drv.support_desc"),
                           url, "chip", bool(report.missing)))
    elif vendor:
        query = f"{vendor} {model} drivers".strip().replace(" ", "+")
        result.append(Link(tr("drv.support_title", what=what, vendor=vendor, model=model).strip(), tr("drv.search_desc"),
                           f"https://www.bing.com/search?q={query}", "chip", bool(report.missing)))
    if not report.laptop and report.cpu_vendor in CHIPSET:
        title, desc, url = CHIPSET[report.cpu_vendor]
        if url not in {link.url for link in result}:  # Intel DSA уже може бути посиланням для відеокарти Intel
            result.append(Link(tr(title), tr(desc), url, "speed"))
    result.append(Link(tr("drv.wu_title"), tr("drv.wu_desc"), "ms-settings:windowsupdate-optionalupdates", "sync",
                       bool(report.missing)))
    return result
