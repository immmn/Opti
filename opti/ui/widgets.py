"""Компоненти інтерфейсу: теми, картки, кнопки, перемикачі, індикатори, графіки, анімації, діалоги."""

import ctypes
import math
import random
import threading
import time
import tkinter as tk
import tkinter.font as tkfont
from tkinter import ttk

from . import gfx
from ..i18n import t as tr

def _main_thread_only(cls):
    """Об'єкти Tk (змінні, зображення) можна знищувати лише в головному потоці. Збирач сміття Python
    інколи спрацьовує у фоновому — тоді звільнення пропускаємо (мізерний витік замість збою)."""
    original = cls.__del__

    def __del__(self, current=threading.current_thread, main=threading.main_thread):
        # функції потоків збережено наперед: під час завершення програми модулі вже вивантажено
        try:
            if current() is main():
                original(self)
        except Exception:
            pass
    cls.__del__ = __del__


_main_thread_only(tk.Variable)
_main_thread_only(tk.Image)

# ---------------------------------------------------------------- теми

# Контраст виміряно за WCAG 2.1 до поверхні картки: FAINT ≥ 4.5:1 (дрібний текст),
# BORDER ≥ 1.3:1 (рамка має бути помітною). Див. tests/test_design.py.
DARK = dict(
    BG="#0d111a", SIDEBAR="#090c13", CARD="#151a26", CARD_HI="#1a2030", SUBTLE="#111622", BORDER="#2f3a4e",
    BORDER_HI="#3a4560", TEXT="#e9edf5", MUTED="#8b94a7", FAINT="#808ea8", TRACK="#252c3c",
    BTN="#1e2535", BTN_HI="#283148", BTN_BORDER="#2c354a", TOGGLE_OFF="#2b3346",
    PILL=("#1c2744", "#25204a"), PILL_HOVER="#121826", SEG_BG="#121722", SEG_PILL="#263049",
    OK_FG="#34d399", OK_BG="#10291f", WARN_FG="#fbbf24", WARN_BG="#2d2412", ERR_FG="#f87171", ERR_BG="#3a1a1f",
    INFO_FG="#c4b5fd", INFO_BG="#2a2146", CYAN_FG="#7dd3fc", CYAN_BG="#0f2a36", NEUTRAL_BG="#1d2433",
    BANNER_BG="#1d1910", BANNER_BORDER="#3a3120", BANNER_FG="#e8c47a", NOTE="#d6a756",
    TOAST="#1b2232", TOAST_BORDER="#2f3a52", SCROLL="#2a3346", SCROLL_HI="#3a4766",
    DANGER_BG="#33191f", DANGER_HI="#47202a", DANGER_FG="#ff9d9d", DANGER_BORDER="#5a2a33",
    SHIELD="#1e3a5f", ACTIVE_ICON="#8fb0ff", IS_DARK=True,
)
LIGHT = dict(
    BG="#f2f4f8", SIDEBAR="#ffffff", CARD="#ffffff", CARD_HI="#f5f7fc", SUBTLE="#f6f8fb", BORDER="#cfd7e4",
    BORDER_HI="#c3cbdb", TEXT="#151b28", MUTED="#5e6a80", FAINT="#616f86", TRACK="#e7ebf2",
    BTN="#f1f3f8", BTN_HI="#e5e9f2", BTN_BORDER="#dce1ea", TOGGLE_OFF="#d3d9e4",
    PILL=("#e7edff", "#efe8ff"), PILL_HOVER="#f2f4f9", SEG_BG="#eef1f6", SEG_PILL="#ffffff",
    OK_FG="#047857", OK_BG="#dcfce7", WARN_FG="#b45309", WARN_BG="#fef3c7", ERR_FG="#b91c1c", ERR_BG="#fee2e2",
    INFO_FG="#6d28d9", INFO_BG="#ede9fe", CYAN_FG="#0369a1", CYAN_BG="#e0f2fe", NEUTRAL_BG="#eef1f6",
    BANNER_BG="#fff7e6", BANNER_BORDER="#f5d9a6", BANNER_FG="#8a5a00", NOTE="#a16207",
    TOAST="#ffffff", TOAST_BORDER="#dfe4ee", SCROLL="#cfd6e3", SCROLL_HI="#b6c0d2",
    DANGER_BG="#fdecec", DANGER_HI="#fbdcdc", DANGER_FG="#b91c1c", DANGER_BORDER="#f5c6c6",
    SHIELD="#274b73", ACTIVE_ICON="#4f6fe0", IS_DARK=False,
)
ACCENTS = {
    "brand": ("Індиго", ("#4f7dff", "#9b5cf6")),
    "ocean": ("Океан", ("#0ea5e9", "#2563eb")),
    "emerald": ("Смарагд", ("#10b981", "#0891b2")),
    "sunset": ("Захід", ("#f59e0b", "#ef4444")),
    "rose": ("Троянда", ("#ec4899", "#8b5cf6")),
}

GRAD = {
    "brand": ("#4f7dff", "#9b5cf6"), "blue": ("#3b82f6", "#6366f1"), "teal": ("#10b981", "#06b6d4"),
    "orange": ("#f59e0b", "#ef4444"), "violet": ("#8b5cf6", "#d946ef"), "pink": ("#ec4899", "#f43f5e"),
    "cyan": ("#06b6d4", "#3b82f6"), "green": ("#22c55e", "#10b981"), "amber": ("#fbbf24", "#f59e0b"),
    "red": ("#f87171", "#e11d48"), "slate": ("#64748b", "#475569"),
}
PALETTE = ["blue", "teal", "orange", "violet", "pink", "cyan", "green", "amber"]
ACCENT = "#5b8cff"
VIOLET = "#9b6bff"
CYAN = "#22d3ee"
GREEN = "#34d399"
AMBER = "#fbbf24"
RED = "#f87171"

# Кольори активної теми (значення задає apply_theme; тут оголошені для читабельності й лінтера)
BG = SIDEBAR = CARD = CARD_HI = SUBTLE = BORDER = BORDER_HI = TEXT = MUTED = FAINT = TRACK = BTN = BTN_HI = \
    BTN_BORDER = TOGGLE_OFF = PILL = PILL_HOVER = SEG_BG = SEG_PILL = OK_FG = OK_BG = WARN_FG = WARN_BG = \
    ERR_FG = ERR_BG = INFO_FG = INFO_BG = CYAN_FG = CYAN_BG = NEUTRAL_BG = BANNER_BG = BANNER_BORDER = \
    BANNER_FG = NOTE = TOAST = TOAST_BORDER = SCROLL = SCROLL_HI = DANGER_BG = DANGER_HI = DANGER_FG = \
    DANGER_BORDER = SHIELD = ACTIVE_ICON = IS_DARK = None
globals().update(DARK)
THEME = "dark"
ANIMATIONS = True

# Узагальнені тривалості руху. Один розмір — одна роль: відгук на натискання,
# перехід між сторінками, згортання картки тощо. Точки замість літерок у коді,
# бо літеркові «магічні» тривалості розходилися між віджетами.
DUR_HOVER = 150        # наведення й підсвічування рамки
DUR_PRESS = 420        # «хвиля» від натискання на кнопку
DUR_TOGGLE = 200       # перемикач, «капсула» сегментів
DUR_COLLAPSE = 240     # згортання/розгортання картки
DUR_SEGMENT = 200      # переїзд капсули Segmented
DUR_POP = 220          # пружна поява іконки в заголовку
DUR_TOAST = 320        # спливне повідомлення
DUR_DIALOG = 200       # поява модального вікна
DUR_PAGE_ENTER = 300   # поява нової сторінки
DUR_PAGE_EXIT = 180    # зникання попередньої сторінки
REDUCED_MOTION = False  # системне «Відтворення анімацій» вимкнено — рух прибираємо

G = {  # символи шрифту Segoe Fluent Icons / Segoe MDL2 Assets
    "home": "", "broom": "", "power": "", "bolt": "", "repair": "",
    "warn": "", "info": "", "ok": "", "shield": "", "refresh": "",
    "delete": "", "speed": "", "game": "", "monitor": "", "diag": "",
    "hdd": "", "chip": "", "folder": "", "download": "", "globe": "",
    "world": "", "history": "", "sync": "", "lock": "", "restore": "",
    "apps": "", "admin": "", "system": "", "photo": "", "open": "",
    "cancel": "", "play": "", "clock": "", "memory": "", "privacy": "",
    "settings": "", "flash": "", "search": "", "filter": "", "up": "",
    "down": "", "back": "", "report": "", "copy": "", "upload": "",
    "wifi": "", "chevron": "", "eye": "", "color": "", "keyboard": "", "star": "",
}

