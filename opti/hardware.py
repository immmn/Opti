"""Яке обладнання є на ПК — щоб пропонувати вимкнути лише ті служби, які тут справді не потрібні."""

import json
import re

from .common import run_ps

# Принтери читаються з реєстру, а не через Win32_Printer: той падає, якщо диспетчер друку вже зупинено.
HARDWARE_PS = (
    "$p = @(Get-ChildItem 'HKLM:\\SYSTEM\\CurrentControlSet\\Control\\Print\\Printers' -ErrorAction SilentlyContinue | "
    "ForEach-Object { [pscustomobject]@{ Name = $_.PSChildName; "
    "Port = [string](Get-ItemProperty $_.PSPath -ErrorAction SilentlyContinue).Port } }); "
    "$c = @(Get-CimInstance Win32_PnPEntity -Filter \"PNPClass='Bluetooth' OR PNPClass='Biometric'\" "
    "-ErrorAction Stop | ForEach-Object { [string]$_.PNPClass }); "
    "[pscustomobject]@{ Printers = $p; Classes = $c } | ConvertTo-Json -Compress -Depth 3")

# Віртуальні «принтери»: друк у PDF/XPS/OneNote/факс. Усе інше вважаємо справжнім принтером —
# краще не запропонувати вимкнути диспетчер друку, ніж зламати друк.
VIRTUAL_PORTS = {"portprompt:", "nul:", "shrfax:", "file:", "xpsport:"}
VIRTUAL_NAME = re.compile(r"\b(pdf|xps|onenote|fax)\b", re.I)


class Hardware:
    def __init__(self, printers=(), bluetooth=False, biometric=False):
        self.printers = list(printers)  # лише фізичні та мережеві принтери
        self.bluetooth = bluetooth
        self.biometric = biometric


def is_virtual_printer(name, port):
    return (port or "").strip().lower() in VIRTUAL_PORTS or bool(VIRTUAL_NAME.search(name or ""))


def parse(out):
    """Hardware з JSON-виводу HARDWARE_PS або None, якщо розібрати не вдалося."""
    start = out.find("{")
    if start < 0:
        return None
    try:
        data = json.loads(out[start:])
    except ValueError:
        return None
    printers = data.get("Printers") or []
    if isinstance(printers, dict):
        printers = [printers]
    classes = data.get("Classes") or []
    if isinstance(classes, str):
        classes = [classes]
    classes = {c.lower() for c in classes}
    return Hardware([p.get("Name", "") for p in printers if not is_virtual_printer(p.get("Name"), p.get("Port"))],
                    "bluetooth" in classes, "biometric" in classes)


def detect():
    """Hardware або None (тоді служби, що залежать від обладнання, не пропонуються)."""
    code, out = run_ps(HARDWARE_PS, timeout=30)
    return parse(out) if code == 0 else None
