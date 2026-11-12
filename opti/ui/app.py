"""Головне вікно: згруповане меню, сторінки, теми, гарячі клавіші, трей, фонові задачі."""

import ctypes
import gc
import queue
import shutil
import subprocess
import sys
import threading
import time
import tkinter as tk
import traceback

from .. import APP_NAME, VERSION, cleaner, i18n, settings as settings_module, topmost
from ..backup import Backup
from ..common import (SYSTEM_DRIVE, SYSTEM_ROOT, close_splash, free_space, human, is_admin, log,
                      relaunch_as_admin, resource_path)
from ..gamemode import GameMode
from ..history import History
from ..monitor import Monitor
from ..registry import Registry
from ..settings import Settings, system_theme
from ..tweaks import Context
from . import gfx
from . import widgets as w
from .widgets import S

PAGES = [
    ("overview", "Огляд", "home"), ("cleaner", "Очищення", "broom"), ("tweaks", "Оптимізація", "bolt"),
    ("apps", "Програми", "download"), ("display", "Екран і звук", "monitor"),
    ("startup", "Автозапуск", "power"), ("processes", "Процеси", "diag"), ("disk", "Аналіз диска", "hdd"),
    ("network", "Мережа", "globe"), ("system", "Система", "chip"),
    ("tools", "Інструменти", "repair"),
    ("settings", "Налаштування", "settings"),
]
SECTIONS = [("main", ["overview", "cleaner", "tweaks", "startup"]),
            ("pc", ["apps", "display"]),
            ("analysis", ["processes", "disk", "network", "system"]),
            ("other", ["tools", "settings"])]
TITLES = {k: (t, i) for k, t, i in PAGES}


def page_title(key):
    """Назва розділу поточною мовою (ключ «nav.<key>»). Для невідомого ключа — сам ключ."""
    aliases = {"history": "settings", "look": "settings", "drivers": "system"}
    key = aliases.get(key, key)
    uk = TITLES[key][0] if key in TITLES else key
    return i18n.t("nav." + key, uk)


def section_title(section):
    """Назва групи меню поточною мовою (ключ «sec.<group>»)."""
    return i18n.t("sec." + section, section)

# Скільки сторінок готуємо за один крок черги. Раніше всі 15 сторінок
# створювалися одразу перед показом вікна — це ~4000 Tcl-команд і понад 2 с
# на старті. Тепер черга роздається малими порціями, щоб вікно зʼявилося
# негайно, а дотик до розділу вже був без затримки.
#
# Одна сторінка за крок: створення найважчої сторінки (твики) триває ~80 мс,
# а дві сторінки за крок давали блокування вікна на ~150 мс — це вже видно
# на око (відчуття затримки зʼявляється вище ~100 мс).
PREWARM_BATCH = 1


def page_class(key):
    from . import (page_apps, page_cleaner, page_disk, page_display, page_network, page_overview, page_processes,
                   page_settings, page_startup, page_system, page_tools, page_tweaks)
    aliases = {"history": "settings", "look": "settings", "drivers": "system"}
    key = aliases.get(key, key)
    return {
        "overview": page_overview.OverviewPage, "cleaner": page_cleaner.CleanerPage,
        "apps": page_apps.AppsPage, "display": page_display.DisplayPage,
        "tweaks": page_tweaks.TweaksPage, "startup": page_startup.StartupPage,
        "processes": page_processes.ProcessesPage, "disk": page_disk.DiskPage,
        "network": page_network.NetworkPage, "system": page_system.SystemPage, "tools": page_tools.ToolsPage,
        "settings": page_settings.SettingsPage,
    }[key]


class Watchdog:
    """«Чорна скринька»: якщо інтерфейс не відповідає довше limit секунд, записує в журнал, де саме
    застряг головний потік. Сам нічого не виправляє — лише показує причину наступного зависання."""

    def __init__(self, root, limit=3.0):
        self.root = root
        self.limit = limit
        self.beat = time.monotonic()
        self.main = threading.main_thread().ident
        self._stopped = False
        self._tick()
        threading.Thread(target=self._watch, daemon=True).start()

    def stop(self):
        self._stopped = True

    def _tick(self):
        if self._stopped:
            return
        self.beat = time.monotonic()
        try:
            if self.root.winfo_exists():
                self.root.after(250, self._tick)
        except tk.TclError:
            self._stopped = True

    def _watch(self):
        reported = False
        while not self._stopped:
            time.sleep(1)
            stalled = time.monotonic() - self.beat
            if stalled > self.limit and not reported:
                reported = True
                frame = sys._current_frames().get(self.main)
                where = "".join(traceback.format_stack(frame)[-12:]) if frame else "невідомо"
                log(f"Інтерфейс не відповідає {stalled:.0f} с. Головний потік зараз тут:\n{where}")
            elif stalled < 1:
                reported = False


def _release(*_):
    """Нічого не робить: лише тримає посилання, доки його не обробить головний потік."""