FONT = "Segoe UI"
DISPLAY = "Segoe UI Semibold"
ICON_FONT = "Segoe MDL2 Assets"
SCALE = 1.0


def S(n):
    """Пікселі з урахуванням масштабу екрана."""
    return int(round(n * SCALE))


# ---------------------------------------------------------------- дизайн-токени (Stage 1)
# Базові одиниці (несмасштабовані); застосовуються через S(). Щільність «comfortable».
DENSITY = "comfortable"

# Відступи
SPACE_XS = 4
SPACE_SM = 8
SPACE_MD = 12
SPACE_LG = 16
SPACE_XL = 24
SPACE_2XL = 32

# Типографіка (розміри шрифту)
TEXT_XS = 8
TEXT_SM = 9
TEXT_MD = 10
TEXT_LG = 12
TEXT_XL = 14
TEXT_2XL = 16
TEXT_3XL = 18
TEXT_4XL = 26

# Радіуси кутів
RADIUS_SM = 6
RADIUS_MD = 10
RADIUS_LG = 12
RADIUS_XL = 16

# Товщина рамок
BORDER_W = 1


def apply_theme(theme, accent="brand"):
    """Вмикає палітру. theme — «dark» або «light» (вже розв'язаний «system»)."""
    global THEME, ACCENT, VIOLET, CYAN, GREEN, AMBER, RED
    THEME = theme
    globals().update(LIGHT if theme == "light" else DARK)
    pair = ACCENTS.get(accent, ACCENTS["brand"])[1]
    GRAD["brand"] = pair
    ACCENT = pair[0]
    dark = theme != "light"
    VIOLET = "#9b6bff" if dark else "#7c3aed"
    CYAN = "#22d3ee" if dark else "#0891b2"
    GREEN = OK_FG
    AMBER = WARN_FG
    RED = ERR_FG
    # зміна теми не змінює самих шрифтів, але кеш скидаємо явно —
    # щоб у ньому не лишалися записи, які вже ні для чого не вживаються
    clear_font_cache()


def setup(root):
    global DISPLAY, ICON_FONT, SCALE
    families = set(tkfont.families(root))
    DISPLAY = next((f for f in ("Segoe UI Variable Display Semib", "Segoe UI Semibold") if f in families), FONT)
    ICON_FONT = next((f for f in ("Segoe Fluent Icons", "Segoe MDL2 Assets") if f in families), FONT)
    SCALE = root.winfo_fpixels("1i") / 96
    clear_font_cache()
    style_root(root)


def style_root(root):
    root.configure(bg=BG)
    style = ttk.Style(root)
    style.theme_use("clam")
    style.layout("Vertical.TScrollbar", [("Vertical.Scrollbar.trough", {"sticky": "ns", "children": [
        ("Vertical.Scrollbar.thumb", {"expand": "1", "sticky": "nswe"})]})])
    style.configure("Vertical.TScrollbar", background=SCROLL, troughcolor=BG, bordercolor=BG,
                    lightcolor=SCROLL, darkcolor=SCROLL, gripcount=0, arrowsize=S(9), relief="flat")
    style.map("Vertical.TScrollbar", background=[("pressed", SCROLL_HI), ("active", SCROLL_HI)],
              lightcolor=[("active", SCROLL_HI)], darkcolor=[("active", SCROLL_HI)])


def dark_titlebar(win, color=None):
    """Колір заголовка вікна Windows під тему (темний режим DWM, колір заголовка й рамки)."""
    try:
        win.update_idletasks()
        hwnd = ctypes.windll.user32.GetParent(win.winfo_id())
        dwm = ctypes.windll.dwmapi
        mode = ctypes.c_int(1 if IS_DARK else 0)
        dwm.DwmSetWindowAttribute(hwnd, 20, ctypes.byref(mode), 4)
        r, g, b = gfx.rgb(color or SIDEBAR)
        colorref = ctypes.c_int(r | (g << 8) | (b << 16))
        dwm.DwmSetWindowAttribute(hwnd, 35, ctypes.byref(colorref), 4)
        dwm.DwmSetWindowAttribute(hwnd, 34, ctypes.byref(colorref), 4)
        tr, tg, tb = gfx.rgb(TEXT)
        text = ctypes.c_int(tr | (tg << 8) | (tb << 16))
        dwm.DwmSetWindowAttribute(hwnd, 36, ctypes.byref(text), 4)
    except Exception:
        pass


def boost_process():
    """Підвищує пріоритет процесу та точність системного таймера до 1мс на Windows для ідеальної плавності."""
    try:
        # Точність таймера 1 мс — Tkinter after(16) тепер викликається точно кожні 16 мс замість 31 мс
        ctypes.windll.winmm.timeBeginPeriod(1)
        # ABOVE_NORMAL_PRIORITY_CLASS (0x00008000): фонові задачі Windows не пригальмовують інтерфейс
        kernel32 = ctypes.windll.kernel32
        kernel32.SetPriorityClass(kernel32.GetCurrentProcess(), 0x00008000)
        kernel32.SetThreadPriority(kernel32.GetCurrentThread(), 1)
    except Exception:
        pass


def restore_process():
    """Відновлює стандартну роздільність таймера під час закриття."""
    try:
        ctypes.windll.winmm.timeEndPeriod(1)
    except Exception:
        pass


# ---------------------------------------------------------------- анімації

def ease_out(t):
    return 1 - (1 - t) ** 3


def ease_in_out(t):
    return 4 * t ** 3 if t < 0.5 else 1 - (-2 * t + 2) ** 3 / 2


def ease_back(t):
    """Поміркована пружина: переліт лише близько 4% — «вистрілу» на 10% системна утиля не потребує."""
    c = 1.0
    return 1 + (c + 1) * (t - 1) ** 3 + c * (t - 1) ** 2


def reduced_motion():
    """Чи ввімкнено в Windows показ анімацій (Параметри → Екран → Відео).

    Користувач із вимкненими анімаціями не має отримувати рух від Opti у відповідь:
    для нього тривалість дорівнює нулю, тобто показується одразу кінцевий кадр.
    """
    try:
        SPI_GETCLIENTAREAANIMATION = 0x1042
        enabled = ctypes.c_int(0)
        if ctypes.windll.user32.SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0,
                                                     ctypes.byref(enabled), 0):
            return not bool(enabled.value)
    except Exception:
        pass
    return False


def refresh_motion():
    """Оновити глобальний прапорець зменшеної анімації; повертає його значення."""
    global REDUCED_MOTION
    REDUCED_MOTION = reduced_motion()
    return REDUCED_MOTION


def animate(widget, key, duration, step, done=None, ease=ease_out):
    """Плавна анімація: step(t) викликається ~60 разів на секунду, t від 0 до 1.

    Нова анімація з тим самим key скасовує попередню. Якщо анімації вимкнено в налаштуваннях
    або в системі — одразу кінцевий кадр.
    """
    tokens = widget.__dict__.setdefault("_anims", {})
    token = tokens[key] = object()
    if not ANIMATIONS or REDUCED_MOTION:
        duration = 0
    start = time.perf_counter()

    def tick():
        if tokens.get(key) is not token:
            return
        try:
            if not widget.winfo_exists():
                return
        except tk.TclError:
            return
        t = min(1.0, (time.perf_counter() - start) * 1000 / duration) if duration else 1.0
        try:
            step(ease(t))
            if t < 1:
                widget.after(16, tick)
            elif done:
                done()
        except tk.TclError:
            pass  # віджет знищено посеред анімації

    tick()


def cancel_anim(widget, key):
    """Скасовує активну анімацію за ключем."""
    widget.__dict__.get("_anims", {}).pop(key, None)


def bg_of(widget):
    try:
        return widget.cget("bg")
    except (tk.TclError, AttributeError):
        return BG


