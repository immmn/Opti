"""Монітори: частота оновлення, роздільна здатність, підключення, HDR і глибина кольору.

Частота й роздільна здатність — EnumDisplaySettings / ChangeDisplaySettingsEx (зміна оборотна);
назва, підключення, HDR — DisplayConfig API (QueryDisplayConfig + DisplayConfigGetDeviceInfo).
"""

import ctypes
from ctypes import wintypes

from .common import log

# ---------------------------------------------------------------- структури WinAPI


class DEVMODEW(ctypes.Structure):
    _fields_ = [("dmDeviceName", wintypes.WCHAR * 32), ("dmSpecVersion", wintypes.WORD),
                ("dmDriverVersion", wintypes.WORD), ("dmSize", wintypes.WORD), ("dmDriverExtra", wintypes.WORD),
                ("dmFields", wintypes.DWORD), ("dmPositionX", ctypes.c_long), ("dmPositionY", ctypes.c_long),
                ("dmDisplayOrientation", wintypes.DWORD), ("dmDisplayFixedOutput", wintypes.DWORD),
                ("dmColor", ctypes.c_short), ("dmDuplex", ctypes.c_short), ("dmYResolution", ctypes.c_short),
                ("dmTTOption", ctypes.c_short), ("dmCollate", ctypes.c_short), ("dmFormName", wintypes.WCHAR * 32),
                ("dmLogPixels", wintypes.WORD), ("dmBitsPerPel", wintypes.DWORD), ("dmPelsWidth", wintypes.DWORD),
                ("dmPelsHeight", wintypes.DWORD), ("dmDisplayFlags", wintypes.DWORD),
                ("dmDisplayFrequency", wintypes.DWORD), ("dmICMMethod", wintypes.DWORD),
                ("dmICMIntent", wintypes.DWORD), ("dmMediaType", wintypes.DWORD), ("dmDitherType", wintypes.DWORD),
                ("dmReserved1", wintypes.DWORD), ("dmReserved2", wintypes.DWORD),
                ("dmPanningWidth", wintypes.DWORD), ("dmPanningHeight", wintypes.DWORD)]


class LUID(ctypes.Structure):
    _fields_ = [("LowPart", wintypes.DWORD), ("HighPart", ctypes.c_long)]


class RATIONAL(ctypes.Structure):
    _fields_ = [("Numerator", ctypes.c_uint32), ("Denominator", ctypes.c_uint32)]


class PATH_SOURCE(ctypes.Structure):
    _fields_ = [("adapterId", LUID), ("id", ctypes.c_uint32), ("modeInfoIdx", ctypes.c_uint32),
                ("statusFlags", ctypes.c_uint32)]


class PATH_TARGET(ctypes.Structure):
    _fields_ = [("adapterId", LUID), ("id", ctypes.c_uint32), ("modeInfoIdx", ctypes.c_uint32),
                ("outputTechnology", ctypes.c_uint32), ("rotation", ctypes.c_uint32), ("scaling", ctypes.c_uint32),
                ("refreshRate", RATIONAL), ("scanLineOrdering", ctypes.c_uint32), ("targetAvailable", wintypes.BOOL),
                ("statusFlags", ctypes.c_uint32)]


class PATH_INFO(ctypes.Structure):
    _fields_ = [("sourceInfo", PATH_SOURCE), ("targetInfo", PATH_TARGET), ("flags", ctypes.c_uint32)]


class MODE_INFO(ctypes.Structure):
    _fields_ = [("infoType", ctypes.c_uint32), ("id", ctypes.c_uint32), ("adapterId", LUID),
                ("data", ctypes.c_byte * 48)]


class HEADER(ctypes.Structure):
    _fields_ = [("type", ctypes.c_uint32), ("size", ctypes.c_uint32), ("adapterId", LUID), ("id", ctypes.c_uint32)]


class SOURCE_NAME(ctypes.Structure):
    _fields_ = [("header", HEADER), ("viewGdiDeviceName", wintypes.WCHAR * 32)]


class TARGET_NAME(ctypes.Structure):
    _fields_ = [("header", HEADER), ("flags", ctypes.c_uint32), ("outputTechnology", ctypes.c_uint32),
                ("edidManufactureId", ctypes.c_uint16), ("edidProductCodeId", ctypes.c_uint16),
                ("connectorInstance", ctypes.c_uint32), ("monitorFriendlyDeviceName", wintypes.WCHAR * 64),
                ("monitorDevicePath", wintypes.WCHAR * 128)]


