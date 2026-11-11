"""Знімки інтерфейсу Opti — для перевірки, що вигляд не змінився.

Робить два речі:
  1) JSON із деревом віджетів кожної сторінки (клас, геометрія, текст, колір) —
     це точне порівняння структури;
  2) PNG-знімки вікна через PrintWindow (ctypes) — візуальне порівняння.

PrintWindow з PW_RENDERFULLCONTENT знімає вікно навіть тоді, коли воно перекрите
іншим вікном, тож знімки не залежать від того, що десь відкрите.

Стабільність: перед знімком програма «заспокоюється» — таймери зупиняються,
Spinner'и ставляться на фіксовану фазу, а показники, які залежать від системи
(завантаження процесора, лічильники процесів), фіксуються. Тому два запуски
дають однакові знімки, і порівняння чутливе до реальних змін вигляду.

Запуск:
    python tools/ui_snapshot.py --out base            # зняти базу
    python tools/ui_snapshot.py --compare base after # порівняти два набори
"""

import argparse
import ctypes
import json
import os
import sys
import time
from ctypes import wintypes

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)

from PIL import Image  # noqa: E402

user32 = ctypes.WinDLL("user32", use_last_error=True)
gdi32 = ctypes.WinDLL("gdi32", use_last_error=True)

PW_RENDERFULLCONTENT = 0x00000002
DIB_RGB_COLORS = 0


class BITMAPINFOHEADER(ctypes.Structure):
    _fields_ = [("biSize", wintypes.DWORD), ("biWidth", ctypes.c_int),
                ("biHeight", ctypes.c_int), ("biPlanes", wintypes.WORD),
                ("biBitCount", wintypes.WORD), ("biCompression", wintypes.DWORD),
                ("biSizeImage", wintypes.DWORD), ("biXPelsPerMeter", ctypes.c_long),
                ("biYPelsPerMeter", ctypes.c_long), ("biClrUsed", wintypes.DWORD),
                ("biClrImportant", wintypes.DWORD)]


# ---------------------------------------------------------------- знімок вікна

def capture_window(hwnd, path=None):
    """Знімає вікно за hwnd. Повертає PIL-зображення або None."""
    rect = wintypes.RECT()
    if not user32.GetWindowRect(wintypes.HWND(hwnd), ctypes.byref(rect)):
        return None
    width, height = rect.right - rect.left, rect.bottom - rect.top
    if width <= 0 or height <= 0:
        return None

    hdc = user32.GetWindowDC(wintypes.HWND(hwnd))
    mem_dc = gdi32.CreateCompatibleDC(hdc)
    bitmap = gdi32.CreateCompatibleBitmap(hdc, width, height)
    gdi32.SelectObject(mem_dc, bitmap)
    user32.PrintWindow(wintypes.HWND(hwnd), mem_dc, PW_RENDERFULLCONTENT)

    header = BITMAPINFOHEADER()
    header.biSize = ctypes.sizeof(header)
    header.biWidth = width
    header.biHeight = -height
    header.biPlanes = 1
    header.biBitCount = 32
    header.biCompression = 0
    buf = ctypes.create_string_buffer(width * height * 4)
    gdi32.GetDIBits(mem_dc, bitmap, 0, height, buf, ctypes.byref(header), DIB_RGB_COLORS)

    img = Image.frombuffer("RGBA", (width, height), buf, "raw", "BGRA", 0, 1).convert("RGB")

    gdi32.DeleteObject(bitmap)
    gdi32.DeleteDC(mem_dc)
    user32.ReleaseDC(wintypes.HWND(hwnd), hdc)

    if path:
        img.save(path)
    return img


# ---------------------------------------------------------------- дерево віджетів

def _opt(widget, name):
    try:
        value = widget.cget(name)
    except Exception:
        return None
    if isinstance(value, (str, int, float, bool)):
        return value
    return str(value)


def widget_tree(widget, depth=0, max_depth=40):
    """Структура віджета: клас, геометрія, текст, колір + діти."""
    node = {
        "class": widget.winfo_class(),
        "text": _opt(widget, "text"),
        "bg": _opt(widget, "bg"),
        "fg": _opt(widget, "fg"),
        "width": widget.winfo_reqwidth(),
        "height": widget.winfo_reqheight(),
    }
    if depth >= max_depth:
        return node
    children = []
    try:
        for child in widget.winfo_children():
            children.append(widget_tree(child, depth + 1, max_depth))
    except Exception:
        pass
    if children:
        node["children"] = children
    return node


