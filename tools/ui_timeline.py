"""Що бачить користувач: паузи відгуку після заставки та стабільність макета.

Інструмент вимірює не загальний час, а те, що видно очима:

  startup  — після зникнення заставки (у сирці це момент появи головного
              вікна): як довго вікно не відповідало на кліки і скільки
              кадрів вийшло довшими за 16 мс;
  switch   — під час перемикання вкладок: скільки разів перерахувалася
              геометрія (<Configure>) і скільки часу тривало, поки макет
              не перестав змінюватися, тобто чи «проявляється» сторінка
              шматками.

Пульс — таймер на after(1): розрив між двома спрацюваннями і є час, на
який вікно не відповідало. Штучні виклики update() не використовуються —
вони вичерпують чергу й ховали б саме той ефект, який міряємо.

Запуск:
    python tools/ui_timeline.py startup [--seconds 4] [--shots DIR]
    python tools/ui_timeline.py switch  [--json FILE] [--shots DIR]
    python tools/ui_timeline.py all

Один процес — одне вікно: у цьому середовищі другий Tk() не піднімається.
"""

import argparse
import json
import os
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
if ROOT not in sys.path:
    sys.path.insert(0, ROOT)

FRAME_BUDGET_MS = 16.0
JANK_MS = 16.0


# ---------------------------------------------------------------- інструменти

class Pulse:
    """Таймер на after(1), що фіксує час кожного спрацювання."""

    def __init__(self, root):
        self.root = root
        self.stamps = []
        self._alive = True

    def start(self):
        self.root.after(1, self._tick)

    def _tick(self):
        self.stamps.append(time.perf_counter())
        if self._alive:
            self.root.after(1, self._tick)

    def stop(self):
        self._alive = False

    def gaps(self, since=None):
        marks = self.stamps if since is None else [s for s in self.stamps if s >= since]
        return [(b - a) * 1000.0 for a, b in zip(marks, marks[1:])]


def summarize_gaps(gaps):
    """(найдовша пауза, частка довших за 16 мс, сума довгих пауз, кількість)."""
    if not gaps:
        return {"max_ms": 0.0, "over_16_pct": 0.0, "over_16_sum_ms": 0.0,
                "over_16_count": 0, "over_100_count": 0, "count": 0}
    over16 = [g for g in gaps if g > JANK_MS]
    return {
        "max_ms": max(gaps),
        "over_16_pct": 100.0 * len(over16) / len(gaps),
        "over_16_count": len(over16),
        "over_16_sum_ms": sum(over16),
        "over_100_count": sum(1 for g in gaps if g > 100),
        "count": len(gaps),
    }


def instrument_app(app):
    """Обгортає таймери програми, щоб було видно, хто саме їсть час."""
    from opti.ui import app as appmod

    calls = {}
    originals = {}

    def wrap(cls, name, label):
        orig = getattr(cls, name, None)
        if orig is None:            # у старіших версіях цього методу може не бути
            return
        originals[(cls, name)] = orig

        def patched(self, *a, **kw):
            t0 = time.perf_counter()
            try:
                return orig(self, *a, **kw)
            finally:
                calls.setdefault(label, []).append((time.perf_counter() - t0) * 1000)
        setattr(cls, name, patched)

    for name, label in (("_prewarm_step", "prewarm_step"),
                        ("_monitor_tick", "monitor_tick"),
                        ("_poll", "poll"),
                        ("_background_tick", "background_tick"),
                        ("_game_tick", "game_tick"),
                        ("_ensure_page", "create_page")):
        wrap(appmod.App, name, label)
    try:
        from opti.ui import widgets as w
        wrap(w.Skeleton, "_draw", "skeleton_draw")
        wrap(w.Skeleton, "_build_palette", "skeleton_palette")
    except Exception:
        pass
    return calls, originals


def restore_app(originals):
    for (cls, name), orig in originals.items():
        setattr(cls, name, orig)


# ---------------------------------------------------------------- старт

