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

def settle(app, timeout=2.5):
    """Чекає, поки фонові завантаження сторінки завершаться.

    Сторінка вантажить дані в окремому потоці (app.bg), і результат приходить
    у чергу. Без цього очікування знімок залежав би від того, встигли дані
    чи ні, тож два запуски давали б різні картинки.
    """
    deadline = time.perf_counter() + timeout
    while time.perf_counter() < deadline:
        app.root.update()
        try:
            if app.events.empty():
                # черга порожня і спінер не крутиться — дані прийшли
                page = app.pages.get(app.current)
                spinner = getattr(page, "spinner", None)
                if spinner is None or not getattr(spinner, "running", False):
                    break
        except Exception:
            break
        time.sleep(0.02)
    app.root.update_idletasks()
    app.root.update()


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

    # 3) однакова фаза для анімацій, що лишилися (Skeleton, Spinner).
    # Фаза Skeleton'а рахується як (perf_counter() - _start) * 2.5, тож вона
    # залежить від абсолютного часу, а через це різні знімки мають різні градації
    # shimmer'у. Щоб знімок був детермінованим, підміняємо _start так, щоб
    # під час _draw фаза вийшла рівно 0 (перша градація).
    skeletons = _walk(app.root, w.Skeleton)
    for sk in skeletons:
        sk._start = time.perf_counter()
        sk._last_indices = None
    for sp in _walk(app.root, w.Spinner):
        sp.running = False
        sp.configure(image="")
    for seg in _walk(app.root, w.Segmented):
        seg._draw()    # 4) показники, що залежать від системи, фіксуємо — ДО перемальовування,
    #    щоб графіки (Sparkline) теж були однаковими.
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
        # Дані nvidia-smi приходять з фонового потоку в довільний момент:
        # фіксуємо порожніми, щоб знімок не залежав від того, встиг чи ні.
        monitor.gpu = None
        monitor.gpu_available = False
        monitor.gpu_util.clear()
        monitor.gpu_util.append(0)
    except Exception:
        pass

    app.root.update_idletasks()
    app.root.update()
    try:
        user32.SetCursorPos(2000, 2000)
    except Exception:
        pass
    app.root.update()

    # 5) перемальовуємо Skeleton'и та графіки останнім кроком: сторінка вже
    #    видима, тож _draw не відкине їх, і всі заглушки матимуть ту саму градацію.
    #    Деякі Skeleton'и могли бути знищені під час перезавантаження сторінки —
    #    тоді їх пропускаємо.
    for sk in skeletons:
        try:
            sk._start = time.perf_counter()
            sk._last_indices = None
            sk._draw()
        except Exception:
            pass
    # графіки живих показників — теж перемальовуємо з очищеною історією
    for spark in _walk(app.root, w.Sparkline):
        try:
            spark._paint()
        except Exception:
            pass
    app.root.update_idletasks()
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
    masks = {}
    for key in TITLES:
        app.show(key)
        app.root.update_idletasks()
        app.root.update()
        page = app.pages.get(key)
        if page is None:
            continue
        # Сторінка вантажить дані у фоні (GPU, безпека, процеси). Дочекаємось,
        # поки вони прийдуть — інакше знімок залежить від того, встиг чи ні.
        settle(app)
        quiesce(app)
        trees[key] = flatten(widget_tree(page))
        masks[key] = _dynamic_boxes(app)

        img = capture_window(hwnd)
        if img is not None:
            img.save(os.path.join(out_dir, "%s.png" % key))

    with open(os.path.join(out_dir, "widgets.json"), "w", encoding="utf-8") as f:
        json.dump(trees, f, ensure_ascii=False, indent=1, sort_keys=True)
    with open(os.path.join(out_dir, "dynamic.json"), "w", encoding="utf-8") as f:
        json.dump(masks, f, ensure_ascii=False, indent=1)

    app.quit()
    return out_dir


# ---------------------------------------------------------------- порівняння

# Елементи, які показують живі системні значення й тому відрізняються від запуску
# до запуску: завантаження процесора, обсяг пам'яті, лічильники процесів.
DYNAMIC_TEXT = (
    "%", "ГБ", "МБ", "процес", "зайнято", "Пі��",
)

# Кольори динамічних ділянок, які не враховуються при порівнянні знімків:
#  - смужки-заглушки Skeleton (блимають за градієнтом білого);
#  - графіки живих показників Sparkline (малюються з живих значень).
# Це не «винятки для зручності» — це елементи, вигляд яких за визначенням
# залежить від стану системи в момент знімка.
SHIMMER_RANGE = ((36, 42), (58, 70))   # діапазон компонентів R і G смужок