def flatten(tree, out=None, path=""):
    """Плоский список віджетів: шлях -> опис. Зручно порівнювати рядками."""
    if out is None:
        out = []
    here = "%s/%s" % (path, tree["class"])
    out.append({
        "path": here,
        "class": tree["class"],
        "text": tree.get("text"),
        "bg": tree.get("bg"),
        "fg": tree.get("fg"),
        "width": tree.get("width"),
        "height": tree.get("height"),
    })
    for i, child in enumerate(tree.get("children", [])):
        flatten(child, out, "%s[%d]" % (here, i))
    return out


# ---------------------------------------------------------------- стабілізація

def _walk(widget, cls, out=None):
    if out is None:
        out = []
    try:
        for child in widget.winfo_children():
            if isinstance(child, cls):
                out.append(child)
            _walk(child, cls, out)
    except Exception:
        pass
    return out


def quiesce(app):
    """Гасить таймери й анімації, щоб знімок був однаковим щоразу."""
    from opti.ui import widgets as w

    # 0) ховаємо курсор: наведення на картку змінює її вигляд (hover-обведення)
    try:
        user32.SetCursorPos(2000, 2000)
    except Exception:
        pass
    app.root.update()
    time.sleep(0.05)
    app.root.update()

    # 1) даємо анімаціям (переїзд «капсули» меню, поява сторінки) добігти кінця,
    #    щоб підсвічування активного пункту стояло на одному місці.
    deadline = time.perf_counter() + 0.6
    while time.perf_counter() < deadline:
        app.root.update()
        time.sleep(0.01)

    # 2) зупиняємо всі таймери програми
    try:
        for aid in app.root.tk.call("after", "info"):
            try:
                app.root.after_cancel(aid)
            except Exception:
                pass
    except Exception:
        pass

    # 3) однакова фаза для анімацій, що лишилися (Skeleton, Spinner)
    now = time.perf_counter()
    for sk in _walk(app.root, w.Skeleton):
        sk._start = now
        sk._last_indices = None
        sk._draw()          # перемальовуємо з фіксованої фази
    for sp in _walk(app.root, w.Spinner):
        sp.running = False
        sp.configure(image="")
    for seg in _walk(app.root, w.Segmented):
        seg._draw()

    # 4) показники, що залежать від системи, фіксуємо
    try:
        monitor = app.monitor
        monitor._frozen = True
        monitor.cpu.clear()
        monitor.cpu.append(0.0)
        monitor.ram.clear()
        monitor.ram.append(0.0)
        monitor.disk.clear()
        monitor.disk.append(0)
        monitor.net_down.clear()
        monitor.net_down.append(0)
        monitor.net_up.clear()
        monitor.net_up.append(0)
        monitor.mem = None
    except Exception:
        pass

    app.root.update_idletasks()
    app.root.update()
    try:
        user32.SetCursorPos(2000, 2000)
    except Exception:
        pass
    app.root.update()


# ---------------------------------------------------------------- знімки сторінок

def snapshot(out_dir):
    """Знімає всі сторінки програми. Повертає шлях до каталогу зі знімками."""
    from opti.ui.app import App, TITLES

    os.makedirs(out_dir, exist_ok=True)
    app = App("overview", hidden=True)
    app._prewarm_pages()
    app.root.deiconify()
    app.root.geometry("1180x820+40+40")
    app.root.update_idletasks()
    app.root.update()

    raw = app.root.winfo_id()
    hwnd = int(raw, 16) if isinstance(raw, str) else int(raw)

    trees = {}
    for key in TITLES:
        app.show(key)
        app.root.update_idletasks()
        app.root.update()
        page = app.pages.get(key)
        if page is None:
            continue
        quiesce(app)
        trees[key] = flatten(widget_tree(page))

        img = capture_window(hwnd)
        if img is not None:
            img.save(os.path.join(out_dir, "%s.png" % key))

    with open(os.path.join(out_dir, "widgets.json"), "w", encoding="utf-8") as f:
        json.dump(trees, f, ensure_ascii=False, indent=1, sort_keys=True)

    app.quit()
    return out_dir


# ---------------------------------------------------------------- порівняння

# Елементи, які показують живі системні значення й тому відрізняються від запуску
# до запуску: завантаження процесора, обсяг пам'яті, лічильники процесів.
DYNAMIC_TEXT = (
    "%", "ГБ", "МБ", "процес", "зайнято", "Пі��",
)