class ADVANCED_COLOR(ctypes.Structure):
    _fields_ = [("header", HEADER), ("value", ctypes.c_uint32), ("colorEncoding", ctypes.c_uint32),
                ("bitsPerColorChannel", ctypes.c_uint32)]


QDC_ONLY_ACTIVE_PATHS = 2
GET_SOURCE_NAME, GET_TARGET_NAME, GET_ADVANCED_COLOR = 1, 2, 9
ENUM_CURRENT_SETTINGS = -1
DM_BITSPERPEL, DM_PELSWIDTH, DM_PELSHEIGHT, DM_DISPLAYFREQUENCY = 0x40000, 0x80000, 0x100000, 0x400000
CDS_UPDATEREGISTRY, CDS_TEST = 0x1, 0x2
DISP_CHANGE_SUCCESSFUL = 0

# DISPLAYCONFIG_OUTPUT_TECHNOLOGY (див. заголовок d3dkmddi.h):
# -1/-2 приходять як беззнакові 0xFFFFFFFF/0xFFFFFFFE — це вбудовані панелі ноутбуків
CONNECTIONS = {0: "VGA", 4: "DVI", 5: "HDMI", 6: "LVDS", 10: "DisplayPort", 11: "вбудований DisplayPort",
               13: "вбудований", 14: "зовнішній (власний)", 15: "Miracast", 16: "дротове віддзеркалення",
               17: "віртуальне віддзеркалення", 18: "indirect virtual",
               0xFFFFFFFF: "вбудований екран", 0xFFFFFFFE: "вбудований екран (панель)"}


# ---------------------------------------------------------------- дані

class Monitor:
    def __init__(self, device, name="", connection="", width=0, height=0, hz=0, modes=(),
                 hdr_supported=False, hdr_on=False, bits=0):
        self.device = device          # «\\.\DISPLAY1»
        self.name = name or "Монітор"
        self.connection = connection  # «HDMI», «DisplayPort»…
        self.width, self.height, self.hz = width, height, hz
        self.modes = list(modes)      # [(ширина, висота, Гц)]
        self.hdr_supported, self.hdr_on = hdr_supported, hdr_on
        self.bits = bits              # біт на канал кольору (0 — невідомо)

    @property
    def max_hz(self):
        """Найвища частота за поточної роздільної здатності."""
        return max([hz for w_, h_, hz in self.modes if (w_, h_) == (self.width, self.height)] + [self.hz])

    @property
    def native(self):
        """Найбільша роздільна здатність, яку пропонує драйвер (зазвичай рідна для матриці)."""
        sizes = [(w_, h_) for w_, h_, _ in self.modes]
        return max(sizes, key=lambda s: s[0] * s[1]) if sizes else (self.width, self.height)

    @property
    def low_refresh(self):
        """Монітор уміє помітно більше Гц, ніж працює зараз (60 замість 144 тощо)."""
        return self.max_hz >= self.hz + 10 and self.max_hz > 60

    @property
    def not_native(self):
        nw, nh = self.native
        return nw * nh > self.width * self.height and self.width > 0

    @property
    def builtin(self):
        return self.connection in ("вбудований", "вбудований екран", "вбудований DisplayPort", "LVDS")


def _modes(device):
    user32 = ctypes.windll.user32
    result, i = set(), 0
    while True:
        m = DEVMODEW()
        m.dmSize = ctypes.sizeof(DEVMODEW)
        if not user32.EnumDisplaySettingsW(device, i, ctypes.byref(m)):
            break
        i += 1
        if m.dmBitsPerPel >= 24 and m.dmDisplayFrequency > 1:
            result.add((m.dmPelsWidth, m.dmPelsHeight, m.dmDisplayFrequency))
    return sorted(result)


def _current(device):
    m = DEVMODEW()
    m.dmSize = ctypes.sizeof(DEVMODEW)
    if not ctypes.windll.user32.EnumDisplaySettingsW(device, ENUM_CURRENT_SETTINGS, ctypes.byref(m)):
        return None
    return m