def recolor(widget, color, skip=()):
    """Змінює фон віджета та всіх нащадків (для ефекту наведення).

    Викликається на кожному кадрі hover-анімації, тому дві речі роблять його дешевим:
    configure пропускається, коли колір уже такий самий, а віджет без опції bg
    (ttk) запам'ятовує це один раз і більше не намагається її налаштувати.
    """
    if widget in skip:
        return
    if widget.__dict__.get("_bg_ok", True):
        try:
            changed = str(widget.cget("bg")) != str(color)
        except (tk.TclError, AttributeError):
            widget.__dict__["_bg_ok"] = False
        else:
            if changed:
                try:
                    widget.configure(bg=color)
                except tk.TclError:
                    widget.__dict__["_bg_ok"] = False
                    return
                if hasattr(widget, "on_bg"):
                    widget.on_bg(color)
    for child in widget.winfo_children():
        recolor(child, color, skip)


def pointer_inside(widget, event):
    """Чи курсор усе ще над віджетом або його нащадком (Leave приходить і при переході на дочірній)."""
    inside = widget.winfo_containing(event.x_root, event.y_root)
    while inside is not None:
        if inside is widget:
            return True
        inside = inside.master
    return False


def hoverable(row, normal=None, hover=None, skip=()):
    """Плавне підсвічування рядка під курсором."""
    normal = normal or bg_of(row)
    hover = hover or CARD_HI
    state = {"t": 0.0}

    def go(target):
        start = state["t"]

        def step(t):
            state["t"] = start + (target - start) * t
            recolor(row, gfx.lerp_color(normal, hover, state["t"]), skip)
        animate(row, "hover", DUR_HOVER, step)

    row.bind("<Enter>", lambda e: go(1.0), add="+")
    row.bind("<Leave>", lambda e: None if pointer_inside(row, e) else go(0.0), add="+")


def clickable(widget, command):
    """Клік по віджету та всіх його нащадках. Автоматично визначає, чи приймає колбек подію."""
    import inspect
    sig = inspect.signature(command)
    takes_event = any(p.kind in (p.POSITIONAL_ONLY, p.POSITIONAL_OR_KEYWORD) for p in sig.parameters.values())
    
    def _call(e):
        if takes_event:
            command(e)
        else:
            command()
    for w in [widget, *_descendants(widget)]:
        w.bind("<Button-1>", _call, add="+")
        try:
            w.configure(cursor="hand2")
        except tk.TclError:
            pass


def _descendants(widget):
    for child in widget.winfo_children():
        yield child
        yield from _descendants(child)


# ---------------------------------------------------------------- кеш шрифтів

# Вимірювання тексту (measure) потрібне кожному написуванні кнопки й кожному
# кадру анімації. Створювати для цього новий об'єкт tkfont.Font щоразу дорого:
# об'єкт реєструє шрифт у Tcl, а вимірювання через нього — у два рази повільніше,
# ніж через уже наявний. Кеш це прибирає: об'єкт створюється один раз на пару
# (сімейство, розмір, вага, нахил) і перевикористовується.
_font_cache = {}
_font_tk = None            # Tcl-інтерпретатор, для якого створені кешовані шрифти


def clear_font_cache():
    """Скидає кеш шрифтів.

    Потрібно, коли змінюється масштаб, тема чи мова (вони змінюють сімейство й
    розмір шрифту) і коли змінюється кореневе вікно: об'єкти Font живуть у
    Tcl-інтерпретаторі конкретного вікна, тож для нового вікна потрібні нові.
    """
    global _font_tk
    _font_cache.clear()
    _font_tk = None


def _font(font, master=None):
    """Готовий об'єкт tkfont.Font для ключа (сімейство, розмір, вага, нахил).

    master — вікно, для якого створюється шрифт. Якщо не заданий, береться
    кореневе вікно Tkinter.
    """
    global _font_tk
    if not isinstance(font, (tuple, list)):
        font = (font,)
    # ключ має вміщувати все, що впливає на метрики шрифту
    key = tuple(font)
    root = master if master is not None else getattr(tk, "_default_root", None)
    if root is None:
        return tkfont.Font(font=font)   # ще немає вікна — створюємо без кешу
    interp = getattr(root, "tk", None)
    if _font_tk is not interp:
        # інше вікно (або інший інтерпретатор) — попередні шрифти тут недійсні
        _font_cache.clear()
        _font_tk = interp
    cached = _font_cache.get(key)
    if cached is not None:
        return cached
    obj = tkfont.Font(root=root, font=font)
    _font_cache[key] = obj
    return obj


def _measure(text, font, master=None):
    """Ширина тексту в пікселях для шрифту (сімейство, розмір, вага, нахил)."""
    return _font(font, master).measure(text)


# ---------------------------------------------------------------- прості елементи

def label(parent, text="", size=TEXT_MD, color=None, bold=False, wrap=False, font=None, **kw):
    options = {"anchor": "w", "justify": "left"}
    options.update(kw)
    lbl = tk.Label(parent, text=text, bg=bg_of(parent), fg=color or TEXT,
                   font=font or ((DISPLAY if bold else FONT), size), **options)
    if wrap:
        lbl.bind("<Configure>", lambda e: lbl.configure(wraplength=max(e.width - 4, 40)))
    return lbl


def glyph(parent, name, size=12, color=None, **kw):
    return tk.Label(parent, text=G.get(name, ""), font=(ICON_FONT, size), fg=color or TEXT, bg=bg_of(parent), **kw)


def separator(parent, padx=0, pady=0):
    line = tk.Frame(parent, bg=BORDER, height=1)
    line.pack(fill="x", padx=padx, pady=pady)
    return line


class Tile(tk.Label):
    """Градієнтна іконка-плитка, плитка з літерою або справжня іконка програми."""

    def __init__(self, parent, icon, grad="blue", size=36, letter=None, image=None):
        colors = GRAD.get(grad, grad)
        self.icon, self.colors, self.size = icon, colors, size
        if image is not None:
            self.img = gfx.app_icon(S(size), image, NEUTRAL_BG)
        elif letter is not None:
            self.img = gfx.letter_tile(S(size), letter, colors)
        else:
            self.img = gfx.tile(S(size), G.get(icon, icon), colors)
        # розмір фіксований — щоб «пружна» поява не зсувала сусідні елементи
        super().__init__(parent, image=self.img, bg=bg_of(parent), bd=0, width=S(size), height=S(size))

    def pop(self):
        """Пружна поява: короткий «поп» із трьох кадрів, без навантаження на процесор."""
        if self.icon is None or not ANIMATIONS or REDUCED_MOTION:
            return
        glyph = G.get(self.icon, self.icon)
        sz = S(self.size)
        # два додаткові кадри замість чотирьох: масштаб 1.0 уже намальовано в __init__
        scales = [0.86, 1.05]
        frames = [gfx.tile(max(4, int(sz * s)), glyph, self.colors) for s in scales]
        frames.append(self.img)

        def step(t):
            idx = min(len(frames) - 1, int(t * len(frames)))
            self.configure(image=frames[idx])

        def done():
            self.configure(image=frames[-1])

        animate(self, "pop", DUR_POP, step, done=done, ease=ease_out)


CHIP_KINDS = {
    "ok": ("OK_FG", "OK_BG"), "warn": ("WARN_FG", "WARN_BG"), "err": ("ERR_FG", "ERR_BG"),
    "info": ("INFO_FG", "INFO_BG"), "cyan": ("CYAN_FG", "CYAN_BG"), "neutral": ("MUTED", "NEUTRAL_BG"),
}


def chip_colors(kind):
    fg, bg = CHIP_KINDS.get(kind, CHIP_KINDS["neutral"])
    return globals()[fg], globals()[bg]


def admin_badge(parent):
    """Невеликий бейдж для категорій/твіків, що потребують прав адміністратора."""
    return Chip(parent, tr("cl.admin_badge"), "warn", size=7)