def _is_dynamic_text(x, y):
    """Чи відмінюється лише текст із живим системним значенням."""
    a, b = str(x["text"] or ""), str(y["text"] or "")
    if a == b:
        return False
    # той самий текст, але змінене число всередині
    import re
    stripped_a = re.sub(r"[\d.,]+", "#", a)
    stripped_b = re.sub(r"[\d.,]+", "#", b)
    return stripped_a == stripped_b


def compare(base_dir, other_dir, pixel_tolerance=0.5):
    """Порівнює два набори знімків. Повертає 0, якщо все збіглося."""
    with open(os.path.join(base_dir, "widgets.json"), encoding="utf-8") as f:
        base = json.load(f)
    with open(os.path.join(other_dir, "widgets.json"), encoding="utf-8") as f:
        other = json.load(f)

    problems = 0
    if set(base) != set(other):
        print("РІЗНИЙ набір сторінок: %s" % (set(base) ^ set(other)))
        problems += 1

    for key in sorted(set(base) & set(other)):
        b, o = base[key], other[key]
        if len(b) != len(o):
            print("%-12s: різне число віджетів: %d -> %d" % (key, len(b), len(o)))
            problems += 1
            continue
        diffs = []
        dynamic = []
        for x, y in zip(b, o):
            if x["class"] != y["class"]:
                diffs.append("%s: клас %s -> %s" % (x["path"], x["class"], y["class"]))
            elif x["text"] != y["text"]:
                if _is_dynamic_text(x, y):
                    dynamic.append("%s: %r -> %r" % (x["path"], x["text"], y["text"]))
                else:
                    diffs.append("%s: текст %r -> %r" % (x["path"], x["text"], y["text"]))
            elif x["bg"] != y["bg"] or x["fg"] != y["fg"]:
                diffs.append("%s: колір %s/%s -> %s/%s"
                             % (x["path"], x["bg"], x["fg"], y["bg"], y["fg"]))
            elif x["width"] != y["width"] or x["height"] != y["height"]:
                diffs.append("%s: розмір %sx%s -> %sx%s"
                             % (x["path"], x["width"], x["height"], y["width"], y["height"]))
        if diffs:
            print("%-12s: %d відмінностей" % (key, len(diffs)))
            for d in diffs[:12]:
                print("    " + d)
            if len(diffs) > 12:
                print("    ... ще %d" % (len(diffs) - 12))
            problems += len(diffs)
        else:
            note = " (%d живих значень відрізняються)" % len(dynamic) if dynamic else ""
            print("%-12s: збігається (%d віджетів)%s" % (key, len(b), note))
            for d in dynamic[:4]:
                print("      динамічно: " + d)

    # порівняння картинок
    for name in sorted(os.listdir(base_dir)):
        if not name.endswith(".png") or name.startswith("diff_"):
            continue
        p1 = os.path.join(base_dir, name)
        p2 = os.path.join(other_dir, name)
        if not os.path.exists(p2):
            print("%s: немає в другому наборі" % name)
            problems += 1
            continue
        i1 = Image.open(p1).convert("RGB")
        i2 = Image.open(p2).convert("RGB")
        if i1.size != i2.size:
            print("%s: різний розмір %s -> %s" % (name, i1.size, i2.size))
            problems += 1
            continue
        diff = sum(1 for a, b in zip(i1.getdata(), i2.getdata()) if a != b)
        total = i1.size[0] * i1.size[1]
        pct = 100.0 * diff / total
        ok = pct < pixel_tolerance
        print("%s: %s (відмінних пікселів %.3f %%)" % (name, "OK" if ok else "РОЗБІЙНІСТЬ", pct))
        if not ok:
            problems += 1

    print()
    print("результат: %s" % ("ЗБІГАЄТЬСЯ" if problems == 0 else "%d розбіжностей" % problems))
    return 0 if problems == 0 else 1


def main():
    ap = argparse.ArgumentParser(description="Знімки інтерфейсу Opti")
    ap.add_argument("--out", default="", help="каталог для знімків")
    ap.add_argument("--compare", nargs=2, metavar=("BASE", "OTHER"), help="порівняти два набори")
    args = ap.parse_args()

    if args.compare:
        return compare(*args.compare)

    out = args.out or os.path.join(ROOT, "build", "ui_snapshot")
    snapshot(out)
    print("знімки: %s" % out)
    return 0


if __name__ == "__main__":
    sys.exit(main())
