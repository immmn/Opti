"""Стан ліцензії Windows і Office, ключ із BIOS, введення власного ключа.

Лише штатні механізми Windows (служба ліцензування, той самий шлях, що й slmgr).
Повні ключі не записуються в журнал і не показуються в інтерфейсі.
"""

import base64
import json
import re

from .common import log, run_elevated, run_ps
from .i18n import t as tr

WINDOWS_APP = "55c92734-d682-4d71-983e-d6ec3f16059f"
OFFICE_APP = "0ff1ce15-a989-479d-af46-f275c6370663"

STATUS_PS = (
    "$p = @(Get-CimInstance SoftwareLicensingProduct -Filter 'PartialProductKey IS NOT NULL' -ErrorAction Stop | "
    "ForEach-Object { [pscustomobject]@{ App = [string]$_.ApplicationID; Name = [string]$_.Name; "
    "Desc = [string]$_.Description; Status = [int]$_.LicenseStatus; Key = [string]$_.PartialProductKey; "
    "Grace = [int]$_.GracePeriodRemaining } }); "
    "$s = Get-CimInstance SoftwareLicensingService; $oa3 = [string]$s.OA3xOriginalProductKey; "
    "$c2r = Get-ItemProperty 'HKLM:\\SOFTWARE\\Microsoft\\Office\\ClickToRun\\Configuration' -ErrorAction SilentlyContinue; "
    "[pscustomobject]@{ Products = $p; Oa3 = $(if ($oa3) { $oa3.Substring($oa3.Length - 5) } else { '' }); "
    "Oa3Desc = [string]$s.OA3xOriginalProductKeyDescription; C2R = [string]$c2r.ProductReleaseIds; "
    "M365 = (Test-Path 'HKCU:\\Software\\Microsoft\\Office\\16.0\\Common\\Licensing\\LicensingNext') } "
    "| ConvertTo-Json -Compress -Depth 4")

STATUS_TEXT = {0: "lic.s0", 1: "lic.s1", 2: "lic.s2", 3: "lic.s3", 4: "lic.s4", 5: "lic.s5", 6: "lic.s6"}
STATUS_FALLBACK = {0: "не ліцензовано", 1: "активовано", 2: "пробний період",
                   3: "пільговий період (змінилося обладнання)", 4: "неоригінальна копія",
                   5: "не активовано", 6: "розширений пільговий період"}

VOLUME = "корпоративна"
# Канал ліцензії як є (українська) — його показуємо через channel_text(), щоб у іншій мові
# підпис перекладався, а тести й журнал лишалися з українським значенням.
CHANNELS = [("VOLUME", VOLUME), ("OEM", "OEM — ключ виробника ПК"), ("RETAIL", "роздрібна")]
CHANNEL_KEYS = {"корпоративна": "lic.ch_volume", "OEM — ключ виробника ПК": "lic.ch_oem",
                "роздрібна": "lic.ch_retail"}


def channel_text(channel):
    """Назва каналу ліцензії поточною мовою."""
    return tr(CHANNEL_KEYS[channel], channel) if channel in CHANNEL_KEYS else channel

KEY_RE = re.compile(r"^[A-Z0-9]{5}(-[A-Z0-9]{5}){4}$")