class Sidebar(tk.Frame):
    """Бокове меню: логотип, список розділів (прокручується, якщо не вміщається) і низ із правами та версією."""
    ITEM_H = 35
    WIDTH = 236

    def __init__(self, app):
        super().__init__(app.root, width=S(self.WIDTH), bg=w.SIDEBAR)
        self.pack_propagate(False)
        self.app = app
        self.width = S(self.WIDTH)
        self.active = None
        self.hover = None
        self.pill_y = None
        self.texts = {}
        self.sections = []
        self.rows = []  # (ключ, y у полотні меню)

        head = tk.Canvas(self, height=S(84), bg=w.SIDEBAR, highlightthickness=0, bd=0)
        head.pack(side="top", fill="x")
        self.logo = gfx.tile(S(42), w.G["bolt"], w.GRAD["brand"])
        head.create_image(S(22), S(24), image=self.logo, anchor="nw")
        head.create_text(S(76), S(38), text=APP_NAME, fill=w.TEXT, font=(w.DISPLAY, 18), anchor="w")
        head.create_text(S(77), S(58), text="System Optimizer", fill=w.FAINT, font=(w.FONT, 8), anchor="w")

        self.foot = tk.Canvas(self, height=S(84), bg=w.SIDEBAR, highlightthickness=0, bd=0)
        self.foot.pack(side="bottom", fill="x")
        self.foot.bind("<Configure>", lambda e: self._draw_bottom())

        self.menu = c = tk.Canvas(self, bg=w.SIDEBAR, highlightthickness=0, bd=0)
        c.pack(side="top", fill="both", expand=True)
        pill_w, pill_h = self.width - S(24), S(self.ITEM_H - 4)
        self.pill_img = gfx.rounded(pill_w, pill_h, S(w.RADIUS_MD), w.PILL)
        self.hover_img = gfx.rounded(pill_w, pill_h, S(w.RADIUS_MD), w.PILL_HOVER)
        self.marker_img = gfx.rounded(S(4), S(18), S(2), w.GRAD["brand"])
        self.hover_item = c.create_image(S(12), 0, image=self.hover_img, anchor="nw", state="hidden")
        self.pill = c.create_image(S(12), 0, image=self.pill_img, anchor="nw", state="hidden")
        self.marker = c.create_image(S(14), 0, image=self.marker_img, anchor="nw", state="hidden")

        y = S(w.SPACE_SM)
        self.sections = []  # (елемент полотна, ключ групи) — щоб перемалювати назви новою мовою
        for section, keys in SECTIONS:
            item = c.create_text(S(26), y + S(w.SPACE_SM), text=section_title(section), fill=w.FAINT,
                                 font=(w.DISPLAY, 7), anchor="w")
            self.sections.append((item, section))
            y += S(20)
            for key in keys:
                icon = TITLES[key][1]
                cy = y + S(self.ITEM_H - 4) / 2
                ic = c.create_text(S(40), cy, text=w.G[icon], fill=w.MUTED, font=(w.ICON_FONT, 12))
                tx = c.create_text(S(64), cy, text=page_title(key), fill=w.MUTED, font=(w.FONT, w.TEXT_MD), anchor="w")
                self.texts[key] = (ic, tx)
                self.rows.append((key, y))
                y += S(self.ITEM_H)
            y += S(w.RADIUS_SM)
        self.content_h = y
        c.configure(scrollregion=(0, 0, self.width, y))

        c.bind("<Configure>", lambda e: self.active and self._reveal(dict(self.rows)[self.active]))
        c.bind("<Motion>", self._motion)
        c.bind("<Button-1>", self._click)
        c.bind("<Enter>", lambda e: c.bind_all("<MouseWheel>", self._wheel))
        c.bind("<Leave>", lambda e: (c.unbind_all("<MouseWheel>"), self._set_hover(None)), add=False)

    def labels(self):
        """Усі підписи меню поточною мовою — так їх перевіряють тести й оновлює перемикач мови."""
        canvas = self.menu
        out = []
        for item in canvas.find_all():
            if canvas.type(item) == "text":
                out.append(canvas.itemcget(item, "text"))
        return out

    def set_language(self):
        """Перемалювати меню новою мовою без перебудови вікна."""
        for key, (ic, tx) in self.texts.items():
            self.menu.itemconfigure(tx, text=page_title(key))
        for item, section in self.sections:
            self.menu.itemconfigure(item, text=section_title(section))

    @property
    def scrollable(self):
        return self.content_h > self.menu.winfo_height()

    def _wheel(self, e):
        if self.scrollable:
            self.menu.yview_scroll(int(-e.delta / 120) * 2, "units")
            self._set_hover(self._row_at(self.menu.winfo_pointery() - self.menu.winfo_rooty()))

    def _row_at(self, y):
        y = self.menu.canvasy(y)
        for key, top in self.rows:
            if top <= y < top + S(self.ITEM_H - 4):
                return key
        return None

    def _motion(self, e):
        key = self._row_at(e.y)
        self._set_hover(key)
        self.menu.configure(cursor="hand2" if key else "")

    def _set_hover(self, key):
        if key == self.hover:
            return
        self.hover = key
        c = self.menu
        if key is None or key == self.active:
            c.itemconfigure(self.hover_item, state="hidden")
        else:
            c.coords(self.hover_item, S(12), dict(self.rows)[key])
            c.itemconfigure(self.hover_item, state="normal")
        for k, items in self.texts.items():
            if k != self.active:
                for item in items:
                    c.itemconfigure(item, fill=w.TEXT if k == key else w.MUTED)

    def _click(self, e):
        key = self._row_at(e.y)
        if key:
            self.app.show(key)

    def _reveal(self, top):
        """Прокручує меню так, щоб рядок з верхом top було видно."""
        view = self.menu.winfo_height()
        if view <= 1:  # ще не розкладено — повторимо, коли полотно отримає розмір
            return
        if not self.scrollable:
            self.menu.yview_moveto(0)
            return
        first = self.menu.canvasy(0)
        if top < first or top + S(self.ITEM_H) > first + view:
            self.menu.yview_moveto(max(0, top - view / 2) / self.content_h)

    def set_active(self, key):
        self.active = key
        c = self.menu
        target = dict(self.rows)[key]
        c.itemconfigure(self.hover_item, state="hidden")
        for k, (ic, tx) in self.texts.items():
            on = k == key
            c.itemconfigure(ic, fill=w.ACTIVE_ICON if on else w.MUTED)
            c.itemconfigure(tx, fill=w.TEXT if on else w.MUTED, font=(w.DISPLAY if on else w.FONT, 10))
        start = self.pill_y if self.pill_y is not None else target
        for item in (self.pill, self.marker):
            c.itemconfigure(item, state="normal")

        def step(t):
            self.pill_y = start + (target - start) * t
            c.coords(self.pill, S(12), self.pill_y)
            c.coords(self.marker, S(14), self.pill_y + (S(self.ITEM_H - 4) - S(18)) / 2)
        w.animate(self, "pill", w.DUR_SEGMENT, step, ease=w.ease_back)
        for ic, tx in self.texts.values():
            c.tag_raise(ic)
            c.tag_raise(tx)
        self._reveal(target)

    def _draw_bottom(self):
        f = self.foot
        f.delete("all")
        h = f.winfo_height()
        admin = self.app.admin
        text = i18n.t("nav.admin_mode" if admin else "nav.limited_mode")
        color = w.OK_FG if admin else w.WARN_FG
        chip_w, chip_h = self.width - S(40), S(34)
        self.chip_img = gfx.rounded(chip_w, chip_h, S(10), w.SUBTLE, w.BORDER)
        y = h - S(74)
        f.create_image(S(20), y, image=self.chip_img, anchor="nw", tags="chip")
        f.create_text(S(38), y + chip_h / 2, text=w.G["shield"], fill=color, font=(w.ICON_FONT, 11), tags="chip")
        f.create_text(S(56), y + chip_h / 2, text=text, fill=color, font=(w.DISPLAY, 9), anchor="w", tags="chip")
        if not admin:
            f.tag_bind("chip", "<Button-1>", lambda e: self.app.elevate())
            f.tag_bind("chip", "<Enter>", lambda e: f.configure(cursor="hand2"))
            f.tag_bind("chip", "<Leave>", lambda e: f.configure(cursor=""))
        f.create_text(S(22), h - S(22), text=i18n.t("nav.version", version=VERSION), fill=w.FAINT,
                      font=(w.FONT, 8), anchor="w")


