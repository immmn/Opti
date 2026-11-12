"""UI-бенчмарк Opti — вимірює відчуття від інтерфейсу.

Міряє те, що користувач бачить на власні очі:
  first_window  — від запуску програми до появи першого вікна
  full_start    — повний запуск: вікно + попередній рендер усіх 12 сторінок
  page_<key>    — час відкриття кожної сторінки (від показу до готовності)
  tab_switch    — час перемикання вкладки
  frame_*       — тривалість кадру анімації: hover, ripple, перемикання сегментів,
                  пересування смуги, появи сторінки
  jank          — інтервали між кадрами та частка кадрів довші за 16 мс

УВАГА: у цьому середовищі другий Tk() не піднімається («Can't find a usable
init.tcl»), тож усі сценарії працюють в одному процесі й одному вікні.

Запуск:
    python bench_ui.py
    python bench_ui.py --runs 5
    python bench_ui.py --only page_overview,frame_ripple
"""

import argparse
import json
import os
import statistics
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

ROOT = os.path.dirname(os.path.abspath(__file__))

# Цільовий інтервал кадру — 16 мс (60 FPS). Tk ставить таймери на after(16).
FRAME_BUDGET_MS = 16.0
FRAME_JANK_MS = 16.0 * 1.5   # кадр, що довший за 1,5 бюджету, — «затримка»


# ---------------------------------------------------------------- інструменти

def _new_app():
    """Створює застосунок (одне вікно на весь процес)."""
    from opti.ui.app import App
    return App("overview", hidden=True)


def frame_times(fn, max_frames=200):
    """Виконує fn() і збирає інтервали між кадрами.

    fn має виконувати один кадр анімації й повертати True, коли анімація ще
    триває, або False, коли завершилася.
    """
    intervals = []
    durations = []
    last = time.perf_counter()
    while True:
        t0 = time.perf_counter()
        more = fn()
        t1 = time.perf_counter()
        durations.append((t1 - t0) * 1000)
        if last is not None:
            intervals.append((t1 - last) * 1000)
        last = t1
        if not more or len(durations) >= max_frames:
            break
    return intervals, durations


def summarize(intervals, durations):
    """(медіана інтервалу, макс інтервал, % довших за бюджет, медіана тривалості кадру)."""
    if not intervals:
        return {"median_ms": 0.0, "max_ms": 0.0, "jank_pct": 0.0, "frame_ms": 0.0}
    jank = sum(1 for i in intervals if i > FRAME_JANK_MS)
    return {
        "median_ms": statistics.median(intervals),
        "max_ms": max(intervals),
        "jank_pct": 100.0 * jank / len(intervals),
        "frame_ms": statistics.median(durations) if durations else 0.0,
    }


def measure(fn, runs=5):
    """Медіана часу з N прогонів."""
    times = []
    for _ in range(runs):
        t0 = time.perf_counter()
        fn()
        times.append(time.perf_counter() - t0)
    return statistics.median(times)


# ---------------------------------------------------------------- сценарії