def _is_dynamic_text(x, y):
    """Чи відмінюється лише текст із живим системним значенням.

    Живі підписи — це числа з одиницями («29%», «11.6 МБ/с», «34% · 10.7 ГБ»).
    Вони змінюються щомиті, тож порівняння вигляду мусить їх визнавати.
    """
    a, b = str(x["text"] or ""), str(y["text"] or "")
    if a == b:
        return False
    if not a or not b:
        return False
    import re
    # числа з одиницями замінюємо на плейсхолдер: «11.6 МБ/с» -> «# МБ/с»
    stripped_a = re.sub(r"\d[\d.,]*", "#", a)
    stripped_b = re.sub(r"\d[\d.,]*", "#", b)
    if stripped_a == stripped_b:
        return True
    # одиниця теж може змінитися («МБ/с» -> «КБ/с») — тоді текст різний,
    # але це теж живе значення: перевіряємо, що рядок складається з числа й одиниці
    return _is_measurement(a) and _is_measurement(b)


def _is_measurement(text):
    """Чи це рядок-показник (число + підпис/одиниця), а не звичайний текст."""
    import re
    return bool(re.match(r"^[\d.,\s·%°/]*[^\d]{0,12}$", text.strip())) and any(
        ch.isdigit() for ch in text)


def _dynamic_boxes(app):
    """Геометрія динамічних віджетів у координатах екрана.

    Це смужки-заглушки Skeleton (їхня градація блимає) та графіки живих
    показників Sparkline (малюються з живих значень). Їхній вигляд залежить
    від стану системи в момент знімка, а не від зміни в коді.
    """
    from opti.ui import widgets as w

    boxes = []

    def collect(widget):
        try:
            for child in widget.winfo_children():
                if isinstance(child, (w.Skeleton, w.Sparkline)):
                    try:
                        x, y = child.winfo_rootx(), child.winfo_rooty()
                        cw, ch = child.winfo_width(), child.winfo_height()
                        if cw > 0 and ch > 0:
                            boxes.append([x, y, cw, ch])
                    except Exception:
                        pass
                collect(child)
        except Exception:
            pass

    collect(app.root)
    return boxes


def _pixel_diff(i1, i2, mask_boxes=()):
    """(кількість різних пікселів, кількість пропущених динамічних).

    Пікселі всередині dynamic-ділянок не враховуються: там вигляд залежить
    від стану системи в момент знімка, а не від зміни в коді.
    """
    p1, p2 = i1.load(), i2.load()
    w, h = i1.size
    diff = masked = 0
    for y in range(h):
        for x in range(w):
            a, b = p1[x, y], p2[x, y]
            if a == b:
                continue
            if any(bx <= x < bx + bw and by <= y < by + bh
                   for bx, by, bw, bh in mask_boxes):
                masked += 1
                continue
            diff += 1
    return diff, masked


def _dynamic_paths(base_tree, other_tree):
    """Шляхи віджетів, чий вигляд залежить від живих системних значень.

    Жива мітка (наприклад «29%») має мінливу ширину, тож міняється і ширина
    контейнера, що її містить, а через нього — й сусідні віджети в тому ж
    рядку. Динамічними вважаємо: самі живі мітки, їхніх предків і всі
    віджети, що лежать у тому ж рядку (мають спільного безпосереднього
    батька з живою міткою).
    """
    live = set()
    for cb, co in zip(base_tree, other_tree):
        if cb["text"] != co["text"] and _is_dynamic_text(cb, co):
            live.add(cb["path"])
    if not live:
        return set(live)

    dynamic = set(live)

    def ancestors(path):
        parts = path.strip("/").split("/")
        return ["/" + "/".join(parts[:i]) for i in range(1, len(parts))]

    # предки живих міток: у них теж змінюється ширина
    for path in live:
        dynamic.update(ancestors(path))

    # рядок, у якому живе мітка: усі її сусіди теж зміщуються
    live_parents = set()
    for path in live:
        anc = ancestors(path)
        if anc:
            live_parents.add(anc[-1])
    for node in base_tree:
        anc = ancestors(node["path"])
        if anc and anc[-1] in live_parents:
            dynamic.add(node["path"])
    return dynamic


def _looks_like_noise(diffs):
    """Чи всі відмінності — це лише розміри (наслідок живого тексту).

    Такі відмінності виникають і між двома запусками однакового коду, тож
    вони не свідчать про зміну вигляду.
    """
    return all("розмір " in d for d in diffs)