def measure_startup(seconds=4.0, shots_dir=None):
    """Паузи відгуку в перші секунди після появи головного вікна."""
    import psutil
    from opti.ui.app import App

    proc = psutil.Process()
    t_build = time.perf_counter()
    app = App("overview")           # вікно показується одразу, як після заставки
    construct_ms = (time.perf_counter() - t_build) * 1000.0
    calls, originals = instrument_app(app)

    pulse = Pulse(app.root)
    t0 = time.perf_counter()
    pulse.start()

    done = []

    def finish():
        done.append(True)
        app.root.quit()

    app.root.after(int(seconds * 1000), finish)
    app.root.mainloop()
    pulse.stop()

    gaps = pulse.gaps()
    res = summarize_gaps(gaps)
    res["seconds"] = seconds
    res["samples"] = len(pulse.stamps)
    # перший розрив — це перша затримка, на яку користувач наштовхнеться
    res["first_gap_ms"] = gaps[0] if gaps else 0.0
    res["construct_ms"] = construct_ms
    try:
        res["rss_peak_mb"] = proc.memory_full_info().peak_wset / 1048576.0
    except Exception:
        res["rss_peak_mb"] = proc.memory_info().rss / 1048576.0
    res["calls"] = {k: {"count": len(v), "sum_ms": sum(v), "max_ms": max(v)}
                    for k, v in calls.items() if v}
    res["worst_gaps_ms"] = sorted(gaps, reverse=True)[:10]

    if shots_dir:
        _capture_series(app, shots_dir, "startup")

    restore_app(originals)
    app.quit()
    return res


def _capture_series(app, out_dir, prefix, count=12, interval_ms=60):
    """Серія знімків вікна — видно, чи макет проявляється шматками."""
    from tools.ui_snapshot import capture_window

    os.makedirs(out_dir, exist_ok=True)
    raw = app.root.winfo_id()
    hwnd = int(raw, 16) if isinstance(raw, str) else int(raw)
    for i in range(count):
        img = capture_window(hwnd)
        if img is not None:
            img.save(os.path.join(out_dir, "%s_%02d.png" % (prefix, i)))
        time.sleep(interval_ms / 1000.0)


def measure_startup_shots(out_dir, count=14, interval_ms=40):
    """Знімки в перші секунди після появи вікна.

    Знімки робляться ВСЕРЕДИНІ циклу подій, щоб вікно встигло намалюватися
    так, як його бачить користувач. Знімок окремо (поза циклом) показує
    недопмальоване вікно — такий кадр однаковий у всіх станах і нічого не
    доводить.
    """
    from opti.ui.app import App
    from tools.ui_snapshot import capture_window

    os.makedirs(out_dir, exist_ok=True)
    app = App("overview")
    raw = app.root.winfo_id()
    hwnd = int(raw, 16) if isinstance(raw, str) else int(raw)

    state = {"n": 0}

    def grab():
        if state["n"] >= count:
            app.root.quit()
            return
        img = capture_window(hwnd)
        if img is not None:
            img.save(os.path.join(out_dir, "startup_%02d.png" % state["n"]))
        state["n"] += 1
        app.root.after(interval_ms, grab)

    app.root.after(10, grab)
    app.root.mainloop()
    app.quit()
    return {"shots": state["n"], "interval_ms": interval_ms, "dir": out_dir}


# ---------------------------------------------------------------- перемикання

def bind_configure(widget, sink, depth=0):
    """Лічильник <Configure> на віджеті та всіх його нащадках."""
    if depth > 30:
        return
    try:
        widget.bind("<Configure>", lambda e: sink.append(time.perf_counter()))
    except Exception:
        pass
    try:
        for child in widget.winfo_children():
            bind_configure(child, sink, depth + 1)
    except Exception:
        pass


def measure_switch(json_path=None, shots_dir=None, settle_ms=400, early=False):
    """Перемикання на кожну сторінку: геометрія і час стабілізації макета.

    early=True — перемикати одразу, не чекаючи кінця прогріву сторінок.
    Це той випадок, коли користувач вже бачить головний екран, а черга
    прогріву ще працює.
    """
    from opti.ui.app import App, TITLES

    app = App("overview")
    app.root.geometry("1180x820+40+40")

    if not early:
        # дочекаємось, поки черга прогріву спорожніє (типовий стан користувача)
        deadline = time.perf_counter() + 20
        while time.perf_counter() < deadline:
            app.root.update()
            time.sleep(0.005)
            queue = getattr(app, "_prewarm_queue", []) or []
            if len(app.pages) >= len(TITLES) and not queue:
                break
    app.root.update_idletasks()
    app.root.update()

    results = []
    for key in TITLES:
        created_before = key in app.pages
        sink = []
        page = app.pages.get(key)
        if page is not None:
            bind_configure(page, sink)

        t_switch = time.perf_counter()
        app.show(key)

        # чекаємо, поки макет перестане змінюватися
        last = time.perf_counter()
        while time.perf_counter() - last < settle_ms / 1000.0:
            app.root.update()
            time.sleep(0.005)
            if sink and sink[-1] > last:
                last = sink[-1]
        app.root.update_idletasks()
        app.root.update()

        t_end = time.perf_counter()
        # «хвилі» макета: пачки <Configure>, розділені паузами понад 30 мс
        waves = []
        prev = None
        for ts in sink:
            if prev is None or (ts - prev) * 1000.0 > 30.0:
                waves.append(ts)
            prev = ts
        results.append({
            "page": key,
            "created_before_switch": created_before,
            "configure_events": len(sink),
            "layout_waves": len(waves),
            "stabilize_ms": (max(sink) - t_switch) * 1000.0 if sink else 0.0,
            "total_ms": (t_end - t_switch) * 1000.0,
        })

    if shots_dir:
        _switch_shots(app, shots_dir, settle_ms)

    app.quit()
    if json_path:
        with open(json_path, "w", encoding="utf-8") as f:
            json.dump(results, f, ensure_ascii=False, indent=1)
    return results