class App:
    def __init__(self, start_page="overview", hidden=False):
        try:
            ctypes.windll.shcore.SetProcessDpiAwareness(1)
        except Exception:
            pass
        w.boost_process()
        self.root = root = tk.Tk()
        root.withdraw()
        self._closing = False
        self.admin = is_admin()
        self.settings = Settings()
        self.history = History()
        self.reg = Registry()
        self.backup = Backup()
        self.ctx = Context(self.reg, self.backup)
        # Разове очищення legacy-стану VPN (якщо залишився від старих версій).
        try:
            from ..common import cleanup_legacy_vpn
            cleanup_legacy_vpn(self.backup)
        except Exception as _e:
            from ..common import log as _log
            _log(f"Legacy VPN cleanup: {_e}")
        self.events = queue.Queue()
        self.monitor = Monitor()
        i18n.set_language(self._stored_language())  # мова з файлу налаштувань
        self.tray = None
        self.server = None
        self.current = None
        self.pages = {}
        self.junk_bytes = None  # останній результат сканування сміття (для оцінки стану)
        self.game = GameMode(self.backup)
        self.tweaks_changed = False  # зміни застосовано не зі сторінки «Оптимізація» (TweakList)
        self.game_busy = False
        self.game.restore_power()  # якщо минулого разу Opti закрили посеред гри
        self.topmost = topmost.AlwaysOnTop(on_toggle=self._topmost_toggled)

        root.title(APP_NAME + ("  ·  адміністратор" if self.admin else ""))
        try:
            root.iconbitmap(resource_path("icon.ico"))
        except tk.TclError:
            pass
        w.ANIMATIONS = self.settings["animations"]
        w.apply_theme(self.resolved_theme(), self.settings["accent"])
        w.refresh_motion()  # «Відтворення анімацій» у Windows: вимкнено — прибираємо рух
        w.setup(root)
        self.scale = w.SCALE
        sw, sh = root.winfo_screenwidth(), root.winfo_screenheight()
        width, height = min(S(1180), int(sw * 0.92)), min(S(820), int(sh * 0.88))
        root.geometry(f"{width}x{height}+{(sw - width) // 2}+{max(0, (sh - height) // 2 - S(20))}")
        root.minsize(min(S(980), width), min(S(640), height))
        root.report_callback_exception = self._on_tk_error
        root.protocol("WM_DELETE_WINDOW", self.on_close)
        root.bind("<Destroy>", self._on_root_destroyed, add="+")
        root.bind_all("<Control-KeyPress>", self._on_ctrl_key)
        root.bind_all("<F5>", lambda e: self.refresh_current())

        self.build()
        aliases = {"history", "look", "drivers"}
        self.show(start_page if (start_page in TITLES or start_page in aliases) else "overview")

        # Усі сторінки готуємо ДО показу вікна. Поки вікно приховане, роботу
        # не видно, а перший відкритий розділ не зʼявляється шматками: раніше
        # черга прогріву виконувалася вже на очах у користувача (ba8b0e3) —
        # вікно показувалось, а потім під ним доганяла геометрія всіх сторінок.
        # У режимі трея вікна немає — там прогрів робимо у фоні, у вільний час.
        if not hidden:
            self._prewarm_pages(flush=False)
        else:
            self._prewarm_schedule()

        self.watchdog = Watchdog(root)
        self._poll()
        self._monitor_tick()
        root.after(15_000, self._background_tick)
        root.after(5_000, self._game_tick)
        root.after(3_000, self._heal_autostart)
        if self.settings["tray"]:
            self.start_tray()
        if self.settings["always_on_top"]:
            if self._switch_always_on_top(True):
                self.settings["always_on_top"] = False  # комбінація не захопилась — не показуємо брехню
                log("«Поверх усіх»: не вдалося захопити комбінацію при старті")
            self.refresh_current()  # показати справжній стан одразу, не «вмикання…»

        if not hidden:
            # Вікно показуємо невидимим: спершу намалюється за заставкою,
            # потім заставка зникає і вікно плавно зʼявляється вже готове.
            self.show_window(fade=True)
            if not self.settings["first_run_done"]:
                root.after(900, self.first_run)
        else:
            close_splash()
            root.after(1000, self._prewarm_schedule)

    # ---------------------------------------------------------------- побудова

    def resolved_theme(self):
        theme = self.settings["theme"]
        return system_theme() if theme == "system" else theme

    def build(self):
        for child in self.root.winfo_children():
            if not isinstance(child, tk.Toplevel):
                child.destroy()
        self.pages = {}
        self.toaster = w.Toaster(self.root)
        self.sidebar = Sidebar(self)
        self.sidebar.pack(side="left", fill="y")
        main = tk.Frame(self.root, bg=w.BG)
        main.pack(side="left", fill="both", expand=True)
        self._build_topbar(main)
        if not self.admin:
            card = w.Card(main, pad=10, fill=w.BANNER_BG, border=w.BANNER_BORDER)
            card.pack(fill="x", padx=S(28), pady=(S(16), 0))
            w.glyph(card.body, "shield", 12, w.WARN_FG).pack(side="left", padx=(S(4), S(10)))
            w.label(card.body, i18n.t("nav.no_admin"), 9, w.BANNER_FG).pack(side="left")
            w.Button(card.body, i18n.t("nav.elevate"), self.elevate, small=True, icon="admin").pack(side="right")
        self.host = tk.Frame(main, bg=w.BG)
        self.host.pack(fill="both", expand=True)

    def _build_topbar(self, parent):
        """Верхня панель: назва розділу й швидке перемикання мови та теми."""
        bar = tk.Frame(parent, bg=w.BG, height=S(56))
        bar.pack(side="top", fill="x", padx=S(28), pady=(S(14), 0))
        bar.pack_propagate(False)
        self.crumb_title = tk.StringVar(value=page_title(self.current or "overview"))
        # Компактна кнопка глобального пошуку (та сама дія, що й Ctrl+K).
        w.Button(bar, "Ctrl+K", self.open_palette, small=True, kind="secondary").pack(side="left")
        # Компактний кластер налаштувань: мова + тема, без окремого підпису.
        w.Button(bar, "", self.toggle_theme, small=True, icon="color").pack(side="right")
        self.lang_seg = w.Segmented(bar, [("uk", "UA"), ("en", "EN")], self._set_language,
                                    i18n.get_language())
        self.lang_seg.pack(side="right", padx=(0, S(w.SPACE_MD)))

    def _stored_language(self):
        """Мова з налаштувань; у старих файлах і в тестових словниках ключа може не бути."""
        try:
            return i18n.normalize(self.settings["language"])
        except KeyError:
            return i18n.DEFAULT_LANG

    def _set_language(self, lang):
        self.apply_language(lang)
        self.toast(i18n.t("set.language_changed"), "info")

    def toggle_theme(self):
        self.settings["theme"] = "light" if self.resolved_theme() == "dark" else "dark"
        self.apply_appearance()

    def apply_appearance(self):
        """Перебудовує інтерфейс у новій темі/акценті без перезапуску."""
        w.ANIMATIONS = self.settings["animations"]
        w.apply_theme(self.resolved_theme(), self.settings["accent"])
        w.style_root(self.root)
        current = self.current
        self.current = None
        self.build()
        gc.collect()  # старий інтерфейс прибираємо одразу й саме в головному потоці
        self.show(current or "overview")
        w.dark_titlebar(self.root)
        if self.tray:
            self.tray.refresh_icon(force=True)

    def apply_language(self, lang=None):
        """Миттєво перемкнути мову в усьому відкритому вікні."""
        lang = i18n.normalize(lang if lang is not None else self._stored_language())
        i18n.set_language(lang)
        self.settings["language"] = lang
        current = self.current or "overview"
        self._prewarm_queue = []
        self.pages = {}          # сторінки кешували текст старою мовою — перебудовуємо
        self.current = None
        self.build()
        self.show(current)
        self.sidebar.set_language()
        if hasattr(self, "crumb_title"):
            self.crumb_title.set(page_title(current))
        if self.tray:
            self.tray.refresh_icon(force=True)

    def _ensure_page(self, key):
        """Створити сторінку, якщо її ще немає. Повертає віджет або None, якщо не вийшло."""
        if key in self.pages:
            return self.pages[key]
        try:
            self.pages[key] = page_class(key)(self.host, self)
        except Exception as e:
            log(f"Попередній рендеринг сторінки {key}: {e}")
            return None
        return self.pages[key]

    def _prewarm_pages(self, flush=True):
        """Створює всі сторінки одразу — до показу вікна.

        Поки вікно приховане, це непомітно: користувач бачить лише екран
        завантаження. Збита сторінка не зупиняє розрахунок — її пропускаємо
        (див. _ensure_page).

        flush=False — не рахувати геометрію одразу. Поки вікно приховане,
        розміри ще не ті, і картинки довелося б малювати двічі: спершу для
        прихованого вікна, потім для справжнього. Геометрія і так
        рахується одразу після показу вікна (show_window -> dark_titlebar).
        """
        for key in TITLES:
            self._ensure_page(key)
        if not flush:
            return
        try:
            self.root.update_idletasks()
        except tk.TclError:
            pass

    def _prewarm_schedule(self):
        """Поставить чергу попереднього рендерингу, не створюючи сторінки зараз.

        Кроки черги йдуть через after(1), а не after_idle: Tcl виконує всі
        after_idle, заплановані під час обробки Idle, у ТОМУ Ж проході — тож
        черга з 11 кроків виконувалася за один виклик і на 1,2 с заважала
        інтерфейс. З after(1) кроки розділяються, тож між ними вікно
        відповідає на кліки.
        """
        self._prewarm_queue = [key for key in TITLES if key not in self.pages]
        if self._prewarm_queue:
            try:
                self.root.after(1, self._prewarm_step)
            except tk.TclError:
                pass

    def _prewarm_step(self):
        """Один крок черги: готуємо кілька сторінок і ставимо наступний крок."""
        if not self._is_alive():
            return
        queue = getattr(self, "_prewarm_queue", None) or []
        self._prewarm_queue = queue
        built = 0
        while built < PREWARM_BATCH and self._prewarm_queue:
            self._ensure_page(self._prewarm_queue.pop(0))
            built += 1
        if self._prewarm_queue:
            try:
                self.root.after(1, self._prewarm_step)
            except tk.TclError:
                pass
            return
        try:
            # геометрію рахуємо лише коли черга порожня: update_idletasks сам виконує
            # відкладені дії, тож у розпалі черги він проганяв би всі кроки одразу
            self.root.update_idletasks()
        except tk.TclError:
            pass

    def show(self, key):
        # Аліаси об'єднаних сторінок: старий ключ відкриває хост-сторінку на потрібній вкладці.
        _aliases = {"history": ("settings", "history"), "look": ("settings", "look"),
                    "drivers": ("system", "drivers")}
        _pending_tab = None
        if key in _aliases:
            host, _pending_tab = _aliases[key]
            key = host
        if key not in self.pages:
            self.pages[key] = page_class(key)(self.host, self)
            # сторінку вже створили — прибираємо її з черги попереднього рендерингу
            queue = getattr(self, "_prewarm_queue", None)
            if queue and key in queue:
                queue.remove(key)
        new_page = self.pages[key]
        if _pending_tab is not None and hasattr(new_page, "activate_tab"):
            new_page.activate_tab(_pending_tab)
        old_key = self.current
        old_page = self.pages.get(old_key) if old_key else None

        if old_key == key and new_page.winfo_ismapped():
            return

        # Унікальний токен для скасування попередніх незавершених переходів
        self._transition_token = getattr(self, "_transition_token", 0) + 1
        token = self._transition_token

        # Скасовуємо будь-які активні анімації на всіх сторінках і прибираємо зайві
        for p_key, p in self.pages.items():
            w.cancel_anim(p, "enter")
            w.cancel_anim(p, "exit")
            if p is not old_page and p is not new_page:
                p.place_forget()

        self.current = key
        self.sidebar.set_active(key)
        if hasattr(self, "crumb_title"):
            self.crumb_title.set(page_title(key))
        self.monitor.want_gpu = key in ("overview", "system")
        if hasattr(new_page, "on_show"):
            new_page.on_show()
        if old_page and old_page is not new_page and hasattr(old_page, "on_hide"):
            old_page.on_hide()

        if not w.ANIMATIONS or old_page is None or not old_page.winfo_ismapped():
            # Миттєвий перехід без анімації (якщо вимкнено або перший показ)
            if old_page and old_page is not new_page:
                old_page.place_forget()
            new_page.place(x=0, y=0, relwidth=1, relheight=1)
            new_page.lift()
            if hasattr(new_page, "header_tile"):
                new_page.header_tile.pop()
            return

        # Плавна послідовна анімація: забирання старих елементів -> з'явлення нових
        exit_offset = S(20)
        enter_offset = S(26)
        exit_ms = w.DUR_PAGE_EXIT
        enter_ms = w.DUR_PAGE_ENTER

        def start_enter():
            if self._transition_token != token:
                return
            if old_page and old_page is not new_page:
                old_page.place_forget()

            new_page.place(x=0, y=enter_offset, relwidth=1, relheight=1)
            new_page.lift()
            new_page.update_idletasks()

            def step_enter(t):
                if self._transition_token != token:
                    return
                new_page.place_configure(y=int(enter_offset * (1 - t)))

            def done_enter():
                if self._transition_token != token:
                    return
                new_page.place_configure(y=0)
                if hasattr(new_page, "header_tile"):
                    new_page.header_tile.pop()

            w.animate(new_page, "enter", enter_ms, step_enter, done=done_enter, ease=w.ease_out)

        if old_page and old_page is not new_page:
            def step_exit(t):
                if self._transition_token != token:
                    return
                old_page.place_configure(y=int(-exit_offset * t))

            w.animate(old_page, "exit", exit_ms, step_exit, done=start_enter, ease=w.ease_in_out)
        else:
            start_enter()

    def refresh_current(self):
        page = self.pages.get(self.current)
        if page is not None and hasattr(page, "refresh"):
            page.refresh()

    def _on_ctrl_key(self, e):
        # клавіші за кодом, а не символом — щоб працювало й в українській розкладці
        if e.keycode == 75:  # K
            self.open_palette()
        elif 49 <= e.keycode <= 57:
            index = e.keycode - 49
            order = [k for _, keys in SECTIONS for k in keys]
            if index < len(order):
                self.show(order[index])

    def open_palette(self):
        from .palette import CommandPalette
        CommandPalette(self)

    def first_run(self):
        self.settings["first_run_done"] = True
        if self.ask("Вітаємо в Opti!", "Запустити швидку оптимізацію? Opti знайде сміття та рекомендовані "
                    "налаштування і покаже, що саме змінить, — нічого не відбудеться без вашої згоди.",
                    ok="Так, почати", cancel="Пізніше", kind="question"):
            self.quick_optimize()

    def quick_optimize(self):
        from .wizard import QuickOptimize
        self.show_window()
        QuickOptimize(self)

    # ---------------------------------------------------------------- поверх усіх

    def _topmost_toggled(self, state):
        """Викликається з потоку комбінації (НЕ з ui-потоку!) — лише через post."""
        if state is None:
            self.post(self.notify, "Не вдалося зробити це вікно «поверх усіх» — ймовірно, воно захищене",
                      "error")
        else:
            self.post(self.notify, "Активне вікно поверх усіх вікон" if state else "Звичайний режим",
                      "ok" if state else "info")

    def set_always_on_top(self, enabled, notice=True):
        """Вмикає/вимикає комбінацію «поверх усіх»; зберігає стан у налаштуваннях."""
        self.settings["always_on_top"] = bool(enabled)

        def work():
            return self._switch_always_on_top(bool(enabled))

        def done(error):
            if error:
                self.settings["always_on_top"] = False
                if notice:
                    self.info("Не вдалося перехопити комбінацію",
                              f"{error}\n\nСпробуйте іншу комбінацію — можливо, її зайняла інша програма.")
            elif notice:
                self.notify("«Поверх усіх» увімкнено — " +
                            (self.settings["always_on_top_combo"] or "").replace("+", " + ").upper())
                log(f"«Поверх усіх»: увімкнено, комбінація {self.topmost.combo}")
            self.refresh_current()  # оновити чіп стану на сторінці «Інструменти»

        self.bg(work, done)

    def change_always_on_top_combo(self, combo):
        """Міняє комбінацію: перевіряє, що вона вільна, і зберігає. Працює й коли функція вимкнена."""

        def work():
            was_on = self.topmost.active
            ok, text = self.topmost.restart(combo)
            if not was_on:
                self.topmost.stop()  # просто перевіряли, що комбінація вільна
            return ok, text

        def done(result):
            ok, text = result
            if not ok:
                self.info("Комбінація зайнята", "««{}»» не вдалося перехопити: ймовірно, її вже "
                          "використовує інша програма. Залишили попередню.".format(text))
                return
            self.settings["always_on_top_combo"] = text.lower()
            shown = text.replace("+", " + ").upper()
            if self.topmost.active:
                log(f"«Поверх усіх»: комбінація змінена на {text}")
                self.notify(f"Комбінація змінена: {shown}")
            else:
                self.toast(f"Комбінація {shown} збережена", "ok")
            self.refresh_current()  # оновити чіп комбінації на сторінці «Інструменти»

        self.bg(work, done)

    def _switch_always_on_top(self, enabled):
        """Працює у фонову чергу: повертає текст помилки або None. Викликається й без self.bg."""
        if not enabled:
            self.topmost.stop()
            log("«Поверх усіх»: вимкнено")
            return None
        ok, text = self.topmost.start(self.settings["always_on_top_combo"])
        return None if ok else text

    # ---------------------------------------------------------------- вікно, трей

    def show_window(self, fade=False):
        """Показує вікно.

        З fade вікно спершу невидиме (alpha 0) і зʼявляється вже
        намальованим: екран завантаження ховається лише тоді, коли перший
        малюнок готовий. Інакше заставка й головне вікно видно одночасно,
        а користувач бачить ще й недомальований макет.
        """
        root = self.root
        if fade:
            root.attributes("-alpha", 0.0)
        root.deiconify()
        root.state("normal")
        root.lift()
        root.focus_force()
        w.dark_titlebar(root)
        if fade:
            self._await_paint()

    def _await_paint(self):
        """Чекаємо першого малюнка вікна, щоб показати його вже готовим."""
        self._revealed = False
        root = self.root
        root.bind("<Expose>", self._on_painted, add="+")
        root.after(2000, self._on_painted)  # страховка, якщо Expose не прийде

    def _on_painted(self, event=None):
        """Перший малюнок готовий: ховаємо заставку й плавно показуємо вікно."""
        if getattr(self, "_revealed", False):
            return
        self._revealed = True
        try:
            self.root.unbind("<Expose>", self._on_painted)
        except Exception:
            pass
        close_splash()
        self.fade_in()

    def fade_in(self, ms=280):
        """Плавна поява вікна."""
        w.animate(self.root, "appear", ms, lambda t: self.root.attributes("-alpha", t))

    def start_tray(self):
        if self.tray:
            return
        try:
            from .tray import Tray
            self.tray = Tray(self)
        except Exception as e:  # трей — не критичний
            log(f"Трей недоступний: {e}")
            self.tray = None

    def stop_tray(self):
        if self.tray:
            self.tray.stop()
            self.tray = None

    def on_close(self):
        self.close_overlays()
        if self.tray and self.settings["minimize_to_tray"]:
            self.root.withdraw()
            if not self.settings["tray_hint_shown"]:
                self.settings["tray_hint_shown"] = True
                self.notify("Opti працює у треї — біля годинника. Повністю закрити можна через меню значка.")
        else:
            self.quit()

    def close_overlays(self):
        """Закриває все, що відкрите поверх вікна: діалоги, майстер, палітра, тест екрана, конфеті.

        Без цього хрестик ламає інтерфейс у двох місцях:
        — вікна без рамки (палітра Ctrl+K) і повноекранні (тест екрана) не ховаються разом
          із головним вікном, тож після «закриття» на екрані лишається плаваюче вікно;
        — grab модального діалогу переживає withdraw(), і коли головне вікно показують
          знову, усі кліки перехоплює невидимий діалог — програма виглядає завислою.

        Знищення діалога повертає йому типове значення (остання кнопка = «Скасувати»),
        тож незакрите питання просто знімається.
        """
        try:
            grab = self.root.grab_current()
        except tk.TclError:
            grab = None
        if grab is not None:
            try:
                grab.grab_release()
            except tk.TclError:
                pass
        for child in self.root.winfo_children():
            if isinstance(child, tk.Toplevel):
                try:
                    child.destroy()
                except tk.TclError:
                    pass

    def quit(self):
        self._closing = True
        w.restore_process()

        if hasattr(self, "watchdog"):
            self.watchdog.stop()
        if hasattr(self, "monitor") and hasattr(self.monitor, "stop"):
            self.monitor.stop()
        if hasattr(self, "toaster") and self.toaster:
            self.toaster.clear()
        if self.game.active:
            self.game.stop()  # повертаємо пріоритети й схему живлення
        if hasattr(self, "topmost"):
            self.topmost.stop()
        self.stop_tray()
        if self.server:
            self.server.close()
        self._cancel_all_after()
        try:
            self.root.destroy()
        except tk.TclError:
            pass

    def _cancel_all_after(self):
        """Скасовуємо всі таймери: жоден не має встигнути після знищення вікна.

        Поруч прибираємо «осиротілі» команди: після `after_cancel` Tkinter лишає
        у `_tclCommands` записи, яких уже немає в інтерпретаторі (у Tkinter 3.12
        імена двох after-підписок можуть збігтися, і тоді команда видаляється двічі).
        Без цього `root.destroy()` падає з «can't delete Tcl command».
        """
        try:
            for aid in self.root.tk.call("after", "info"):
                try:
                    self.root.after_cancel(aid)
                except tk.TclError:
                    pass
            stack = [self.root]
            while stack:
                widget = stack.pop()
                try:
                    stack.extend(widget.winfo_children())
                    cmds = getattr(widget, "_tclCommands", None)
                    if cmds:
                        widget._tclCommands = [n for n in cmds
                                               if self.root.tk.call("info", "commands", n)]
                except tk.TclError:
                    pass
        except tk.TclError:
            pass

    def _on_root_destroyed(self, event):
        if getattr(event, "widget", None) is self.root:
            self._closing = True
            w.restore_process()
            if hasattr(self, "watchdog"):
                self.watchdog.stop()
            if hasattr(self, "monitor") and hasattr(self.monitor, "stop"):
                self.monitor.stop()
            if hasattr(self, "toaster") and self.toaster:
                self.toaster.clear()
            if hasattr(self, "topmost"):
                self.topmost.stop()
            # Вікно знищене — значок у трей і «замок» однієї копії теж мусять зникнути,
            # інакше наступний запуск Opti лише надішле запит мертвому процесу (програма «зависла»).
            self.stop_tray()
            if self.server:
                self.server.close()
                self.server = None
            self._cancel_all_after()

    def _is_alive(self):
        if getattr(self, "_closing", False):
            return False
        try:
            return bool(self.root and self.root.winfo_exists())
        except (tk.TclError, AttributeError):
            return False

    def notify(self, text, kind="ok"):
        """Системне сповіщення, якщо вікно приховано, інакше — тост у вікні."""
        if self.tray and self.root.state() == "withdrawn":
            self.tray.notify(text)
        else:
            self.toast(text, kind)

    # ---------------------------------------------------------------- моніторинг і фон

    def _monitor_tick(self):
        if not self._is_alive():
            return
        try:
            is_withdrawn = self.root.state() == "withdrawn"
            if not is_withdrawn or self.tray:
                self.monitor.sample()
            page = self.pages.get(self.current)
            if page is not None and hasattr(page, "on_tick") and not is_withdrawn:
                page.on_tick()
            if self.tray:
                self.tray.update(self.monitor.last(self.monitor.cpu), self.monitor.last(self.monitor.ram))
        except Exception as e:
            log(f"Монітор: {e}")
        if self._is_alive():
            try:
                self.root.after(1000, self._monitor_tick)
            except tk.TclError:
                pass

    def _background_tick(self):
        if not self._is_alive():
            return
        """Раз на хвилину: автоочищення за розкладом і попередження про брак місця."""
        now = time.time()
        s = self.settings
        period = {"daily": 86400, "weekly": 7 * 86400}.get(s["auto_clean"])
        if period and now - s["last_auto_clean"] > period:
            s["last_auto_clean"] = now
            self.bg(self.auto_clean, lambda freed: self.notify(f"Автоочищення: звільнено {human(freed)}")
                    if freed else None)
        if s["low_disk_alert"] and now - s["last_disk_alert"] > 86400:
            free = free_space()
            total = shutil.disk_usage(SYSTEM_ROOT).total
            if free < 15 * 1024 ** 3 or free / total < 0.1:
                s["last_disk_alert"] = now
                self.notify(f"На диску {SYSTEM_DRIVE} лишилось {human(free)}. Відкрийте Opti → Очищення.", "warn")
        if self._is_alive():
            try:
                self.root.after(60_000, self._background_tick)
            except tk.TclError:
                pass

    def _heal_autostart(self):
        def work():  # може запускати PowerShell (Планувальник) — тільки не в потоці інтерфейсу
            try:
                return settings_module.heal_autostart(self.reg, self.settings)
            except OSError as e:
                log(f"Перевірка автозапуску: {e}")
                return None
        self.bg(work, lambda message: message and self.notify(message, "info"))

    def _game_tick(self):
        if not self._is_alive():
            return
        """Раз на 5 секунд: чи запустилась або закрилась гра (ігровий режим Opti)."""
        s = self.settings
        if (s["game_mode"] or self.game.active) and not self.game_busy:
            g = self.game
            g.options = {"power": s["game_power"], "priority": s["game_priority"], "background": s["game_background"]}
            g.extra_games = {name.lower() for name in s["game_extra"]}
            if not s["game_mode"] and g.active:  # режим вимкнули посеред гри — повертаємо все одразу
                work = lambda: (g.stop(), ("stop", ""))[1]  # noqa: E731
            else:
                work = g.tick
            self.game_busy = True
            # on_error = self._game_event: він першим рядком скидає game_busy, без нього ігровий
            # режим перестав би стежити за іграми назавжди
            self.bg(work, self._game_event, on_error=self._game_event)
        if self._is_alive():
            try:
                self.root.after(5_000, self._game_tick)
            except tk.TclError:
                pass

    def _game_event(self, event):
        self.game_busy = False
        if event:
            kind, name = event
            if kind == "start":
                self.history.add("profile", f"Ігровий режим: {name}", "пріоритети та схема живлення")
                self.notify(f"Ігровий режим: {name}. Фонові програми пригальмовано, грі — пріоритет.")
            elif name:
                self.history.add("profile", f"Ігровий режим завершено: {name}", "усе повернуто як було")
                self.notify(f"{name} закрито — налаштування повернуто", "info")
        page = self.pages.get("tweaks")
        if page is not None and hasattr(page, "update_game_status"):
            page.update_game_status()

    def auto_clean(self):
        cats = [c for c in cleaner.CATEGORIES if c.default and (self.admin or not c.admin)]
        freed = sum(cleaner.clean(c)[0] for c in cats)
        self.history.add("clean", "Автоочищення за розкладом", human(freed), bytes=freed)
        return freed

    # ---------------------------------------------------------------- повідомлення

    def toast(self, text, kind="ok"):
        self.toaster.show(text, kind)

    def ask(self, title, message, **kw):
        return w.ask(self.root, title, message, **kw)

    def info(self, title, message, **kw):
        w.info(self.root, title, message, **kw)

    def prompt(self, title, message, **kw):
        return w.prompt(self.root, title, message, **kw)

    # ---------------------------------------------------------------- права

    def elevate(self, extra=()):
        args = ["--page", self.current or "overview", "--no-elevate", *extra]
        # спершу звільняємо «замок» однієї копії, інакше нова копія вирішить, що Opti вже запущено, і закриється
        if self.server:
            self.server.close()
            self.server = None
        if relaunch_as_admin(args):
            self.quit()
        else:  # запит UAC скасовано — лишаємось і повертаємо «замок»
            from .instance import Server
            try:
                self.server = Server(lambda: self.post(self.show_window),
                                     lambda: self.post(self.start_uninstall))
            except OSError:
                pass

    def launch_installed(self):
        """Запускає встановлену копію Opti замість цієї."""
        from ..installer import INSTALLED_EXE
        if self.server:  # звільняємо «замок» однієї копії, інакше нова одразу закриється
            self.server.close()
            self.server = None
        subprocess.Popen([INSTALLED_EXE, "--page", self.current or "overview"], close_fds=True)
        self.quit()

    def start_uninstall(self):
        """Видалення Opti (з «Програм» Windows або з налаштувань)."""
        self.show_window()
        self.show("settings")
        self.pages["settings"].uninstall()

    def require_admin(self, what):
        """True, якщо права є; інакше пропонує перезапуск."""
        if self.admin:
            return True
        if self.ask("Потрібні права адміністратора",
                    f"{what} потребує прав адміністратора. Перезапустити Opti як адміністратор?",
                    ok="Перезапустити", kind="warn"):
            self.elevate()
        return False

    # ---------------------------------------------------------------- фонові задачі

    def bg(self, work, done=None, on_error=None):
        """Виконує work() у фоновому потоці, потім done(результат) у потоці інтерфейсу.

        on_error — викликається, коли work() кинув виняток (у потоці інтерфейсу, без аргументів).
        Потрібен там, де прапорці «йде робота» (busy/scanning/loading) скидаються лише всередині done:
        без нього вони лишилися б назавжди, а сторінка перестала б реагувати на кліки.
        """
        def runner():
            nonlocal work, done
            try:
                result = work()
            except Exception as e:
                log("Помилка: " + traceback.format_exc())
                if on_error is not None:
                    self.post(on_error)
                self.post(self.info, "Помилка", str(e) or e.__class__.__name__, kind="error")
                result, done = None, None
            if done:
                self.post(done, result)
            # Останні посилання на замикання (а через них — на віджети й змінні Tk) віддаємо головному
            # потоку: об'єкти Tk не можна знищувати з фонового потоку.
            self.post(_release, work, done, on_error)
            work = done = None
        threading.Thread(target=runner, daemon=True).start()

    def post(self, fn, *args, **kwargs):
        """Безпечно викликати з фонового потоку."""
        self.events.put((fn, args, kwargs))

    def _poll(self):
        try:
            while True:
                fn, args, kwargs = self.events.get_nowait()
                try:
                    fn(*args, **kwargs)
                except tk.TclError as e:
                    # результат фонової задачі прийшов, а сторінку вже перебудовано (зміна теми тощо) — не помилка
                    if "bad window path" not in str(e) and "invalid command name" not in str(e):
                        self._on_tk_error(type(e), e, e.__traceback__)
                except Exception as e:  # помилка однієї дії не має зупиняти цикл подій
                    self._on_tk_error(type(e), e, e.__traceback__)
        except queue.Empty:
            pass
        if self._is_alive():
            try:
                self.root.after(30, self._poll)
            except tk.TclError:
                pass

    def _on_tk_error(self, exc, value, tb):
        if getattr(self, "_closing", False):
            return
        msg = str(value)
        if "application has been destroyed" in msg or "bad window path" in msg:
            return
        log("Помилка інтерфейсу: " + "".join(traceback.format_exception(exc, value, tb)))
        try:
            self.toast(f"Помилка: {value}", "error")
        except Exception:
            pass

    def run(self):
        self.root.mainloop()
