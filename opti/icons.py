"""Іконки програм із exe-файлів (через Shell API) у вигляді зображень Pillow."""

import ctypes
import threading
from ctypes import wintypes

from PIL import Image

SHGFI_ICON, SHGFI_LARGEICON = 0x100, 0x0


class SHFILEINFOW(ctypes.Structure):
    _fields_ = [("hIcon", wintypes.HICON), ("iIcon", ctypes.c_int), ("dwAttributes", wintypes.DWORD),
                ("szDisplayName", wintypes.WCHAR * 260), ("szTypeName", wintypes.WCHAR * 80)]


class ICONINFO(ctypes.Structure):
    _fields_ = [("fIcon", wintypes.BOOL), ("xHotspot", wintypes.DWORD), ("yHotspot", wintypes.DWORD),
                ("hbmMask", wintypes.HBITMAP), ("hbmColor", wintypes.HBITMAP)]


class BITMAP(ctypes.Structure):
    _fields_ = [("bmType", wintypes.LONG), ("bmWidth", wintypes.LONG), ("bmHeight", wintypes.LONG),
                ("bmWidthBytes", wintypes.LONG), ("bmPlanes", wintypes.WORD), ("bmBitsPixel", wintypes.WORD),
                ("bmBits", ctypes.c_void_p)]


class BITMAPINFOHEADER(ctypes.Structure):
    _fields_ = [("biSize", wintypes.DWORD), ("biWidth", wintypes.LONG), ("biHeight", wintypes.LONG),
                ("biPlanes", wintypes.WORD), ("biBitCount", wintypes.WORD), ("biCompression", wintypes.DWORD),
                ("biSizeImage", wintypes.DWORD), ("biXPelsPerMeter", wintypes.LONG),
                ("biYPelsPerMeter", wintypes.LONG), ("biClrUsed", wintypes.DWORD),
                ("biClrImportant", wintypes.DWORD)]


_shell32, _user32, _gdi32 = ctypes.windll.shell32, ctypes.windll.user32, ctypes.windll.gdi32
_shell32.SHGetFileInfoW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, ctypes.POINTER(SHFILEINFOW),
                                    wintypes.UINT, wintypes.UINT]
_shell32.SHGetFileInfoW.restype = ctypes.c_size_t
_user32.GetIconInfo.argtypes = [wintypes.HICON, ctypes.POINTER(ICONINFO)]
_user32.DestroyIcon.argtypes = [wintypes.HICON]
_user32.GetDC.restype = wintypes.HDC
_user32.ReleaseDC.argtypes = [wintypes.HWND, wintypes.HDC]
_gdi32.GetObjectW.argtypes = [wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p]
_gdi32.GetDIBits.argtypes = [wintypes.HDC, wintypes.HBITMAP, wintypes.UINT, wintypes.UINT, ctypes.c_void_p,
                             ctypes.POINTER(BITMAPINFOHEADER), wintypes.UINT]
_gdi32.DeleteObject.argtypes = [wintypes.HANDLE]

_cache = {}
_lock = threading.Lock()


def _bitmap_pixels(hdc, hbitmap, w, h):
    header = BITMAPINFOHEADER(biSize=ctypes.sizeof(BITMAPINFOHEADER), biWidth=w, biHeight=-h, biPlanes=1,
                              biBitCount=32, biCompression=0)
    buf = ctypes.create_string_buffer(w * h * 4)
    if not _gdi32.GetDIBits(hdc, hbitmap, 0, h, buf, ctypes.byref(header), 0):
        return None
    return buf.raw


def _hicon_to_image(hicon):
    info = ICONINFO()
    if not _user32.GetIconInfo(hicon, ctypes.byref(info)):
        return None
    try:
        if not info.hbmColor:
            return None
        bmp = BITMAP()
        _gdi32.GetObjectW(info.hbmColor, ctypes.sizeof(bmp), ctypes.byref(bmp))
        w, h = bmp.bmWidth, bmp.bmHeight
        hdc = _user32.GetDC(None)
        try:
            color = _bitmap_pixels(hdc, info.hbmColor, w, h)
            mask = _bitmap_pixels(hdc, info.hbmMask, w, h) if info.hbmMask else None
        finally:
            _user32.ReleaseDC(None, hdc)
        if not color:
            return None
        img = Image.frombuffer("RGBA", (w, h), color, "raw", "BGRA", 0, 1).copy()
        if img.getextrema()[3][1] == 0 and mask:
            # старі іконки без альфа-каналу: прозорість береться з маски (біле — прозоре)
            alpha = Image.frombuffer("RGBA", (w, h), mask, "raw", "BGRA", 0, 1).convert("L")
            img.putalpha(alpha.point(lambda v: 255 - v))
        return img
    finally:
        if info.hbmColor:
            _gdi32.DeleteObject(info.hbmColor)
        if info.hbmMask:
            _gdi32.DeleteObject(info.hbmMask)


def exe_icon(path):
    """Іконка файлу 32×32 (Pillow RGBA) або None. Результат кешується."""
    if not path:
        return None
    key = path.lower()
    with _lock:
        if key in _cache:
            return _cache[key]
    ctypes.windll.ole32.CoInitializeEx(None, 2)  # Shell API потребує COM у потоці
    info = SHFILEINFOW()
    img = None
    if _shell32.SHGetFileInfoW(path, 0, ctypes.byref(info), ctypes.sizeof(info), SHGFI_ICON | SHGFI_LARGEICON):
        if info.hIcon:
            try:
                img = _hicon_to_image(info.hIcon)
            finally:
                _user32.DestroyIcon(info.hIcon)
    with _lock:
        _cache[key] = img
    return img