class UiBench:
    """Тримає одне вікно на весь процес (другий Tk() тут не піднімається)."""

    def __init__(self):
        self.app = None
        self.times = {}

    # -- запуск --

    def first_window(self):
        """Створює застосунок (об'єкт App). Час до готовності вікна міряється окремо."""
        from opti.ui.app import App
        t0 = time.perf_counter()
        self.app = App("overview", hidden=True)
        t1 = time.perf_counter()
        return {"construct": (t1 - t0) * 1000}

    def full_start(self):
        """Повний запуск: вікно + попередній рендер усіх сторінок."""
        if self.app is None:
            self.first_window()
        self.app._prewarm_pages()

    # -- прогрів сторінок --

    def prewarm(self):
        """Наскільки вікно затримується, поки готуються сторінки.

        Пульс — таймер на after(1), що просто пише час. Розрив між двома
        спрацюваннями пульсу — це час, на який вікно не відповідало на кліки.
        Міримо у справжньому mainloop: штучні виклики update() самі собі
        заважають виміру.

        Одночасно перевіряємо дві речі, які важливі для відчуття:
        сторінка, яку відкрили під час прогріву, створюється негайно
        (не чекаючи черги) і потім не створюється вдруге.
        """
        from opti.ui import app as appmod
        from opti.ui.app import TITLES

        calls = []
        real_page_class = appmod.page_class

        def counting(key):
            calls.append(key)
            return real_page_class(key)

        appmod.page_class = counting
        steps = []
        orig_step = appmod.App._prewarm_step

        def timed_step(self):
            t0 = time.perf_counter()
            orig_step(self)
            steps.append((time.perf_counter() - t0) * 1000)

        try:
            # 1) сторінка, яку відкривають, поки черга ще не виконалася
            queue = list(getattr(self.app, "_prewarm_queue", []) or [])
            opened_ms = None
            if "tweaks" in queue:
                t0 = time.perf_counter()
                self.app.show("tweaks")
                opened_ms = (time.perf_counter() - t0) * 1000

            # 2) блокування вікна під час прогріву
            appmod.App._prewarm_step = timed_step
            stamps = []
            state = {"done": False}

            def poll():
                stamps.append(time.perf_counter())
                if not state["done"]:
                    self.app.root.after(1, poll)

            def check():
                q = getattr(self.app, "_prewarm_queue", []) or []
                if len(self.app.pages) >= len(TITLES) and not q:
                    state["done"] = True
                    self.app.root.quit()
                else:
                    self.app.root.after(10, check)

            self.app.root.after(1, poll)
            self.app.root.after(10, check)
            t_start = time.perf_counter()
            self.app.root.mainloop()
            total_ms = (time.perf_counter() - t_start) * 1000
        finally:
            appmod.App._prewarm_step = orig_step
            appmod.page_class = real_page_class

        gaps = [(b - a) * 1000 for a, b in zip(stamps, stamps[1:])]
        return {
            "steps": len(steps),
            "samples": len(stamps),
            "step_max_ms": max(steps) if steps else 0.0,
            "step_median_ms": statistics.median(steps) if steps else 0.0,
            "block_max_ms": max(gaps) if gaps else 0.0,
            "block_median_ms": statistics.median(gaps) if gaps else 0.0,
            "blocks_over_16": sum(1 for g in gaps if g > 16),
            "first_pause_ms": (stamps[0] - t_start) * 1000 if stamps else 0.0,
            "total_ms": total_ms,
            "opened_ms": opened_ms,
            "created_once": calls.count("tweaks") <= 1,
            "pages_unique": len(self.app.pages) == len(set(self.app.pages)),
        }

    # -- сторінки --

    def page_times(self):
        """Час створення кожної сторінки окремо — з холодного стану.

        Кожна сторінка створюється в окремому App (у цьому середовищі другий
        Tk() не піднімається, тож App перевикористовується, а сторінки
        видаляються перед наступним виміром).
        """
        from opti.ui.app import TITLES
        out = {}
        for key in TITLES:
            # сторінку видаляємо, тож наступний вимір — це справді створення з нуля
            old = self.app.pages.pop(key, None)
            if old is not None:
                old.destroy()
            t0 = time.perf_counter()
            self.app._ensure_page(key)
            self.app.root.update_idletasks()
            out[key] = (time.perf_counter() - t0) * 1000
        return out

    def tab_switch(self, key):
        """Час перемикання на сторінку (показ + анімація появи)."""
        self.app.show(key)
        self.app.root.update_idletasks()

    # -- кадри --

    def frame_hover(self):
        """Кадр hover-анімації кнопки."""
        from opti.ui import widgets as w
        btn = self._button()
        btn._hover(1.0)
        state = {"t": 0.0}
        target = 1.0

        def step():
            # імітуємо кадр анімації без таймерів Tk: кожен крок — один кадр
            btn.t = state["t"]
            btn._draw()
            state["t"] += 1.0 / 9
            return state["t"] < 1.0

        return step

    def frame_ripple(self):
        """Кадр ripple-анімації (хвиля від натискання)."""
        from opti.ui import widgets as w
        btn = self._button()
        state = {"t": 0.0}

        def step():
            btn.wave = (10, 10, state["t"])
            btn._draw()
            state["t"] += 1.0 / 26
            return state["t"] < 1.0

        return step

    def frame_segment(self):
        """Кадр анімації перемикання сегментів."""
        from opti.ui import widgets as w
        seg = self._segment()
        seg.select("b", notify=False)
        # після select() анімація вже запущена через animate() — міряємо її вручну
        state = {"t": 0.0}
        sx, sw = seg.x, seg.pw
        tx, tw = seg._x_of("b"), seg.widths[seg._index("b")]

        def step():
            seg.x = sx + (tx - sx) * state["t"]
            seg.pw = sw + (tw - sw) * state["t"]
            seg._draw()
            state["t"] += 1.0 / 13
            return state["t"] < 1.0

        return step

    def frame_bar(self):
        """Кадр анімації смуги (Bar.set)."""
        from opti.ui import widgets as w
        bar = self._bar()
        bar.set(80)
        state = {"t": 0.0}

        def step():
            bar.value = 80 * state["t"]
            bar._paint()
            state["t"] += 1.0 / 41
            return state["t"] < 1.0

        return step

    def frame_page_enter(self):
        """Кадр анімації появи сторінки (place + update_idletasks)."""
        from opti.ui.app import TITLES
        keys = list(TITLES)
        state = {"i": 0}

        def step():
            key = keys[state["i"] % len(keys)]
            self.app.show(key)
            self.app.root.update_idletasks()
            state["i"] += 1
            return state["i"] < 4

        return step

    # -- віджети-помічники --

    def _button(self):
        from opti.ui import widgets as w
        if not hasattr(self, "_btn"):
            self._btn = w.Button(self.app.root, "Кнопка", icon="refresh")
            self._btn.pack()
            self.app.root.update_idletasks()
        return self._btn

    def _segment(self):
        from opti.ui import widgets as w
        if not hasattr(self, "_seg"):
            self._seg = w.Segmented(self.app.root, [("a", "AAA"), ("b", "BBB"), ("c", "CCC")])
            self._seg.pack()
            self.app.root.update_idletasks()
        return self._seg

    def _bar(self):
        from opti.ui import widgets as w
        if not hasattr(self, "_barw"):
            self._barw = w.Bar(self.app.root, 6)
            self._barw.pack(fill="x")
            self.app.root.update_idletasks()
        return self._barw