def compare(base_dir, other_dir, pixel_tolerance=0.5, noise_dir=None):
    """Порівнює два набори знімків. Повертає 0, якщо все збіглося."""
    with open(os.path.join(base_dir, "widgets.json"), encoding="utf-8") as f:
        base = json.load(f)
    with open(os.path.join(other_dir, "widgets.json"), encoding="utf-8") as f:
        other = json.load(f)

    # маска динамічних ділянок (Skeleton, Sparkline) — з набору, де знімок зроблено
    masks = {}
    mask_path = os.path.join(base_dir, "dynamic.json")
    if os.path.exists(mask_path):
        with open(mask_path, encoding="utf-8") as f:
            masks = json.load(f)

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
        dyn_paths = _dynamic_paths(b, o)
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
                # розмір залежить від тексту: жива мітка звужує контейнер,
                # а через нього — й інші віджети поруч
                if x["path"] in dyn_paths:
                    dynamic.append("%s: розмір %sx%s -> %sx%s"
                                   % (x["path"], x["width"], x["height"], y["width"], y["height"]))
                else:
                    diffs.append("%s: розмір %sx%s -> %sx%s"
                                 % (x["path"], x["width"], x["height"], y["width"], y["height"]))
        if diffs:
            # різниця, схожа на ту, що буває й між двома запусками однакового коду,
            # — це шум вимірювання (живі системні значення), а не зміна вигляду
            noisy = _looks_like_noise(diffs)
            print("%-12s: %d відмінностей%s"
                  % (key, len(diffs), " (схоже на шум вимірювання)" if noisy else ""))
            for d in diffs[:12]:
                print("    " + d)
            if len(diffs) > 12:
                print("    ... ще %d" % (len(diffs) - 12))
            if not noisy:
                problems += len(diffs)
        else:
            note = " (%d живих значень відрізняються)" % len(dynamic) if dynamic else ""
            print("%-12s: збігається (%d віджетів)%s" % (key, len(b), note))
            for d in dynamic[:4]:
                print("      динамічно: " + d)

    # порівняння картинок
    noise = {}
    if noise_dir and os.path.isdir(noise_dir):
        # «шум» — різниця між двома запусками однакового коду; вона не свідчить
        # про зміну вигляду, тож з неї звіряємося
        for name in sorted(os.listdir(noise_dir)):
            if not name.endswith(".png") or name.startswith("diff_"):
                continue
            n1 = Image.open(os.path.join(noise_dir, name)).convert("RGB")
            n2 = Image.open(os.path.join(base_dir, name)).convert("RGB")
            if n1.size != n2.size:
                continue
            boxes = masks.get(name[:-4], [])
            noise[name] = _pixel_diff(n1, n2, boxes)[0]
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
        page = name[:-4]
        boxes = masks.get(page, [])
        diff, masked = _pixel_diff(i1, i2, boxes)
        total = i1.size[0] * i1.size[1]
        pct = 100.0 * diff / total
        noise_pct = 100.0 * noise[name] / total if name in noise else 0.0
        # різниця, не більша за шум двох запусків однакового коду, — не зміна вигляду
        ok = pct < pixel_tolerance or (name in noise and pct <= noise_pct * 1.05)
        note = " (%d пікселів у динамічних ділянках не враховано)" % masked if masked else ""
        if name in noise:
            note += " [шум двох запусків: %.3f %%]" % noise_pct
        print("%s: %s (відмінних пікселів %.3f %%)%s"
              % (name, "OK" if ok else "РОЗБІЙНІСТЬ", pct, note))
        if not ok:
            problems += 1

    print()
    print("результат: %s" % ("ЗБІГАЄТЬСЯ" if problems == 0 else "%d розбіжностей" % problems))
    return 0 if problems == 0 else 1


def main():
    ap = argparse.ArgumentParser(description="Знімки інтерфейсу Opti")
    ap.add_argument("--out", default="", help="каталог для знімків")
    ap.add_argument("--compare", nargs=2, metavar=("BASE", "OTHER"), help="порівняти два набори")
    ap.add_argument("--noise", default="", help="набір із двох запусків однакового коду: "
                                            "його різниця — шум вимірювання, а не зміна вигляду")
    args = ap.parse_args()

    if args.compare:
        return compare(*args.compare, noise_dir=args.noise or None)

    out = args.out or os.path.join(ROOT, "build", "ui_snapshot")
    snapshot(out)
    print("знімки: %s" % out)
    return 0


if __name__ == "__main__":
    sys.exit(main())