class Product:
    def __init__(self, name, channel, status, partial_key, grace_minutes):
        self.name = name
        self.channel = channel
        self.status = status
        self.partial_key = partial_key
        self.grace_minutes = grace_minutes

    @property
    def volume(self):
        """Корпоративна ліцензія — її активує організація, якій вона належить."""
        return self.channel == VOLUME

    @property
    def activated(self):
        return self.status == 1

    @property
    def status_text(self):
        """Статус ліцензії поточною мовою; у пільговий період додається термін у днях."""
        key = STATUS_TEXT.get(self.status)
        text = tr(key, STATUS_FALLBACK[self.status]) if key is not None else tr("lic.other", status=self.status)
        if self.status in (2, 3, 6) and self.grace_minutes:
            text += tr("lic.grace", days=max(1, self.grace_minutes // 1440))
        return text


class License:
    def __init__(self, windows=None, office=(), bios_key="", bios_key_desc="", office_c2r="", m365=False):
        self.windows = windows          # Product або None
        self.office = list(office)      # Product для кожної ліцензії Office
        self.bios_key = bios_key        # останні 5 символів ключа з BIOS або ""
        self.bios_key_desc = bios_key_desc
        self.office_c2r = office_c2r    # ідентифікатори встановленого Office (Click-to-Run)
        self.m365 = m365                # Microsoft 365: ліцензія через обліковий запис


def _channel(desc):
    upper = desc.upper()
    return next((text for marker, text in CHANNELS if marker in upper), "")


def _name(raw):
    """«Windows(R), Professional edition» → «Windows Professional»; «Office 16, Office16StandardVL_…
    edition» → «Office 16 StandardVL» (після «_» іде лише службовий тип ліцензії)."""
    family, _, edition = raw.partition(", ")
    family = family.replace("(R)", "").strip()
    edition = re.sub(r"\s*edition$", "", edition, flags=re.I)
    edition = re.sub(r"^Office\d+", "", edition)
    edition = edition.split("_")[0]
    return f"{family} {edition}".strip()


def parse(out):
    """License з JSON-виводу STATUS_PS або None."""
    start = out.find("{")
    if start < 0:
        return None
    try:
        data = json.loads(out[start:])
    except ValueError:
        return None
    products = data.get("Products") or []
    if isinstance(products, dict):
        products = [products]
    windows, office = None, []
    for p in products:
        item = Product(_name(p.get("Name", "")), _channel(p.get("Desc", "")), p.get("Status", 0),
                       p.get("Key", ""), p.get("Grace", 0))
        app = (p.get("App") or "").lower()
        if app == WINDOWS_APP:
            # кілька ключів Windows буває рідко; беремо активований, якщо він є
            if windows is None or (item.activated and not windows.activated):
                windows = item
        elif app == OFFICE_APP:
            office.append(item)
    return License(windows, office, data.get("Oa3") or "", data.get("Oa3Desc") or "",
                   data.get("C2R") or "", bool(data.get("M365")))


def status():
    code, out = run_ps(STATUS_PS, timeout=60)
    return parse(out) if code == 0 else None


def normalize_key(text):
    """Ключ у форматі XXXXX-XXXXX-XXXXX-XXXXX-XXXXX або None, якщо формат неправильний."""
    key = re.sub(r"[\s\-–—]", "", (text or "").upper())
    if len(key) != 25:
        return None
    key = "-".join(key[i:i + 5] for i in range(0, 25, 5))
    return key if KEY_RE.match(key) else None


# Коди виходу скрипта: 0 — активовано, 1 — ключ не прийнято, 2 — ключ встановлено, але активація не вдалася,
# 3 — у BIOS немає ключа.
_ACTIVATE = (
    "$ErrorActionPreference = 'Stop'; $s = Get-CimInstance SoftwareLicensingService; {get_key} "
    "try {{ Invoke-CimMethod -InputObject $s -MethodName InstallProductKey -Arguments @{{ ProductKey = $k }} "
    "| Out-Null; Invoke-CimMethod -InputObject $s -MethodName RefreshLicenseStatus | Out-Null }} catch {{ exit 1 }}; "
    "try {{ Get-CimInstance SoftwareLicensingProduct -Filter \"ApplicationID='{app}' AND PartialProductKey IS NOT NULL\" "
    "| ForEach-Object {{ Invoke-CimMethod -InputObject $_ -MethodName Activate | Out-Null }} }} catch {{ exit 2 }}; exit 0")

RESULT_TEXT = {0: "lic.r0",
               1: "lic.r1",
               2: "lic.r2",
               3: "lic.r3",
               None: "lic.r_none"}


def result_text(code):
    """Пояснення результату активації поточною мовою."""
    return tr(RESULT_TEXT.get(code, RESULT_TEXT[2]))


def activation_script(key=None):
    """PowerShell-скрипт: встановити ключ (свій або з BIOS, якщо key=None) і активувати Windows."""
    if key is None:
        get_key = "$k = [string]$s.OA3xOriginalProductKey; if (-not $k) { exit 3 };"
    else:
        if not KEY_RE.match(key):  # у скрипт потрапляє лише перевірений ключ — інакше можна було б вставити код
            raise ValueError("неправильний формат ключа")
        get_key = f"$k = '{key}';"
    return _ACTIVATE.format(get_key=get_key, app=WINDOWS_APP)


def activate(key=None):
    """Встановлює ключ і активує Windows (запит UAC). Повертає код із RESULT_TEXT."""
    encoded = base64.b64encode(activation_script(key).encode("utf-16-le")).decode("ascii")
    code = run_elevated("powershell.exe", "-NoProfile -NonInteractive -ExecutionPolicy Bypass -WindowStyle Hidden "
                        f"-EncodedCommand {encoded}", timeout_ms=180_000)
    source = "з BIOS" if key is None else f"…{key[-5:]}"
    log(f"Активація Windows (ключ {source}): код {code}")
    return code if code in RESULT_TEXT else 2