class Chip(tk.Canvas):
    """Невеликий «бейдж» із заокругленими краями."""

    def __init__(self, parent, text, kind="neutral", size=8):
        super().__init__(parent, bg=bg_of(parent), highlightthickness=0, bd=0)
        self.kind, self.size = kind, size
        self.set(text)

    def on_bg(self, color):
        self.set(self.text)

    def set(self, text, kind=None):
        if getattr(self, "text", None) == text and (kind is None or kind == self.kind):
            return
        self.text = text
        self.kind = kind or self.kind
        fg, fill = chip_colors(self.kind)
        font = (DISPLAY, self.size)
        self.delete("all")
        if not text:
            self.configure(width=1, height=1)
            return
        w = _measure(text, font, self.winfo_toplevel()) + S(SPACE_LG)
        h = S(self.size * 2 + 6)
        self.configure(width=w, height=h)
        self.img = gfx.rounded(w, h, h // 2, fill)
        self.create_image(0, 0, image=self.img, anchor="nw")
        self.create_text(w / 2, h / 2, text=text, fill=fg, font=font)


# ---------------------------------------------------------------- картка

class Card(tk.Canvas):
    """Заокруглена картка. Вміст — у .content (з заголовком) або .body (без нього).

    collapsible=True: клік по заголовку плавно згортає/розгортає вміст.
    """

    def __init__(self, parent, title=None, icon=None, grad="blue", pad=18, radius=14, fill=None,
                 border=None, subtitle=None, collapsible=False):
        super().__init__(parent, bg=bg_of(parent), highlightthickness=0, bd=0, height=S(40))
        self.fill, self.border = fill or CARD, border or BORDER
        self.radius, self.pad = S(radius), S(pad)
        self.body = tk.Frame(self, bg=self.fill)
        self._win = self.create_window(self.pad, self.pad, window=self.body, anchor="nw")
        self.bind("<Configure>", self._redraw)
        self.body.bind("<Configure>", self._fit)
        self.actions = None
        self.content = self.body
        self.collapsed = False
        self._animating = False
        if title:
            self.head = tk.Frame(self.body, bg=self.fill)
            self.head.pack(fill="x")
            if icon:
                Tile(self.head, icon, grad, 32).pack(side="left", padx=(0, S(SPACE_MD)))
            text = tk.Frame(self.head, bg=self.fill)
            text.pack(side="left", fill="x", expand=True)
            label(text, title, 12, bold=True).pack(anchor="w")
            if subtitle:
                self.subtitle = label(text, subtitle, 9, MUTED)
                self.subtitle.pack(anchor="w")
            self.actions = tk.Frame(self.head, bg=self.fill)
            self.actions.pack(side="right")
            self.content = tk.Frame(self.body, bg=self.fill)
            self.content.pack(fill="x", pady=(S(SPACE_MD), 0))
            if collapsible:
                self.chevron = glyph(self.actions, "up", 10, MUTED)
                self.chevron.pack(side="right", padx=(S(10), 0))
                for w in [self.head, *_descendants(self.head)]:
                    if not isinstance(w, (tk.Canvas,)) or w is self.chevron:
                        w.bind("<Button-1>", lambda e: self.toggle(), add="+")
                        w.configure(cursor="hand2")

    def _fit(self, _=None):
        if self._animating:
            return
        h = self.body.winfo_reqheight() + 2 * self.pad
        if int(float(self.cget("height"))) != h:
            self.configure(height=h)

    def _redraw(self, _=None):
        w, h = self.winfo_width(), self.winfo_height()
        if w < 10 or h < 10:
            return
        self.itemconfigure(self._win, width=w - 2 * self.pad)
        self.delete("shape")
        r, f, b = self.radius, self.fill, self.border
        self._corners = gfx.corners(r, f, b)
        self.create_rectangle(r + 1, 0, w - r - 1, h, fill=f, outline="", tags="shape")
        self.create_rectangle(0, r + 1, w, h - r - 1, fill=f, outline="", tags="shape")
        self.create_line(r + 1, 0, w - r - 1, 0, fill=b, tags="shape")
        self.create_line(r + 1, h - 1, w - r - 1, h - 1, fill=b, tags="shape")
        self.create_line(0, r + 1, 0, h - r - 1, fill=b, tags="shape")
        self.create_line(w - 1, r + 1, w - 1, h - r - 1, fill=b, tags="shape")
        for img, (x, y, anchor) in zip(self._corners, [(0, 0, "nw"), (w, 0, "ne"), (0, h, "sw"), (w, h, "se")]):
            self.create_image(x, y, image=img, anchor=anchor, tags="shape")
        self.tag_lower("shape")

    def set_border(self, color):
        self.border = color
        self._redraw()

    def toggle(self):
        start = int(float(self.cget("height")))
        head_h = self.head.winfo_reqheight() + 2 * self.pad
        self._animating = True
        if self.collapsed:
            self.content.pack(fill="x", pady=(S(SPACE_MD), 0))
            self.update_idletasks()
            target = self.body.winfo_reqheight() + 2 * self.pad
        else:
            target = head_h
        self.collapsed = not self.collapsed
        self.chevron.configure(text=G["down" if self.collapsed else "up"])

        def step(t):
            self.configure(height=int(start + (target - start) * t))

        def done():
            if self.collapsed:
                self.content.pack_forget()
            self._animating = False
            self._fit()
        animate(self, "collapse", DUR_COLLAPSE, step, done, ease=ease_in_out)

    def hover_border(self):
        """Рамка плавно підсвічується під курсором."""
        state = {"t": 0.0}
        base = self.border

        def go(target):
            start = state["t"]

            def step(t):
                state["t"] = start + (target - start) * t
                self.set_border(gfx.lerp_color(base, BORDER_HI, state["t"]))
            animate(self, "border", DUR_HOVER, step)

        self.bind("<Enter>", lambda e: go(1.0), add="+")
        self.bind("<Leave>", lambda e: None if pointer_inside(self, e) else go(0.0), add="+")


# ---------------------------------------------------------------- кнопка

class Button(tk.Canvas):
    def __init__(self, parent, text, command=None, kind="secondary", icon=None, small=False):
        super().__init__(parent, bg=bg_of(parent), highlightthickness=0, bd=0, cursor="hand2")
        self.command, self.kind, self.icon = command, kind, icon
        self.small = small
        self.font = (DISPLAY, 9 if small else 10)
        self.h = S(30 if small else 38)
        self.enabled = True
        self.pressed = False
        self.t = 0.0
        self.wave = None  # (x, y, 0..1) — «хвиля» від натискання
        self.bind("<Enter>", lambda e: self._hover(1.0))
        self.bind("<Leave>", lambda e: self._hover(0.0))
        self.bind("<ButtonPress-1>", self._press)
        self.bind("<ButtonRelease-1>", self._release)
        self.set_text(text)

    def _spec(self):
        hover_brand = tuple(gfx.lerp_color(c, "#ffffff", 0.16) for c in GRAD["brand"])
        return {
            "primary": (GRAD["brand"], hover_brand, "#ffffff", None),
            "secondary": (BTN, BTN_HI, TEXT, BTN_BORDER),
            "ghost": (None, BTN, MUTED, None),
            "danger": (DANGER_BG, DANGER_HI, DANGER_FG, DANGER_BORDER),
        }[self.kind]

    def on_bg(self, color):
        self._draw()

    def set_text(self, text):
        self.text = text
        width = _measure(text, self.font, self.winfo_toplevel()) + S(36 if not self.small else 26)
        if self.icon:
            width += S(22)
        if self.icon and not text:
            width = self.h  # кнопка-іконка — квадратна
        self.w = width
        self.configure(width=width, height=self.h)
        self._draw()

    def _colors(self):
        base, hover, fg, border = self._spec()
        base = base or bg_of(self)
        if isinstance(base, tuple):
            fill = tuple(gfx.lerp_color(a, b, self.t) for a, b in zip(base, hover))
        else:
            fill = gfx.lerp_color(base, hover, self.t)
        if not self.enabled:
            dim = lambda c: gfx.lerp_color(c, bg_of(self), 0.55)  # noqa: E731
            fill = tuple(map(dim, fill)) if isinstance(fill, tuple) else dim(fill)
            fg = FAINT
        return fill, fg, border

    def _draw(self):
        self.delete("all")
        fill, fg, border = self._colors()
        if self.wave and self.enabled:
            x, y, t = self.wave
            glow = "#ffffff" if self.kind == "primary" or IS_DARK else ACCENT
            self.img = gfx.ripple(self.w, self.h, S(RADIUS_MD), fill, border, x, y, max(self.w, self.h) * 1.2 * t,
                                  0.28 * (1 - t), glow)
        else:
            self.img = gfx.rounded(self.w, self.h, S(RADIUS_MD), fill, border)
        self.create_image(0, 0, image=self.img, anchor="nw")
        dy = 1 if self.pressed else 0
        if self.icon and not self.text:
            self.create_text(self.w / 2, self.h / 2 + dy, text=G.get(self.icon, ""), fill=fg, font=(ICON_FONT, 11))
            return
        x = self.w / 2
        if self.icon:
            tw = _measure(self.text, self.font, self.winfo_toplevel())
            gx = (self.w - tw - S(22)) / 2 + S(SPACE_SM)
            self.create_text(gx, self.h / 2 + dy, text=G.get(self.icon, ""), fill=fg, font=(ICON_FONT, 10))
            x = gx + S(14) + tw / 2
        self.create_text(x, self.h / 2 + dy, text=self.text, fill=fg, font=self.font)

    def _hover(self, target):
        if not self.enabled:
            return
        start = self.t

        def step(t):
            self.t = start + (target - start) * t
            self._draw()
        animate(self, "hover", DUR_HOVER, step)

    def _press(self, e):
        if self.enabled:
            self.pressed = True
            x, y = e.x, e.y

            def step(t):
                self.wave = (x, y, t) if t < 1 else None
                self._draw()
            animate(self, "wave", DUR_PRESS, step)

    def _release(self, e):
        was = self.pressed
        self.pressed = False
        self._draw()
        if was and self.enabled and 0 <= e.x <= self.w and 0 <= e.y <= self.h and self.command:
            self.command()

    def set_enabled(self, enabled):
        if enabled != self.enabled:
            self.enabled = enabled
            self.t = 0.0
            self.configure(cursor="hand2" if enabled else "arrow")
            self._draw()

    def state(self, spec=None):
        """Сумісність із ttk: state(["disabled"]) / state(["!disabled"])."""
        if spec:
            self.set_enabled("!disabled" in spec)
        return () if self.enabled else ("disabled",)


# ---------------------------------------------------------------- перемикач

class Toggle(tk.Canvas):
    def __init__(self, parent, variable=None, command=None, width=44, height=24):
        super().__init__(parent, bg=bg_of(parent), highlightthickness=0, bd=0, cursor="hand2",
                         width=S(width), height=S(height))
        self.w, self.h = S(width), S(height)
        self.var = variable or tk.BooleanVar(value=False)
        self.command = command
        self.enabled = True
        self.t = 1.0 if self.var.get() else 0.0
        self._img_item = None
        self._no_anim = False
        self._trace = self.var.trace_add("write", self._on_var)
        self.bind("<Button-1>", self._click)
        self.bind("<Destroy>", lambda e: self._untrace() if e.widget is self else None)
        self._draw()

    def _untrace(self):
        try:
            self.var.trace_remove("write", self._trace)
        except (tk.TclError, ValueError):
            pass

    def on_bg(self, color):
        self._draw()

    def _draw(self):
        on = GRAD["brand"] if self.enabled else (TOGGLE_OFF, TOGGLE_OFF)
        knob = "#ffffff" if self.enabled else FAINT
        self.img = gfx.toggle(self.w, self.h, self.t, on, TOGGLE_OFF, knob)
        if self._img_item is None:
            self.delete("all")
            self._img_item = self.create_image(0, 0, image=self.img, anchor="nw")
        else:
            self.itemconfigure(self._img_item, image=self.img)

    def snap(self, value=None):
        """Миттєве перемикання без анімації (для пакетних операцій/пресетів)."""
        cancel_anim(self, "toggle")
        if value is not None and self.var.get() != bool(value):
            self.var.set(bool(value))
        self.t = 1.0 if self.var.get() else 0.0
        self._draw()

    def _on_var(self, *_):
        target = 1.0 if self.var.get() else 0.0
        start = self.t
        if abs(target - start) < 0.001:
            return
        if getattr(self, "_no_anim", False):
            cancel_anim(self, "toggle")
            self.t = target
            self._draw()
            return

        def step(t):
            self.t = start + (target - start) * t
            self._draw()
        try:
            animate(self, "toggle", DUR_TOGGLE, step, ease=ease_back if target > start else ease_out)
        except tk.TclError:
            pass

    def _click(self, _):
        if self.enabled:
            self.var.set(not self.var.get())
            if self.command:
                self.command(self.var.get())

    def set_enabled(self, enabled):
        self.enabled = enabled
        self.configure(cursor="hand2" if enabled else "arrow")
        self._draw()


# ---------------------------------------------------------------- індикатори

class Ring(tk.Canvas):
    """Кільцевий індикатор із числом у центрі; зміни значення анімуються."""

    def __init__(self, parent, size=132, thickness=11, color=None, caption="", font_size=19):
        self.size = S(size)
        super().__init__(parent, bg=bg_of(parent), highlightthickness=0, bd=0, width=self.size, height=self.size)
        self.thickness, self.color = S(thickness), color or ACCENT
        self.value = 0.0
        self._last_paint_val = None
        c = self.size / 2
        self.image_item = self.create_image(0, 0, anchor="nw")
        self.text_item = self.create_text(c, c - (S(7) if caption else 0), text="—", fill=TEXT,
                                          font=(DISPLAY, font_size))
        self.caption_item = self.create_text(c, c + S(17), text=caption, fill=MUTED, font=(FONT, 8))
        self._paint(0)

    def on_bg(self, color):
        pass

    def _paint(self, value):
        val_rounded = round(value * 2) / 2
        if val_rounded != self._last_paint_val:
            self._last_paint_val = val_rounded
            self.img = gfx.ring(self.size, val_rounded, self.color, TRACK, self.thickness)
            self.itemconfigure(self.image_item, image=self.img)

    def set(self, pct, label=None, color=None, duration=700, fmt=None):
        if color:
            self.color = color
        start, target = self.value, max(0.0, min(100.0, pct))

        def step(t):
            self.value = start + (target - start) * t
            self._paint(self.value)
            if label is not None:
                text = label
            elif fmt:
                text = fmt(self.value)
            else:
                text = f"{self.value:.0f}%"
            self.itemconfigure(self.text_item, text=text)
        animate(self, "ring", duration, step, ease=ease_in_out)

    def set_caption(self, text):
        self.itemconfigure(self.caption_item, text=text)


class Bar(tk.Canvas):
    """Смуга заповнення з градієнтом; колір змінюється за порогами."""

    def __init__(self, parent, height=6, colors=None):
        super().__init__(parent, bg=bg_of(parent), highlightthickness=0, bd=0, height=S(height))
        self.h = S(height)
        self.value = 0.0
        self.fixed = colors
        self.colors = colors or GRAD["brand"]
        self._track_item = None
        self._fill_item = None
        self._last_w = 0
        self._last_fw = -1
        self._last_colors = None
        self.bind("<Configure>", lambda e: self._paint())

    def on_bg(self, color):
        self._last_w = 0  # форсувати оновлення підкладки на новому фоні
        self._paint()

    def _paint(self):
        w = self.winfo_width()
        if w < 4:
            return
        if w != self._last_w or self._track_item is None:
            self._last_w = w
            self.track = gfx.rounded(w, self.h, self.h // 2, TRACK)
            if self._track_item is None:
                self._track_item = self.create_image(0, 0, image=self.track, anchor="nw")
            else:
                self.itemconfigure(self._track_item, image=self.track)

        fw = int(w * self.value / 100)
        fw_step = (fw // 2) * 2
        if fw_step < self.h:
            if self._fill_item is not None:
                self.itemconfigure(self._fill_item, state="hidden")
            self._last_fw = fw_step
            return

        if fw_step == self._last_fw and self.colors == self._last_colors and self._fill_item is not None:
            self.itemconfigure(self._fill_item, state="normal")
            return

        self._last_fw = fw_step
        self._last_colors = self.colors
        self.fill_img = gfx.rounded(fw_step, self.h, self.h // 2, self.colors)
        if self._fill_item is None:
            self._fill_item = self.create_image(0, 0, image=self.fill_img, anchor="nw")
        else:
            self.itemconfigure(self._fill_item, image=self.fill_img, state="normal")

    def set(self, pct, warn_at=80, bad_at=90, duration=650):
        pct = max(0.0, min(100.0, pct))
        if not self.fixed:
            self.colors = GRAD["red"] if pct >= bad_at else GRAD["amber"] if pct >= warn_at else GRAD["brand"]
        start = self.value

        def step(t):
            self.value = start + (pct - start) * t
            self._paint()
        animate(self, "bar", duration, step, ease=ease_in_out)


class Sparkline(tk.Canvas):
    """Живий графік із заливкою."""

    def __init__(self, parent, height=56, color=None, maxv=None):
        super().__init__(parent, bg=bg_of(parent), highlightthickness=0, bd=0, height=S(height))
        self.color, self.maxv = color or ACCENT, maxv
        self.values = []
        self.bind("<Configure>", lambda e: self._paint())

    def on_bg(self, color):
        self._paint()

    def set(self, values, maxv=None):
        self.values = list(values)
        if maxv is not None:
            self.maxv = maxv
        self._paint()

    def _paint(self):
        w, h = self.winfo_width(), self.winfo_height()
        if w < 10:
            return
        self.delete("all")
        for i in range(1, 4):  # ледь помітна сітка
            y = h * i / 4
            self.create_line(0, y, w, y, fill=gfx.lerp_color(bg_of(self), BORDER, 0.6))
        self.img = gfx.sparkline(w, h, self.values or [0, 0], self.color, self.maxv)
        self.create_image(0, 0, image=self.img, anchor="nw")


class BarChart(tk.Canvas):
    """Стовпчикова діаграма: стовпчики «виростають» з анімацією."""

    def __init__(self, parent, height=170, colors=None, fmt=str):
        super().__init__(parent, bg=bg_of(parent), highlightthickness=0, bd=0, height=S(height))
        self.colors, self.fmt = colors, fmt
        self.data = []
        self.t = 0.0
        self.bind("<Configure>", lambda e: self._paint())

    def on_bg(self, color):
        self._paint()

    def set(self, data):
        """data — [(підпис, значення)]."""
        self.data = list(data)
        animate(self, "grow", 900, lambda t: (setattr(self, "t", t), self._paint()))

    def _paint(self):
        w, h = self.winfo_width(), self.winfo_height()
        self.delete("all")
        if w < 20 or not self.data:
            return
        top = max([v for _, v in self.data] + [1e-9])
        n = len(self.data)
        gap = S(SPACE_SM)
        bw = max(S(6), (w - gap * (n - 1)) / n)
        base = h - S(20)
        self.imgs = []
        for i, (lab, v) in enumerate(self.data):
            x = i * (bw + gap)
            # невелика затримка між стовпчиками — «хвиля»
            local = max(0.0, min(1.0, self.t * 1.4 - i * 0.4 / n))
            bh = max(S(SPACE_XS), (base - S(18)) * v / top * local) if v else S(SPACE_XS)
            colors = self.colors or GRAD["brand"]
            img = gfx.rounded(int(bw), int(bh), min(S(6), int(bw) // 2), colors if v else TRACK)
            self.imgs.append(img)
            self.create_image(x, base - bh, image=img, anchor="nw")
            self.create_text(x + bw / 2, base + S(10), text=lab, fill=FAINT, font=(FONT, 7))
            if v and local > 0.95:
                self.create_text(x + bw / 2, base - bh - S(SPACE_SM), text=self.fmt(v), fill=MUTED, font=(FONT, 7))


class Skeleton(tk.Canvas):
    """Мерехтливі заглушки на місці даних, які ще завантажуються."""

    _STEPS = 24  # кількість градацій кольору (попередньо обчислюваних)
    _SLEEP_MS = 50  # як часто перевіряти, коли сторінка стала видимою

    def __init__(self, parent, rows=3, height=14, gap=12, widths=(1.0, 0.82, 0.64)):
        super().__init__(parent, bg=bg_of(parent), highlightthickness=0, bd=0,
                         height=S(rows * (height + gap) - gap))
        self.rows, self.bar_h, self.gap, self.widths = rows, S(height), S(gap), widths
        self._items = []
        self._last_w = 0
        self._start = time.perf_counter()
        self._last_indices = None
        self._palette = None  # буде заповнено при першому _draw
        self._palette_key = None
        self._page = None  # сторінка-власник (знаходиться лінише)
        self.bind("<Configure>", lambda e: self._invalidate())
        self._tick()

    def _owner_page(self):
        """Сторінка, у якій лежить цей Skeleton (перший предок з атрибутом 'app').

        Н потрібна, щоб Skeleton знав, чи видно його: сам він лишається
        mapped усередині ScrollFrame, тож про власний ismapped судити не можна.
        """
        if self._page is None:
            node = self
            while node is not None:
                if hasattr(node, "app"):
                    self._page = node
                    break
                node = getattr(node, "master", None)
        return self._page

    def _is_visible(self):
        """Чи видно сторінку-власника. Без сторінки вважаємо, що видно."""
        page = self._owner_page()
        if page is None:
            return True
        try:
            return bool(page.winfo_ismapped())
        except tk.TclError:
            return False

    def on_bg(self, color):
        self._palette = None  # скинути палітру при зміні фону
        self._invalidate()

    def _build_palette(self, w):
        """Попередньо обчислює N зображень різної яскравості для кожної ширини рядка."""
        key = (TRACK, TEXT, w, self.bar_h, tuple(self.widths[:self.rows]))
        if self._palette_key == key:
            return
        self._palette_key = key
        bright = gfx.lerp_color(TRACK, TEXT, 0.14)
        colors = [gfx.lerp_color(TRACK, bright, s / (self._STEPS - 1)) for s in range(self._STEPS)]
        self._palette = {}  # (width_index, color_step) -> PhotoImage
        for i in range(self.rows):
            bw = int(w * self.widths[i % len(self.widths)])
            for s, color in enumerate(colors):
                self._palette[(i, s)] = gfx.rounded(bw, self.bar_h, self.bar_h // 2, color)
        self._last_indices = None  # форсувати оновлення

    def _invalidate(self):
        """Скидає кеш ширини, щоб наступний _draw перебудував елементи."""
        self._last_w = 0
        self._last_indices = None

    def _draw(self):
        w = self.winfo_width()
        if w < 10:
            return
        if w != self._last_w or len(self._items) != self.rows:
            self._last_w = w
            self.delete("all")
            self._items = [self.create_image(0, i * (self.bar_h + self.gap), anchor="nw")
                           for i in range(self.rows)]
            self._palette = None  # перебудувати палітру під нову ширину
        self._build_palette(w)
        t = (time.perf_counter() - self._start) * 2.5 if ANIMATIONS else 0.0
        indices = []
        for i, item in enumerate(self._items):
            k = (math.sin(t - i * 0.7) + 1) / 2 if ANIMATIONS else 0.3
            step = int(k * (self._STEPS - 1) + 0.5)
            indices.append(step)
        # оновлюємо канвас лише якщо індекси змінились
        if indices == self._last_indices:
            return
        self._last_indices = list(indices)
        self.imgs = []
        for i, item in enumerate(self._items):
            img = self._palette[(i, indices[i])]
            self.imgs.append(img)
            self.itemconfigure(item, image=img)

    def _tick(self):
        try:
            if not self.winfo_exists():
                return
            if not self._is_visible():
                # сторінка прихована — не малюємо. Перевіряємо рідше, щоб не
                # спалити процес на порожньому малюванні. Як только сторінку
                # покажуть, Skeleton прокинеться і продовжить анімацію.
                self.after(self._SLEEP_MS, self._tick)
                return
            self._draw()
            if ANIMATIONS:
                self.after(33, self._tick)  # ~30 FPS — достатньо для плавного shimmer
        except tk.TclError:
            pass


def reveal(widget, index, **pack):
    """Каскадна поява рядків списку: кожен наступний — трохи пізніше."""
    if not ANIMATIONS:
        widget.pack(**pack)
        return

    def show():
        try:
            widget.pack(**pack)
        except tk.TclError:
            pass  # список уже перебудовано
    widget.after(min(index, 24) * 28, show)


class Spinner(tk.Label):
    def __init__(self, parent, size=22, color=None):
        super().__init__(parent, bg=bg_of(parent), bd=0)
        self.frames = gfx.spinner_frames(S(size), color or ACCENT, TRACK)
        self.running = False
        self._start_time = 0.0
        self._last_frame = -1

    def start(self):
        if not self.running:
            self.running = True
            self._start_time = time.perf_counter()
            self._last_frame = -1
            self._tick()

    def stop(self):
        self.running = False
        try:
            self.configure(image="")
        except tk.TclError:
            pass

    def _tick(self):
        if not self.running:
            return
        try:
            if not self.winfo_exists():
                self.running = False
                return
            # Обчислюємо кадр на основі реального часу, а не лічильника
            elapsed = time.perf_counter() - self._start_time
            frame = int(elapsed * 30) % len(self.frames)  # 30 обертів/сек × len(frames) = плавне обертання
            if frame != self._last_frame:
                self._last_frame = frame
                self.configure(image=self.frames[frame])
            self.after(33, self._tick)  # ~30 FPS перевірка
        except tk.TclError:
            self.running = False


class Segmented(tk.Canvas):
    """Сегментований перемикач із «капсулою», що плавно переїжджає."""

    def __init__(self, parent, options, command=None, value=None):
        super().__init__(parent, bg=bg_of(parent), highlightthickness=0, bd=0, cursor="hand2")
        self.options = options  # [(ключ, підпис)]
        self.command = command
        self.font = (DISPLAY, 9)
        self.widths = [_measure(t, self.font, self.winfo_toplevel()) + S(28) for _, t in options]
        self.h = S(32)
        self.w = sum(self.widths) + S(SPACE_SM)
        self.configure(width=self.w, height=self.h)
        self.value = value if value is not None else options[0][0]
        self.x = self._x_of(self.value)
        self.pw = self.widths[self._index(self.value)]
        self.bind("<Button-1>", self._click)
        self._draw()

    def on_bg(self, color):
        self._draw()

    def _index(self, key):
        return [k for k, _ in self.options].index(key)

    def _x_of(self, key):
        return S(SPACE_XS) + sum(self.widths[:self._index(key)])

    def _draw(self):
        self.delete("all")
        self.track = gfx.rounded(self.w, self.h, S(RADIUS_MD), SEG_BG, BORDER)
        self.create_image(0, 0, image=self.track, anchor="nw")
        self.pill = gfx.rounded(int(self.pw), self.h - S(SPACE_SM), S(SPACE_SM), SEG_PILL, None if IS_DARK else BORDER)
        self.create_image(self.x, S(SPACE_XS), image=self.pill, anchor="nw")
        x = S(SPACE_XS)
        for (key, text), w in zip(self.options, self.widths):
            self.create_text(x + w / 2, self.h / 2, text=text, font=self.font,
                             fill=TEXT if key == self.value else MUTED)
            x += w

    def _click(self, e):
        x = S(SPACE_XS)
        for (key, _), w in zip(self.options, self.widths):
            if x <= e.x < x + w:
                self.select(key)
                return
            x += w

    def select(self, key, notify=True):
        if key == self.value:
            return
        self.value = key
        sx, sw = self.x, self.pw
        tx, tw = self._x_of(key), self.widths[self._index(key)]

        def step(t):
            self.x = sx + (tx - sx) * t
            self.pw = sw + (tw - sw) * t
            self._draw()
        if notify and self.command:
            self.command(key)
        animate(self, "pill", DUR_SEGMENT, step, ease=ease_back)


# ---------------------------------------------------------------- прокрутка і заголовки

class ScrollFrame(tk.Frame):
    """Фрейм із вертикальною прокруткою; вміст додавати в .inner. Плавне ковзання без розривів."""

    def __init__(self, parent, padx=28):
        super().__init__(parent, bg=bg_of(parent))
        self.canvas = tk.Canvas(self, bg=bg_of(parent), highlightthickness=0, borderwidth=0,
                                yscrollincrement=1)
        self.bar = ttk.Scrollbar(self, orient="vertical", command=self.canvas.yview)
        self.inner = tk.Frame(self.canvas, bg=bg_of(parent), padx=S(padx))
        self._win = self.canvas.create_window((0, 0), window=self.inner, anchor="nw")
        self.inner.bind("<Configure>", self._update)
        self.canvas.bind("<Configure>", self._on_canvas)
        self.canvas.configure(yscrollcommand=self._on_scroll_sync)
        self.canvas.pack(side="left", fill="both", expand=True)

        self._target_y = 0.0
        self._glide_id = None

        self.bind("<Enter>", lambda e: self.canvas.bind_all("<MouseWheel>", self._wheel))
        self.bind("<Leave>", self._on_leave)
        self.bind("<Destroy>", lambda e: self._stop_glide() if e.widget is self else None)

    def _on_scroll_sync(self, first, last):
        self.bar.set(first, last)
        try:
            self._target_y = self.canvas.canvasy(0)
        except Exception:
            pass

    def _on_leave(self, e):
        if pointer_inside(self, e):
            return
        self._stop_glide()
        try:
            self.canvas.unbind_all("<MouseWheel>")
        except Exception:
            pass

    def _on_canvas(self, e):
        self.canvas.itemconfigure(self._win, width=e.width)
        self._update()

    def _update(self, _=None):
        self.canvas.configure(scrollregion=self.canvas.bbox("all"))
        content, view = self.inner.winfo_reqheight(), self.canvas.winfo_height()
        if content > view and not self.bar.winfo_ismapped():
            self.bar.pack(side="right", fill="y", before=self.canvas)
        elif content < view - 40 and self.bar.winfo_ismapped():
            self.bar.pack_forget()
            self._stop_glide()
            self.canvas.yview_moveto(0)
            self._target_y = 0.0

    def _stop_glide(self):
        gid = getattr(self, "_glide_id", None)
        if gid:
            try:
                self.after_cancel(gid)
            except Exception:
                pass
            self._glide_id = None

    def _wheel(self, e):
        if not pointer_inside(self, e):
            return
        content = self.inner.winfo_reqheight()
        view = self.canvas.winfo_height()
        max_scroll = max(0, content - view)
        if max_scroll <= 0 or content <= 0:
            return

        step_px = S(72)
        delta = - (e.delta / 120.0) * step_px
        curr = self.canvas.canvasy(0)
        if getattr(self, "_glide_id", None) is None:
            self._target_y = curr

        self._target_y = max(0.0, min(float(max_scroll), self._target_y + delta))
        if getattr(self, "_glide_id", None) is None:
            self._glide_step()

    def _glide_step(self):
        self._glide_id = None
        content = self.inner.winfo_reqheight()
        view = self.canvas.winfo_height()
        max_scroll = max(0, content - view)
        if max_scroll <= 0 or content <= 0:
            return

        curr = self.canvas.canvasy(0)
        target = getattr(self, "_target_y", curr)
        diff = target - curr

        if abs(diff) < 1.0:
            self.canvas.yview_moveto(target / content)
            return

        step = diff * 0.35
        if abs(step) < 1.2:
            step = 1.2 if diff > 0 else -1.2

        new_y = curr + step
        if (diff > 0 and new_y > target) or (diff < 0 and new_y < target):
            new_y = target

        new_y = max(0.0, min(float(max_scroll), new_y))
        self.canvas.yview_moveto(new_y / content)

        if abs(target - new_y) >= 0.5:
            self._glide_id = self.after(16, self._glide_step)


def page_header(parent, title, subtitle, icon, grad, page=None):
    """Заголовок сторінки з іконкою; повертає фрейм для кнопок справа.

    page — ключ розділу: тоді заголовок і підзаголовок беруться зі словника
    («page.<key>.title» / «page.<key>.sub»), щоб вони перекладалися разом з інтерфейсом.
    """
    if page:
        from ..i18n import t as tr
        title = tr(f"page.{page}.title", title)
        subtitle = tr(f"page.{page}.sub", subtitle)
    head = tk.Frame(parent, bg=BG)
    head.pack(fill="x", padx=S(28), pady=(S(22), S(SPACE_LG)))
    parent.header_tile = Tile(head, icon, grad, 48)
    parent.header_tile.pack(side="left", padx=(0, S(SPACE_LG)))
    text = tk.Frame(head, bg=BG)
    text.pack(side="left", fill="x", expand=True)
    label(text, title, 20, bold=True).pack(anchor="w")
    label(text, subtitle, 10, MUTED).pack(anchor="w")
    actions = tk.Frame(head, bg=BG)
    actions.pack(side="right")
    return actions


def admin_note(parent, app, text):
    """Рядок «потрібні права адміністратора» з кнопкою перезапуску."""
    row = tk.Frame(parent, bg=bg_of(parent))
    glyph(row, "shield", 10, WARN_FG).pack(side="left", padx=(0, S(SPACE_SM)))
    label(row, text, 9, MUTED).pack(side="left")
    Button(row, "Перезапустити як адмін", app.elevate, small=True, icon="admin").pack(side="right")
    return row


# ---------------------------------------------------------------- тости, діалоги, конфеті

KIND_STYLE = {
    "ok": ("ok", "green"), "info": ("info", "blue"), "warn": ("warn", "amber"),
    "error": ("cancel", "red"), "question": ("info", "brand"),
}


class Toaster:
    """Спливаючі повідомлення в правому нижньому куті вікна."""

    def __init__(self, root):
        self.root = root
        self.current = None
        self.after_id = None

    def clear(self):
        if self.after_id is not None:
            try:
                self.root.after_cancel(self.after_id)
            except tk.TclError:
                pass
            self.after_id = None
        if self.current is not None:
            try:
                self.current.destroy()
            except tk.TclError:
                pass
            self.current = None

    def show(self, text, kind="ok", ms=3200):
        self.clear()
        card = Card(self.root, pad=14, fill=TOAST, border=TOAST_BORDER)
        icon, grad = KIND_STYLE.get(kind, KIND_STYLE["info"])
        Tile(card.body, icon, grad, 28).pack(side="left", padx=(0, S(10)))
        label(card.body, text, 10).pack(side="left")
        card.update_idletasks()
        card.configure(width=card.body.winfo_reqwidth() + 2 * card.pad)
        self.current = card
        hidden, shown = S(90), -S(SPACE_XL)
        card.place(relx=1, rely=1, x=-S(SPACE_XL), y=hidden, anchor="se")
        card.tk.call("raise", card._w)  # Canvas.lift() піднімає елементи малюнка, а не сам віджет
        animate(card, "slide", DUR_TOAST, lambda t: card.place_configure(y=hidden + (shown - hidden) * t), ease=ease_back)

        def hide():
            self.after_id = None
            try:
                if not self.root.winfo_exists() or self.current is not card or not card.winfo_exists():
                    return
                animate(card, "slide", 260, lambda t: card.place_configure(y=shown + (hidden - shown) * t),
                        done=card.destroy, ease=ease_in_out)
            except tk.TclError:
                pass

        try:
            self.after_id = self.root.after(ms, hide)
        except tk.TclError:
            self.after_id = None


def dialog(root, title, message, kind="info", buttons=(("Гаразд", True, "primary"),), details=None, entry=None):
    """Модальне вікно в стилі програми. Повертає значення натиснутої кнопки (Esc — останньої).

    entry — StringVar: під текстом з'являється поле введення.
    """
    top = tk.Toplevel(root)
    top.withdraw()
    top.title(title)
    top.configure(bg=CARD)
    top.resizable(False, False)
    top.transient(root)
    result = {"value": buttons[-1][1]}

    body = tk.Frame(top, bg=CARD, padx=S(26), pady=S(22))
    body.pack(fill="both", expand=True)
    icon, grad = KIND_STYLE.get(kind, KIND_STYLE["info"])
    Tile(body, icon, grad, 44).grid(row=0, column=0, rowspan=2, sticky="n", padx=(0, S(SPACE_LG)))
    label(body, title, 14, bold=True).grid(row=0, column=1, sticky="w")
    label(body, message, 10, MUTED, wraplength=S(420)).grid(row=1, column=1, sticky="w", pady=(S(6), 0))
    if details:
        box = Card(body, pad=12, fill=SUBTLE)
        box.grid(row=2, column=1, sticky="ew", pady=(S(14), 0))
        for line in details[:18]:
            label(box.body, line, 9, TEXT, wraplength=S(400)).pack(anchor="w", pady=1)
        if len(details) > 18:
            label(box.body, f"… і ще {len(details) - 18}", 9, MUTED).pack(anchor="w")
    field = None
    if entry is not None:
        box = Card(body, pad=10, fill=SUBTLE)
        box.grid(row=2, column=1, sticky="ew", pady=(S(14), 0))
        field = tk.Entry(box.body, textvariable=entry, bg=SUBTLE, fg=TEXT, insertbackground=TEXT, relief="flat",
                         font=(FONT, 12), highlightthickness=0, bd=0, width=34)
        field.pack(fill="x", ipady=S(3))
    row = tk.Frame(body, bg=CARD)
    row.grid(row=3, column=0, columnspan=2, sticky="e", pady=(S(22), 0))

    def close(value):
        result["value"] = value
        top.grab_release()
        top.destroy()

    for text, value, kind_btn in reversed(buttons):
        Button(row, text, lambda v=value: close(v), kind=kind_btn).pack(side="right", padx=(S(SPACE_SM), 0))
    top.bind("<Escape>", lambda e: close(buttons[-1][1]))
    top.bind("<Return>", lambda e: close(buttons[0][1]))

    top.update_idletasks()
    w, h = top.winfo_reqwidth(), top.winfo_reqheight()
    x = root.winfo_rootx() + (root.winfo_width() - w) // 2
    y = root.winfo_rooty() + (root.winfo_height() - h) // 2
    top.geometry(f"+{x}+{y + S(14)}")
    top.attributes("-alpha", 0.0)
    top.deiconify()
    dark_titlebar(top, CARD)
    top.grab_set()
    top.focus_force()
    if field is not None:
        field.focus_set()

    def step(t):
        top.attributes("-alpha", t)
        top.geometry(f"+{x}+{y + int(S(14) * (1 - t))}")
    animate(top, "appear", DUR_DIALOG, step)
    root.wait_window(top)
    return result["value"]


def ask(root, title, message, ok="Так", cancel="Скасувати", kind="question", details=None):
    return bool(dialog(root, title, message, kind, ((ok, True, "primary"), (cancel, False, "secondary")),
                       details))


def prompt(root, title, message, ok="Гаразд", value=""):
    """Запитує рядок. Повертає введене (без пробілів по краях) або None, якщо скасовано."""
    var = tk.StringVar(value=value)
    if dialog(root, title, message, "question", ((ok, True, "primary"), ("Скасувати", False, "secondary")),
              entry=var):
        return var.get().strip()
    return None


def info(root, title, message, kind="ok", details=None):
    dialog(root, title, message, kind, (("Гаразд", True, "primary"),), details)


def confetti(root, count=140, duration=1800):
    """Святкове конфеті поверх вікна (прозоре вікно, кліки проходять крізь нього)."""
    if not ANIMATIONS:
        return
    key = "#010203"
    top = tk.Toplevel(root)
    top.overrideredirect(True)
    top.attributes("-topmost", True)
    top.configure(bg=key)
    try:
        top.attributes("-transparentcolor", key)
    except tk.TclError:
        top.destroy()
        return
    root.update_idletasks()
    w, h = root.winfo_width(), root.winfo_height()
    top.geometry(f"{w}x{h}+{root.winfo_rootx()}+{root.winfo_rooty()}")
    canvas = tk.Canvas(top, bg=key, highlightthickness=0)
    canvas.pack(fill="both", expand=True)
    colors = [c for pair in GRAD.values() for c in pair]
    parts = []
    for _ in range(count):
        x = w * random.uniform(0.3, 0.7)
        y = h * random.uniform(0.35, 0.55)
        angle = random.uniform(-2.6, -0.5)
        speed = random.uniform(8, 19) * SCALE
        size = random.uniform(4, 9) * SCALE
        shape = canvas.create_rectangle if random.random() < 0.6 else canvas.create_oval
        item = shape(x, y, x + size, y + size * random.uniform(0.4, 1), fill=random.choice(colors), outline="")
        parts.append([item, speed * math.cos(angle), speed * math.sin(angle)])
    start = time.perf_counter()

    def tick():
        t = (time.perf_counter() - start) * 1000
        if t > duration:
            top.destroy()
            return
        for p in parts:
            p[2] += 0.55 * SCALE  # гравітація
            p[1] *= 0.985
            canvas.move(p[0], p[1], p[2])
        top.after(16, tick)

    tick()