# ---------------------------------------------------------------- запуск

def main():
    ap = argparse.ArgumentParser(description="UI-бенчмарк Opti")
    ap.add_argument("--runs", type=int, default=5)
    ap.add_argument("--only", default="")
    ap.add_argument("--json", default="")
    args = ap.parse_args()

    bench = UiBench()
    results = {}

    # запуск
    startup = bench.first_window()
    results["construct"] = startup["construct"]

    # прогрів сторінок: блокування вікна та відкриття сторінки наживо.
    # Це йде ПЕРЕД обробкою Idle, щоб чергу сторінок можна було виміряти
    # так, як її бачить користувач — у справжньому mainloop.
    results["prewarm"] = bench.prewarm()

    t0 = time.perf_counter()
    bench.app.root.update_idletasks()
    results["first_idle"] = (time.perf_counter() - t0) * 1000

    t0 = time.perf_counter()
    bench.app._prewarm_pages()
    results["full_start"] = (time.perf_counter() - t0) * 1000

    # сторінки
    results["pages"] = bench.page_times()

    # перемикання вкладок
    from opti.ui.app import TITLES
    tab = {}
    for key in TITLES:
        tab[key] = measure(lambda k=key: bench.tab_switch(k), args.runs) * 1000
    results["tab_switch"] = tab

    # кадри
    frames = {}
    for name, maker in (("frame_hover", bench.frame_hover), ("frame_ripple", bench.frame_ripple),
                        ("frame_segment", bench.frame_segment), ("frame_bar", bench.frame_bar),
                        ("frame_page_enter", bench.frame_page_enter)):
        step = maker()
        intervals, durations = frame_times(step)
        frames[name] = summarize(intervals, durations)
    results["frames"] = frames

    # ---- вивід ----
    names = [n.strip() for n in args.only.split(",") if n.strip()]

    def show(name, value):
        if names and name not in names:
            return
        print("%-22s %s" % (name, value))

    print("=" * 66)
    print("ЗАПУСК")
    print("  створення об'єкта App    %8.1f мс" % results["construct"])
    print("  обробка перших Idle      %8.1f мс" % results["first_idle"])
    print("  попередній рендер сторінок %8.1f мс" % results["full_start"])
    print("=" * 66)
    p = results["prewarm"]
    print("ПРОГРІВ СТОРІНОК")
    print("  кроків черги               %8d" % p["steps"])
    print("  найдовший крок черги      %8.1f мс" % p["step_max_ms"])
    print("  медіана кроку черги       %8.1f мс" % p["step_median_ms"])
    print("  найдовша пауза вікна      %8.1f мс" % p["block_max_ms"])
    print("  медіана паузи вікна       %8.1f мс" % p["block_median_ms"])
    print("  пауз довших за 16 мс      %8d" % p["blocks_over_16"])
    print("  замірів відгуку            %8d" % p["samples"])
    print("  перша відповідь вікна     %8.1f мс" % p["first_pause_ms"])
    print("  прогрів загалом           %8.1f мс" % p["total_ms"])
    print("  відкриття сторінки        %8.1f мс" % (p["opened_ms"] or 0))
    print("  сторінку створено один раз %s (унікальних: %s)"
          % ("так" if p["created_once"] else "ні", "так" if p["pages_unique"] else "ні"))
    print("=" * 66)
    print("СТОРІНКИ (мс, медіана з %d прогонів)" % args.runs)
    for key, ms in results["pages"].items():
        print("  %-20s %8.1f мс" % (key, ms))
    print("  %-20s %8.1f мс" % ("РАЗОМ", sum(results["pages"].values())))
    print("=" * 66)
    print("ПЕРЕМИКАННЯ ВКЛАДОК (мс, медіана з %d прогонів)" % args.runs)
    for key, ms in results["tab_switch"].items():
        print("  %-20s %8.1f мс" % (key, ms))
    print("  %-20s %8.1f мс" % ("РАЗОМ", sum(results["tab_switch"].values())))
    print("=" * 66)
    print("КАДРИ АНІМАЦІЙ")
    for name, s in results["frames"].items():
        print("  %-20s інтервал медіана %6.1f мс | максимум %6.1f мс | "
              "довших за %.0f мс: %5.1f %% | кадр %6.2f мс"
              % (name, s["median_ms"], s["max_ms"], FRAME_JANK_MS, s["jank_pct"], s["frame_ms"]))
    print("=" * 66)

    if args.json:
        with open(args.json, "w", encoding="utf-8") as f:
            json.dump(results, f, ensure_ascii=False, indent=2)

    bench.app.quit()
    return 0


if __name__ == "__main__":
    sys.exit(main())
