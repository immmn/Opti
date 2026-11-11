"""Сторінка «Огляд»: оцінка стану, живі графіки, «З чого почати», відеокарта, рекомендації, залізо, диски."""

import shutil
import time
import tkinter as tk

from .. import network, score, security, startup, sysinfo, systools
from ..common import SYSTEM_ROOT, duration, human, plural
from ..i18n import t as tr
from ..tweaks import TWEAKS
from ..workers import run_parallel
from . import gfx
from . import widgets as w
from .widgets import S

REC_STYLE = {"warn": ("warn", "amber"), "info": ("info", "blue"), "ok": ("ok", "green")}


def speed(n):
    return f"{human(n)}{tr('unit.per_sec')}"


class OverviewPage(tk.Frame):
    def __init__(self, parent, app):
        super().__init__(parent, bg=w.BG)
        self.app = app
        self.loaded = False
        self.info = None
        self._destroyed = False
        self._tick_counter = 0
        self._tick_after = None

        actions = w.page_header(self, "Огляд системи", "Стан комп'ютера наживо і що можна покращити",
                                "home", "blue", page="overview")
        self.spinner = w.Spinner(actions)
        self.spinner.pack(side="left", padx=(0, S(10)))
        w.Button(actions, tr("ov.refresh"), self.refresh, icon="refresh").pack(side="left", padx=(0, S(8)))
        w.Button(actions, tr("ov.quick"), app.quick_optimize, kind="primary", icon="bolt").pack(side="left")

        scroll = w.ScrollFrame(self)
        scroll.pack(fill="both", expand=True)
        body = scroll.inner

        top = tk.Frame(body, bg=w.BG)
        top.pack(fill="x", pady=(0, S(16)))
        top.columnconfigure(0, weight=2, uniform="top")
        top.columnconfigure(1, weight=3, uniform="top")
        self._build_health(top)
        self._build_live(top)

        self.gpu_card = w.Card(body, tr("ov.gpu"), "monitor", "green", subtitle=tr("ov.gpu_sub"))
        self._build_gpu()

        self.recs = w.Card(body, tr("ov.recs"), "sync", "violet", subtitle=tr("ov.recs_sub"))
        self.recs.pack(fill="x", pady=(0, S(16)))
        w.Skeleton(self.recs.content, rows=2).pack(fill="x")

        grid = tk.Frame(body, bg=w.BG)
        grid.pack(fill="x")
        for c in range(3):
            grid.columnconfigure(c, weight=1, uniform="cards")
        self.cards = {}
        layout = [("windows", "Windows", "system", "blue"), ("cpu", tr("ov.hw_cpu"), "chip", "cyan"),
                  ("gpu", tr("ov.hw_gpu"), "monitor", "green"), ("ram", tr("ov.hw_ram"), "memory", "violet"),
                  ("uptime", tr("ov.hw_uptime"), "clock", "orange"), ("power", tr("ov.hw_power"), "flash", "pink")]
        for i, (key, title, icon, grad) in enumerate(layout):
            card = InfoCard(grid, title, icon, grad)
            card.grid(row=i // 3, column=i % 3, sticky="nsew",
                      padx=(0 if i % 3 == 0 else S(8), 0 if i % 3 == 2 else S(8)), pady=(0, S(16)))
            card.hover_border()
            self.cards[key] = card

        self.disks = w.Card(body, tr("ov.disks"), "hdd", "teal")
        self.disks.pack(fill="x", pady=(0, S(16)))
        w.Skeleton(self.disks.content, rows=2, height=10, gap=18).pack(fill="x")

        # Щойно встановлена Windows — «З чого почати» нагорі; інакше внизу, щоб не заважав
        fresh = sysinfo.fresh_install_days(app.reg) is not None
        self._build_start(body, before=top if fresh else None)
        self.gpu_anchor = self.recs  # картка відеокарти з'являється перед рекомендаціями

    # ---------------------------------------------------------------- побудова

    def _build_start(self, body, before=None):
        card = w.Card(body, tr("ov.start"), "star", "green",
                      subtitle=tr("ov.start_sub"), collapsible=True)
        if before is not None:
            card.pack(fill="x", pady=(0, S(16)), before=before)
        else:
            card.pack(fill="x", pady=(0, S(24)))
        app = self.app
        steps = [("shield", "blue", tr("ov.step_restore"), tr("ov.step_restore_sub"), self.create_point),
                 ("chip", "teal", tr("ov.step_drivers"), tr("ov.step_drivers_sub"), lambda: app.show("drivers")),
                 ("download", "violet", tr("ov.step_apps"), tr("ov.step_apps_sub"), lambda: app.show("apps")),
                 ("monitor", "pink", tr("ov.step_display"), tr("ov.step_display_sub"), lambda: app.show("display")),
                 ("bolt", "orange", tr("ov.step_tweaks"), tr("ov.step_tweaks_sub"), lambda: app.show("tweaks"))]
        grid = tk.Frame(card.content, bg=w.CARD)
        grid.pack(fill="x")
        for i, (icon, grad, title, desc, command) in enumerate(steps):
            grid.columnconfigure(i, weight=1, uniform="start")
            cell = w.Card(grid, pad=12, fill=w.SUBTLE)
            cell.grid(row=0, column=i, sticky="nsew", padx=(0 if i == 0 else S(5), 0 if i == len(steps) - 1
                                                                                   else S(5)))
            head = tk.Frame(cell.body, bg=cell.fill)
            head.pack(fill="x")
            w.Tile(head, icon, grad, 30).pack(side="left")
            w.label(head, str(i + 1), 16, w.FAINT, bold=True).pack(side="right")
            w.label(cell.body, title, 10, bold=True).pack(anchor="w", pady=(S(6), 0))
            w.label(cell.body, desc, 8, w.MUTED, wrap=True).pack(fill="x")
            cell.hover_border()
            w.clickable(cell, command)

    def create_point(self):
        self.spinner.start()

        def done(code):
            self.spinner.stop()
            if code == 0:
                self.app.history.add("restore", tr("ov.restore_point"))
                self.app.toast(tr("ov.restore_toast"))
            elif code is not None:
                self.app.toast(tr("ov.restore_failed"), "error")
        self.app.bg(lambda: systools.create_restore_point(tr("ov.restore_name")), done)

    def _build_health(self, parent):
        card = w.Card(parent, tr("ov.health"), "shield", "brand", subtitle=tr("ov.health_sub"))
        card.grid(row=0, column=0, sticky="nsew", padx=(0, S(8)))
        row = tk.Frame(card.content, bg=w.CARD)
        row.pack(fill="x")
        self.score_ring = w.Ring(row, 128, 12, w.ACCENT, tr("ov.of100"), font_size=26)
        self.score_ring.pack(side="left", padx=(0, S(16)))
        right = tk.Frame(row, bg=w.CARD)
        right.pack(side="left", fill="x", expand=True)
        self.verdict = w.label(right, tr("ov.analyzing"), 13, bold=True)
        self.verdict.pack(anchor="w")
        self.verdict_sub = w.label(right, "", 9, w.MUTED, wrap=True)
        self.verdict_sub.pack(fill="x")
        self.parts_box = tk.Frame(card.content, bg=w.CARD)
        self.parts_box.pack(fill="x", pady=(S(12), 0))

    def _build_live(self, parent):
        card = w.Card(parent, tr("ov.live"), "diag", "cyan", subtitle=tr("ov.live_sub"))
        card.grid(row=0, column=1, sticky="nsew", padx=(S(8), 0))
        self.live_dot = w.Chip(card.actions, "● LIVE", "ok", 7)
        self.live_dot.pack()
        grid = tk.Frame(card.content, bg=w.CARD)
        grid.pack(fill="both", expand=True)
        grid.columnconfigure(0, weight=1, uniform="live")
        grid.columnconfigure(1, weight=1, uniform="live")
        grid.columnconfigure(2, weight=1, uniform="live")
        self.live = {}
        specs = [("cpu", tr("ov.cpu"), w.ACCENT), ("ram", tr("ov.ram"), w.VIOLET),
                 ("disk", tr("ov.disk"), w.CYAN), ("net", tr("ov.net"), w.GREEN)]
        for i, (key, title, color) in enumerate(specs):
            cell = tk.Frame(grid, bg=w.CARD)
            cell.grid(row=i // 2, column=i % 2, sticky="nsew", padx=(0 if i % 2 == 0 else S(10), 0),
                      pady=(0, S(10)))
            # Title row
            title_lbl = w.label(cell, title, 9, w.MUTED)
            title_lbl.pack(fill="x", anchor="w")
            # Value row
            value = w.label(cell, "—", 11, bold=True, anchor="e")
            value.pack(fill="x", anchor="e")
            spark = w.Sparkline(cell, 52, color, 100 if key in ("cpu", "ram") else None)
            spark.pack(fill="x", pady=(S(4), 0))
            self.live[key] = (value, spark)

    def _build_gpu(self):
        c = self.gpu_card.content
        row = tk.Frame(c, bg=w.CARD)
        row.pack(fill="x")
        self.gpu_stats = {}
        for key, title in (("temp", "ov.g_temp"), ("util", "ov.g_util"), ("mem", "ov.g_mem"),
                           ("clock", "ov.g_clock"), ("fan", "ov.g_fan")):
            cell = tk.Frame(row, bg=w.CARD)
            cell.pack(side="left", fill="x", expand=True)
            w.label(cell, tr(title).upper(), 7, w.FAINT, bold=True).pack(anchor="w")
            value = w.label(cell, "—", 14, bold=True)
            value.pack(anchor="w")
            self.gpu_stats[key] = value
        self.gpu_spark = w.Sparkline(c, 46, w.GREEN, 100)
        self.gpu_spark.pack(fill="x", pady=(S(10), 0))
        self.gpu_name = None

    # ---------------------------------------------------------------- живі дані

    TICK_INTERVAL = 2500  # мс між оновленнями живих метрик

    def _alive(self):
        """Чи сторінка ще жива — щоб фонові відповіді не падали на руїнах."""
        if self._destroyed:
            return False
        try:
            return bool(self.winfo_exists())
        except tk.TclError:
            return False

    def on_tick(self):
        """Викликається App кожен тік (~1 с) коли вкладка активна."""
        if not self._alive():
            return
        m = self.app.monitor
        cpu, ram = m.last(m.cpu), m.last(m.ram)
        self.live["cpu"][0].configure(text=f"{cpu:.0f}%")
        self.live["cpu"][1].set(m.cpu)
        mem = getattr(m, "mem", None)
        self.live["ram"][0].configure(text=f"{ram:.0f}%" + (f" · {human(mem.used)}" if mem else ""))
        self.live["ram"][1].set(m.ram)
        self.live["disk"][0].configure(text=speed(m.last(m.disk)))
        self.live["disk"][1].set(m.disk, max(max(m.disk, default=0), 1024 ** 2))
        self.live["net"][0].configure(text=f"↓ {speed(m.last(m.net_down))}  ↑ {speed(m.last(m.net_up))}")
        self.live["net"][1].set(m.net_down, max(max(m.net_down, default=0), 64 * 1024))
        self.live_dot.set(tr("ov.live_dot"), "ok" if len(m.cpu) % 2 else "cyan")
        self._update_gpu()
        self._tick_counter = (self._tick_counter + 1) % (self.TICK_INTERVAL // 1000)
        if self._tick_counter == 0:
            self._refresh_health_async()

    def _update_gpu(self):
        m = self.app.monitor
        g = m.gpu
        if m.gpu_available is False or not g:
            if m.gpu_available is False and self.gpu_card.winfo_ismapped():
                self.gpu_card.pack_forget()
            return
        if not self.gpu_card.winfo_ismapped():
            self.gpu_card.pack(fill="x", pady=(0, S(16)), before=self.gpu_anchor)
            self.gpu_card.subtitle.configure(text=tr("ov.gpu_driver", name=g["name"], driver=g["driver"]))
        fmt = lambda v, unit: "—" if v is None else f"{v:.0f}{unit}"  # noqa: E731
        temp = g["temp"]
        self.gpu_stats["temp"].configure(text=fmt(temp, "°C"),
                                         fg=w.ERR_FG if temp and temp >= 83 else w.WARN_FG if temp and temp >= 75
                                         else w.TEXT)
        self.gpu_stats["util"].configure(text=fmt(g["util"], "%"))
        if g["mem_used"] is not None and g["mem_total"]:
            self.gpu_stats["mem"].configure(
                text=f"{g['mem_used'] / 1024:.1f}/{g['mem_total'] / 1024:.0f} {tr('unit.gb')}")
        self.gpu_stats["clock"].configure(text=fmt(g["clock"], " " + tr("unit.mhz")))
        self.gpu_stats["fan"].configure(text=fmt(g["fan"], "%"))
        self.gpu_spark.set(m.gpu_util)

    def _refresh_health_async(self):
        """Асинхронне оновлення індексу здоров'я і рекомендацій (раз на TICK_INTERVAL)."""
        if not self._alive():
            return
        self.app.bg(self._collect, self._render_health_only)

    def _render_health_only(self, data):
        """Оновлює лише індекс здоров'я, рекомендації та диск-картки — без перебудови всього."""
        if not self._alive():
            return
        info, enabled, rec_total, rec_applied, extra = data
        self.info = info

        total = shutil.disk_usage(SYSTEM_ROOT)
        value, parts = score.compute(total.free, total.total, enabled, rec_applied, rec_total, info.uptime,
                                     info.ram_used_pct, self.app.junk_bytes)
        text, grad = score.verdict(value)
        color = w.GRAD[grad][0]
        self.score_ring.set(value, color=color, fmt=lambda v: f"{v:.0f}", duration=700)
        self.verdict.configure(text=text, fg=color)
        weakest = min(parts, key=lambda p: p.got / p.max)
        self.verdict_sub.configure(text=tr("ov.most_points", name=weakest.name.lower())
                                   if weakest.got < weakest.max * 0.9 else tr("ov.all_ok"))

        # Оновлюємо частини здоров'я на місці
        self._update_health_parts(parts)

        # Оновлюємо диски на місці
        self._update_disks(info.drives)

        # Оновлюємо рекомендації на місці
        pending = rec_total - rec_applied
        recs = [("warn", text, page) for text, page in extra]
        recs += sysinfo.recommendations(info, enabled, pending)
        if len(recs) > 1:
            recs = [r for r in recs if r[0] != "ok"]
        self._update_recommendations(recs)

    def _update_health_parts(self, parts):
        """Оновлює рядки частин здоров'я на місці, створюючи нові лише при зміні кількості."""
        # parts_box створюється порожнім, скелетона немає — працюємо з усіма дітьми
        existing = self.parts_box.winfo_children()
        for i, p in enumerate(parts):
            if i < len(existing):
                row = existing[i]
                head = row.winfo_children()[0]
                # Оновлюємо підписи
                head.winfo_children()[0].configure(text=p.name)  # name
                head.winfo_children()[1].configure(text=f"{p.got:.0f}/{p.max}")  # score
                head.winfo_children()[2].configure(text=p.hint)  # hint
                # Оновлюємо смугу
                bar = row.winfo_children()[1]
                pct = 100 * p.got / p.max
                bar.colors = w.GRAD["green" if pct >= 85 else "brand" if pct >= 60 else "amber" if pct >= 35 else "red"]
                bar.fixed = bar.colors
                bar.set(pct, duration=650)
            else:
                # Створюємо новий рядок
                self._create_health_part_row(p, i)

        # Видаляємо зайві рядки
        for row in existing[len(parts):]:
            row.destroy()

    def _create_health_part_row(self, p, i):
        """Створює новий рядок частини здоров'я."""
        row = tk.Frame(self.parts_box, bg=w.CARD, pady=S(3))
        row.pack(fill="x")
        head = tk.Frame(row, bg=w.CARD)
        head.pack(fill="x")
        w.label(head, p.name, 9, bold=True).pack(side="left")
        w.label(head, f"{p.got:.0f}/{p.max}", 9, w.MUTED).pack(side="right")
        w.label(head, p.hint, 8, w.FAINT).pack(side="right", padx=S(8))
        bar = w.Bar(row, 5)
        bar.pack(fill="x", pady=(S(3), 0))
        pct = 100 * p.got / p.max
        bar.colors = w.GRAD["green" if pct >= 85 else "brand" if pct >= 60 else "amber" if pct >= 35 else "red"]
        bar.fixed = bar.colors
        row.after(60 + 35 * i, lambda b=bar, v=pct: b.set(v, duration=650))
        if p.page:
            w.clickable(row, lambda e, page=p.page: self.app.show(page))

    def _update_disks(self, drives):
        """Оновлює рядки дисків на місці."""
        # Спочатку прибираємо скелетон/плейсхолдери (Canvas, Skeleton), залишаємо лише Frames-рядки
        existing = [w for w in self.disks.content.winfo_children() if isinstance(w, tk.Frame)]
        for i, d in enumerate(drives):
            if i < len(existing):
                row = existing[i]
                top = row.winfo_children()[0]
                # Оновлюємо підписи
                label_text = f"{d.letter}:" + (f"  {d.label}" if d.label else "")
                top.winfo_children()[0].configure(text=label_text)  # drive letter
                # Chip (медіа) - оновлюємо або створюємо/приховуємо
                if d.media:
                    if len(top.winfo_children()) >= 2 and isinstance(top.winfo_children()[1], w.Chip):
                        top.winfo_children()[1].set(d.media)
                    else:
                        w.Chip(top, d.media, "cyan").pack(side="left", padx=S(10))
                elif len(top.winfo_children()) >= 2 and isinstance(top.winfo_children()[1], w.Chip):
                    top.winfo_children()[1].pack_forget()
                # Вільне місце
                top.winfo_children()[-1].configure(text=tr("ov.free_of", free=human(d.free), total=human(d.total)))
                # Смуга
                bar = row.winfo_children()[1]
                bar.set(d.used_pct, duration=650)
            else:
                # Створюємо новий рядок диска
                self._create_disk_row(d, i)

        # Видаляємо зайві рядки (тільки Frames)
        for row in existing[len(drives):]:
            row.destroy()

    def _create_disk_row(self, d, i):
        """Створює новий рядок диска."""
        row = tk.Frame(self.disks.content, bg=w.CARD)
        row.pack(fill="x", pady=(S(4) if i else 0, S(10)))
        top = tk.Frame(row, bg=w.CARD)
        top.pack(fill="x")
        w.label(top, f"{d.letter}:" + (f"  {d.label}" if d.label else ""), 11, bold=True).pack(side="left")
        if d.media:
            w.Chip(top, d.media, "cyan").pack(side="left", padx=S(10))
        w.label(top, tr("ov.free_of", free=human(d.free), total=human(d.total)), 9, w.MUTED).pack(side="right")
        bar = w.Bar(row, 8)
        bar.pack(fill="x", pady=(S(8), 0))
        row.after(50 * i, lambda b=bar, p=d.used_pct: b.set(p, duration=650))

    def _update_recommendations(self, recs):
        """Оновлює рекомендації на місці."""
        # Фільтруємо: залишаємо лише Frames-рядки (пропускаємо сепаратори, скелетони-Canvas)
        existing = [w for w in self.recs.content.winfo_children() if isinstance(w, tk.Frame)]
        # З них залишаємо лише рядки рекомендацій (мають дочірні віджети)
        rec_rows = [w for w in existing if w.winfo_children()]
        
        for i, (level, text, page) in enumerate(recs):
            if i < len(rec_rows):
                row = rec_rows[i]
                # Оновлюємо іконку/стиль
                tile = row.winfo_children()[0]
                icon, grad = REC_STYLE[level]
                tile.img = gfx.tile(S(30), w.G[icon], w.GRAD[grad])
                tile.configure(image=tile.img)
                # Оновлюємо текст
                text_lbl = next((c for c in row.winfo_children()
                                 if isinstance(c, tk.Label) and not isinstance(c, w.Tile)), None)
                if text_lbl is not None:
                    text_lbl.configure(text=text)
                # Оновлюємо кнопку (шукаємо за типом, а не за позицією — інакше
                # при додаванні кнопки до вже існуючого рядка індекси зсуваються)
                btn = next((c for c in row.winfo_children() if isinstance(c, w.Button)), None)
                if page:
                    if btn is None:
                        btn = w.Button(row, tr("ov.go"), lambda p=page: self.app.show(p), small=True,
                                       icon="open")
                        btn.pack(side="right", padx=(S(12), 0))
                    btn.command = lambda p=page: self.app.show(p)
                else:
                    if btn is not None:
                        btn.pack_forget()
            else:
                # Створюємо новий рядок
                self._create_recommendation_row(level, text, page, i)

        # Видаляємо зайві рядки (і сепаратори)
        # Спрощено: перебудовуємо, якщо кількість змінилася
        if len(recs) != len(rec_rows):
            for child in self.recs.content.winfo_children():
                child.destroy()
            for i, (level, text, page) in enumerate(recs):
                if i:
                    w.separator(self.recs.content, pady=S(8))
                self._create_recommendation_row(level, text, page, i)

    def _create_recommendation_row(self, level, text, page, i):
        """Створює новий рядок рекомендації."""
        if i:
            w.separator(self.recs.content, pady=S(8))
        row = tk.Frame(self.recs.content, bg=w.CARD)
        row.pack(fill="x")
        icon, grad = REC_STYLE[level]
        w.Tile(row, icon, grad, 30).pack(side="left", padx=(0, S(12)))
        if page:
            w.Button(row, tr("ov.go"), lambda p=page: self.app.show(p), small=True,
                     icon="open").pack(side="right", padx=(S(12), 0))
        w.label(row, text, 10, wrap=True).pack(side="left", fill="x", expand=True)

    # ---------------------------------------------------------------- таймер

    def _start_tick_loop(self):
        """Запускає внутрішній цикл оновлення (раз на TICK_INTERVAL)."""
        if self._destroyed:
            return
        if self._tick_after is not None:
            try:
                self.after_cancel(self._tick_after)
            except (tk.TclError, ValueError):
                pass
        self._tick_after = self.after(self.TICK_INTERVAL, self._tick_loop)

    def _tick_loop(self):
        """Внутрішній цикл: оновлює live-метрики і планує наступний виклик."""
        if self._destroyed:
            return
        if not self._alive():
            return
        self.on_tick()
        if not self._destroyed:
            self._tick_after = self.after(self.TICK_INTERVAL, self._tick_loop)

    # ---------------------------------------------------------------- життєвий цикл вкладки

    def on_show(self):
        """Викликається при переході на цю вкладку — миттєве оновлення + запуск таймера."""
        if not self.loaded:
            self.refresh()
        else:
            self._refresh_health_async()  # миттєве оновлення здоров'я при поверненні
        self._tick_counter = 0
        self._start_tick_loop()

    def on_hide(self):
        """Викликається при уході з вкладки — зупиняє таймер."""
        if self._tick_after is not None:
            try:
                self.after_cancel(self._tick_after)
            except (tk.TclError, ValueError):
                pass
            self._tick_after = None

    def destroy(self):
        """Зупиняє таймер і позначає сторінку як знищену."""
        self._destroyed = True
        # Скасовуємо всі заплановані колбеки (tick loop, health refresh)
        if self._tick_after is not None:
            try:
                self.after_cancel(self._tick_after)
            except (tk.TclError, ValueError):
                pass
            self._tick_after = None
        # Скасовуємо будь-які застрілі bg-завдання для цієї сторінки
        # (або вони завершаться і викличуть _render_health_only на мертвій сторінці,
        # де _alive() поверне False)
        super().destroy()

    def refresh(self):
        self.loaded = True
        self._extra_cache = None  # явне оновлення користувачем — скидаємо кеш
        self.spinner.start()
        self.app.bg(self._collect, self._render)

    def _collect(self):
        reg, ctx = self.app.reg, self.app.ctx
        info = sysinfo.collect(reg)
        items = startup.list_items(reg, with_details=False)
        enabled = sum(1 for i in items if i.enabled)
        recommended = [t for t in TWEAKS if t.is_recommended(ctx) and t.available(ctx)[0]]
        applied_rec = sum(1 for t in recommended if t.is_applied(ctx))

        now = time.time()
        extra_cache = getattr(self, "_extra_cache", None)
        extra_time = getattr(self, "_extra_time", 0)
        if extra_cache is not None and (now - extra_time) < 90:
            extra = list(extra_cache)
        else:
            # Адаптери мережі та перевірка безпеки — два незалежні виклики PowerShell
            # (2,2 с і 1,0 с); виконшуємо їх паралельно. Порядок попереджень
            # і склад даних лишаються такими самими.
            nics, checks = run_parallel([network.adapters, security.check], fallbacks=[[], None])
            extra = [(tip, "network") for tip in network.link_warnings(nics)]
            if systools.reboot_pending(reg):
                extra.append((tr("ov.warn_reboot"), None))
            for c in checks or []:
                if c.severe:
                    extra.append((tr("ov.warn_security", title=c.title, text=c.text), None))
            if systools.windows_old_exists():
                extra.append((tr("ov.warn_old_windows"), None))
            self._extra_cache = list(extra)
            self._extra_time = now

        return info, enabled, len(recommended), applied_rec, extra

    def _render(self, data):
        info, enabled, rec_total, rec_applied, extra = data
        self.info = info
        self.spinner.stop()

        total = shutil.disk_usage(SYSTEM_ROOT)
        value, parts = score.compute(total.free, total.total, enabled, rec_applied, rec_total, info.uptime,
                                     info.ram_used_pct, self.app.junk_bytes)
        text, grad = score.verdict(value)
        color = w.GRAD[grad][0]
        self.score_ring.set(value, color=color, fmt=lambda v: f"{v:.0f}", duration=700)
        self.verdict.configure(text=text, fg=color)
        weakest = min(parts, key=lambda p: p.got / p.max)
        self.verdict_sub.configure(text=tr("ov.most_points", name=weakest.name.lower())
                                   if weakest.got < weakest.max * 0.9 else tr("ov.all_ok"))

        self._update_health_parts(parts)

        c = self.cards
        name = info.windows.split(" (")[0]
        c["windows"].set(name, info.windows[len(name):].strip(" ()"))
        c["cpu"].set(info.cpu, f"{info.cores} {plural(info.cores, 'потік', 'потоки', 'потоків')}")
        c["gpu"].set(info.gpus[0] if info.gpus else tr("ov.unknown"),
                      "\n".join(info.gpus[1:]) or tr("ov.gpu_none"))
        c["ram"].set(human(info.ram_total), tr("ov.ram_used", pct=info.ram_used_pct))
        c["uptime"].set(duration(info.uptime), tr("ov.uptime_hint"))
        c["power"].set(info.power_plan or tr("ov.unknown"), tr("ov.power_hint"))

        self._update_disks(info.drives)

        pending = rec_total - rec_applied
        recs = [("warn", text, page) for text, page in extra]
        recs += sysinfo.recommendations(info, enabled, pending)
        if len(recs) > 1:
            recs = [r for r in recs if r[0] != "ok"]
        self._update_recommendations(recs)


class InfoCard(w.Card):
    """Картка «іконка — заголовок — значення — підпис»."""

    def __init__(self, parent, title, icon, grad):
        super().__init__(parent, pad=16)
        top = tk.Frame(self.body, bg=w.CARD)
        top.pack(fill="x")
        w.Tile(top, icon, grad, 30).pack(side="left", padx=(0, S(10)))
        w.label(top, title.upper(), 8, w.FAINT, bold=True).pack(side="left")
        self.value = w.label(self.body, "…", 12, bold=True, wrap=True)
        self.value.pack(fill="x", pady=(S(10), 0))
        self.sub = w.label(self.body, "", 9, w.MUTED, wrap=True)
        self.sub.pack(fill="x")

    def set(self, value, sub=""):
        self.value.configure(text=value)
        self.sub.configure(text=sub)