def _config_info():
    r"""{«\\.\DISPLAY1»: {"name", "connection", "hdr_supported", "hdr_on", "bits"}} з DisplayConfig."""
    user32 = ctypes.windll.user32
    n_paths, n_modes = ctypes.c_uint32(), ctypes.c_uint32()
    if user32.GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, ctypes.byref(n_paths), ctypes.byref(n_modes)):
        return {}
    paths, modes = (PATH_INFO * n_paths.value)(), (MODE_INFO * n_modes.value)()
    if user32.QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, ctypes.byref(n_paths), paths, ctypes.byref(n_modes), modes,
                                 None):
        return {}
    result = {}
    for p in paths[:n_paths.value]:
        src = SOURCE_NAME()
        src.header.type, src.header.size = GET_SOURCE_NAME, ctypes.sizeof(SOURCE_NAME)
        src.header.adapterId, src.header.id = p.sourceInfo.adapterId, p.sourceInfo.id
        if user32.DisplayConfigGetDeviceInfo(ctypes.byref(src)):
            continue
        tgt = TARGET_NAME()
        tgt.header.type, tgt.header.size = GET_TARGET_NAME, ctypes.sizeof(TARGET_NAME)
        tgt.header.adapterId, tgt.header.id = p.targetInfo.adapterId, p.targetInfo.id
        name = tgt.monitorFriendlyDeviceName if not user32.DisplayConfigGetDeviceInfo(ctypes.byref(tgt)) else ""
        color = ADVANCED_COLOR()
        color.header.type, color.header.size = GET_ADVANCED_COLOR, ctypes.sizeof(ADVANCED_COLOR)
        color.header.adapterId, color.header.id = p.targetInfo.adapterId, p.targetInfo.id
        ok = not user32.DisplayConfigGetDeviceInfo(ctypes.byref(color))
        result[src.viewGdiDeviceName] = {
            "name": name, "connection": CONNECTIONS.get(p.targetInfo.outputTechnology, ""),
            "hdr_supported": ok and bool(color.value & 1), "hdr_on": ok and bool(color.value & 2),
            "bits": color.bitsPerColorChannel if ok else 0}
    return result


def monitors():
    """Активні монітори. Без прав адміністратора, нічого не змінює."""
    try:
        info = _config_info()
    except (OSError, AttributeError):  # DisplayConfig немає (дуже стара Windows) — лише частоти
        info = {}
    result = []
    for device in info or _gdi_devices():
        cur = _current(device)
        if cur is None:
            continue
        extra = info.get(device, {})
        result.append(Monitor(device, extra.get("name", ""), extra.get("connection", ""), cur.dmPelsWidth,
                              cur.dmPelsHeight, cur.dmDisplayFrequency, _modes(device),
                              extra.get("hdr_supported", False), extra.get("hdr_on", False), extra.get("bits", 0)))
    return result


class DISPLAY_DEVICEW(ctypes.Structure):
    _fields_ = [("cb", wintypes.DWORD), ("DeviceName", wintypes.WCHAR * 32), ("DeviceString", wintypes.WCHAR * 128),
                ("StateFlags", wintypes.DWORD), ("DeviceID", wintypes.WCHAR * 128),
                ("DeviceKey", wintypes.WCHAR * 128)]


def _gdi_devices():
    devices, i = [], 0
    while True:
        dd = DISPLAY_DEVICEW()
        dd.cb = ctypes.sizeof(dd)
        if not ctypes.windll.user32.EnumDisplayDevicesW(None, i, ctypes.byref(dd), 0):
            return devices
        i += 1
        if dd.StateFlags & 1:  # DISPLAY_DEVICE_ATTACHED_TO_DESKTOP
            devices.append(dd.DeviceName)


# ---------------------------------------------------------------- зміна режиму

def set_mode(device, width, height, hz):
    """Перемикає монітор на режим. Спершу перевіряє (CDS_TEST), потім застосовує. Повертає True/False."""
    user32 = ctypes.windll.user32
    m = _current(device)
    if m is None:
        return False
    m.dmPelsWidth, m.dmPelsHeight, m.dmDisplayFrequency = width, height, hz
    m.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY
    if user32.ChangeDisplaySettingsExW(device, ctypes.byref(m), None, CDS_TEST, None) != DISP_CHANGE_SUCCESSFUL:
        return False
    ok = user32.ChangeDisplaySettingsExW(device, ctypes.byref(m), None, CDS_UPDATEREGISTRY, None) == \
        DISP_CHANGE_SUCCESSFUL
    log(f"Монітор {device}: {width}×{height} {hz} Гц — {'так' if ok else 'помилка'}")
    return ok


def best_mode(mon):
    """(ширина, висота, Гц): рідна роздільна здатність і найвища частота для неї."""
    nw, nh = mon.native
    return nw, nh, max(hz for w_, h_, hz in mon.modes if (w_, h_) == (nw, nh))