def _switch_shots(app, out_dir, settle_ms):
    """Серія знімків під час перемикання на найважчу сторінку."""
    from tools.ui_snapshot import capture_window
    from opti.ui.app import TITLES

    os.makedirs(out_dir, exist_ok=True)
    raw = app.root.winfo_id()
    hwnd = int(raw, 16) if isinstance(raw, str) else int(raw)
    for key in TITLES:
        app.show(key)
        for i in range(6):
            img = capture_window(hwnd)
            if img is not None:
                img.save(os.path.join(out_dir, "switch_%s_%02d.png" % (key, i)))
            app.root.update()
            time.sleep(0.03)
        app.root.update_idletasks()


# ---------------------------------------------------------------- вивід

def print_startup(res):
    print("=== СТАРТ: що відбувається після появи вікна ===")
    print("  тривалість вимірю:        %6.1f с" % res["seconds"])
    print("  створення App():           %6.1f мс" % res["construct_ms"])
    print("  замірів відгуку:           %6d" % res["samples"])
    print("  перша затримка:            %6.1f мс" % res["first_gap_ms"])
    print("  НАЙДОВША ПАУЗА:           %6.1f мс" % res["max_ms"])
    print("  пауз довших за 16 мс:      %6d (%.1f %%)"
          % (res["over_16_count"], res["over_16_pct"]))
    print("  сума довгих пауз:          %6.0f мс" % res["over_16_sum_ms"])
    print("  пауз довших за 100 мс:     %6d" % res["over_100_count"])
    print("  найгірші паузи (мс):       %s"
          % ", ".join("%.0f" % g for g in res["worst_gaps_ms"][:8]))
    print("  пік RSS:                   %6.1f МБ" % res.get("rss_peak_mb", 0.0))
    print("  колбэки програми:")
    for name, info in sorted(res["calls"].items(), key=lambda kv: -kv[1]["sum_ms"]):
        print("    %-20s викликів %3d | сума %7.1f мс | найбільший %7.1f мс"
              % (name, info["count"], info["sum_ms"], info["max_ms"]))


def print_switch(rows):
    print("=== ПЕРЕМИКАННЯ ВКЛАДОК ===")
    print("  %-10s %-8s %8s %8s %10s %8s"
          % ("сторінка", "створена", "Configure", "хвиль", "стабілізація", "усього"))
    tot_cfg = tot_ms = 0
    for r in rows:
        tot_cfg += r["configure_events"]
        tot_ms += r["stabilize_ms"]
        print("  %-10s %-8s %8d %8d %9.1f мс %7.1f мс"
              % (r["page"], "так" if r["created_before_switch"] else "НІ",
                 r["configure_events"], r["layout_waves"],
                 r["stabilize_ms"], r["total_ms"]))
    print("  РАЗОМ: Configure %d, стабілізація %.0f мс" % (tot_cfg, tot_ms))


def main():
    ap = argparse.ArgumentParser(description="Хронологія того, що бачить користувач")
    ap.add_argument("mode", choices=["startup", "switch", "startup_shots", "all"])
    ap.add_argument("--seconds", type=float, default=4.0)
    ap.add_argument("--json", default="")
    ap.add_argument("--shots", default="")
    ap.add_argument("--early", action="store_true",
                    help="перемикати вкладки під час прогріву, не чекаючи його кінця")
    args = ap.parse_args()

    out = {}
    if args.mode == "startup_shots":
        res = measure_startup_shots(args.shots)
        print("знімки перших секунд: %d кадрів у %s" % (res["shots"], res["dir"]))
        return 0
    if args.mode in ("startup", "all"):
        out["startup"] = measure_startup(args.seconds, args.shots)
        print_startup(out["startup"])
    if args.mode in ("switch", "all"):
        out["switch"] = measure_switch(args.json, args.shots, early=args.early)
        print_switch(out["switch"])

    if args.json and args.mode == "all":
        with open(args.json, "w", encoding="utf-8") as f:
            json.dump(out, f, ensure_ascii=False, indent=1)
    return 0


if __name__ == "__main__":
    sys.exit(main())
