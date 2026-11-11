"""Бенчмарк Opti — вимірює реальні сценарії роботи програми.

Запуск:
    python bench.py            # усі сценарії, 3 прогони, медіана
    python bench.py --runs 5   # більше прогонів
    python bench.py --only startup,collect

Сценарії:
    startup    — запуск вікна (App.__init__) і попередній рендер усіх сторінок
    collect    — періодичне оновлення «Огляду» (раз на ~2 с, поки вкладка відкрита)
    first      — перше завантаження «Огляду» (система + мережа + безпека)
    first_seq  — те саме, але мережа та безпека послідовно: еталон для порівняння
    tweaks     — обчислення стану всіх оптимізацій (сторінка «Оптимізація»)
    scan       — сканування сміття (сторінка «Очищення»)
    system     — сторінка «Система» (ліцензія, безпека, диски, точки відновлення)
    system_seq — те саме, але послідовно: еталон для порівняння
    apps       — сторінка «Програми» (виявлення встановлених програм)
    selftest   — повний «--selftest» у режимі лише для читання

Час медіана з кількох прогонів; пам'ять — пік tracemalloc.
"""

import argparse
import gc
import io
import json
import os
import statistics
import sys
import time
import tracemalloc

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

ROOT = os.path.dirname(os.path.abspath(__file__))


# ---------------------------------------------------------------- сценарії

def scen_startup():
    """Запуск вікна + попередній рендер усіх сторінок (те, що бачить користувач на старті)."""
    from opti.ui.app import App

    app = App("overview", hidden=True)
    try:
        app._prewarm_pages()
        app.root.update_idletasks()
    finally:
        app.quit()
    gc.collect()


def scen_collect():
    """Періодичне оновлення «Огляду»: те саме, що робиться кожні ~2 с у відкритій вкладці."""
    from opti import startup, sysinfo, tweaks
    from opti.backup import MemoryBackup
    from opti.registry import Registry

    reg = Registry()
    ctx = tweaks.Context(reg, MemoryBackup())

    def collect():
        info = sysinfo.collect(reg)
        items = startup.list_items(reg, with_details=False)
        enabled = sum(1 for i in items if i.enabled)
        recommended = [t for t in tweaks.TWEAKS if t.is_recommended(ctx) and t.available(ctx)[0]]
        applied = sum(1 for t in recommended if t.is_applied(ctx))
        return info, enabled, len(recommended), applied

    collect()  # прогрів: перший вимір містить ініціалізацію
    collect()


def scen_first():
    """Перше завантаження «Огляду»: система + мережа + безпека (усі три — незалежні)."""
    from opti import network, security, startup, sysinfo, tweaks
    from opti.backup import MemoryBackup
    from opti.registry import Registry
    from opti.workers import run_parallel

    reg = Registry()
    ctx = tweaks.Context(reg, MemoryBackup())

    def collect():
        info = sysinfo.collect(reg)
        items = startup.list_items(reg, with_details=False)
        enabled = sum(1 for i in items if i.enabled)
        recommended = [t for t in tweaks.TWEAKS if t.is_recommended(ctx) and t.available(ctx)[0]]
        applied = sum(1 for t in recommended if t.is_applied(ctx))
        # Мережа та безпека — два незалежні виклики PowerShell; на сторінці «Огляд»
        # вони виконуються паралельно (див. page_overview._collect).
        nics, checks = run_parallel([network.adapters, security.check], fallbacks=[[], None])
        extra = [(tip, "network") for tip in network.link_warnings(nics)]
        for c in checks or []:
            pass
        return info, enabled, len(recommended), applied, extra

    collect()


def scen_first_seq():
    """Те саме, але мережа та безпека послідовно — еталон для порівняння."""
    from opti import network, security, startup, sysinfo, tweaks
    from opti.backup import MemoryBackup
    from opti.registry import Registry

    reg = Registry()
    ctx = tweaks.Context(reg, MemoryBackup())

    def collect():
        info = sysinfo.collect(reg)
        items = startup.list_items(reg, with_details=False)
        enabled = sum(1 for i in items if i.enabled)
        recommended = [t for t in tweaks.TWEAKS if t.is_recommended(ctx) and t.available(ctx)[0]]
        applied = sum(1 for t in recommended if t.is_applied(ctx))
        extra = [(tip, "network") for tip in network.link_warnings(network.adapters())]
        for c in security.check() or []:
            pass
        return info, enabled, len(recommended), applied, extra

    collect()


def scen_tweaks():
    """Стан усіх оптимізацій: що застосовано, що доступно, що рекомендовано."""
    from opti import tweaks
    from opti.backup import MemoryBackup
    from opti.registry import Registry

    reg = Registry()
    ctx = tweaks.Context(reg, MemoryBackup())

    def states():
        return [(t.is_applied(ctx), t.available(ctx), t.description(ctx), t.is_recommended(ctx))
                for t in tweaks.TWEAKS]

    states()


def scen_scan():
    """Сканування сміття за категоріями, які ввімкнені за замовчуванням."""
    from opti import cleaner

    cats = [c for c in cleaner.CATEGORIES if c.default]
    for cat in cats:
        cleaner.scan(cat)


def scen_selftest():
    """Те саме, що робить «python opti.py --selftest»: збір усього, що показує програма."""
    from opti import startup, sysinfo, tweaks
    from opti.backup import MemoryBackup
    from opti.registry import Registry

    reg = Registry()
    info = sysinfo.collect(reg)
    items = startup.list_items(reg)
    ctx = tweaks.Context(reg, MemoryBackup())
    for t in tweaks.TWEAKS:
        t.available(ctx)
        t.is_applied(ctx)
        t.is_recommended(ctx)
    sysinfo.recommendations(info, sum(i.enabled for i in items), 0)


def scen_system():
    """Сторінка «Система»: ліцензія, безпека, диски, час завантаження, точки відновлення.

    Вимірюється справжній шлях сторінки (SystemPage.refresh -> work()), а не
    окрема копія логіки, щоб бенчмарк показував те, що бачить користувач.
    """
    import tkinter as tk
    from unittest.mock import MagicMock

    from opti.ui import page_system

    app = MagicMock()
    app.admin = True
    app.reg = None
    from opti.registry import Registry
    app.reg = Registry()
    page = page_system.SystemPage.__new__(page_system.SystemPage)
    page.app = app
    page.loaded = False
    page.spinner = MagicMock()
    captured = []
    app.bg = lambda work, done: captured.append(work)
    page.refresh()
    work = captured[0]
    work()


def scen_system_sequential():
    """Та сама робота, але послідовно — еталон для порівняння."""
    from opti import drivers, licensing, security, systools
    from opti.registry import Registry

    reg = Registry()

    def work():
        return (licensing.status(), systools.disks_health(), systools.boot_times(),
                systools.restore_points(), systools.reboot_pending(reg),
                drivers.scan(), security.check())

    work()


def scen_apps():
    """Сторінка «Програми»: виявлення встановлених програм і вбудованих застосунків."""
    from opti import appx, apps
    from opti.registry import Registry

    reg = Registry()
    apps.installed(reg)
    appx.installed()


SCENARIOS = {
    "startup": scen_startup,
    "collect": scen_collect,
    "first": scen_first,
    "first_seq": scen_first_seq,
    "tweaks": scen_tweaks,
    "scan": scen_scan,
    "system": scen_system,
    "system_seq": scen_system_sequential,
    "apps": scen_apps,
    "selftest": scen_selftest,
}


# ---------------------------------------------------------------- вимірювання

def measure(fn, runs):
    """Повертає (медіана_часу, мінімум, пік_пам'яті_КБ).

    Час міряється БЕЗ tracemalloc: трасер сам додає десятки відсотків до часу,
    тож сумішувати його з таймінгом не можна. Пам'ять — окремий прогін.
    """
    times = []
    for _ in range(runs):
        gc.collect()
        t0 = time.perf_counter()
        fn()
        times.append(time.perf_counter() - t0)
    times.sort()

    gc.collect()
    tracemalloc.start()
    fn()
    _, peak = tracemalloc.get_traced_memory()
    tracemalloc.stop()
    return statistics.median(times), times[0], peak / 1024


def main():
    ap = argparse.ArgumentParser(description="Бенчмарк Opti")
    ap.add_argument("--runs", type=int, default=3, help="кількість прогонів кожного сценарію")
    ap.add_argument("--only", default="", help="через кому: startup,collect,first,tweaks,scan,selftest")
    ap.add_argument("--json", default="", help="файл для машинного читання результатів")
    args = ap.parse_args()

    names = [n.strip() for n in args.only.split(",") if n.strip()] or list(SCENARIOS)
    unknown = [n for n in names if n not in SCENARIOS]
    if unknown:
        print("Невідомі сценарії:", ", ".join(unknown))
        print("Доступні:", ", ".join(SCENARIOS))
        return 2

    results = {}
    print("%-10s %10s %10s %12s" % ("сценарій", "медіана", "мінімум", "пам'ять КБ"))
    print("-" * 46)
    for name in names:
        med, best, peak = measure(SCENARIOS[name], args.runs)
        results[name] = {"median": med, "min": best, "peak_kb": peak}
        print("%-10s %9.3f s %9.3f s %12.0f" % (name, med, best, peak))

    if args.json:
        with open(args.json, "w", encoding="utf-8") as f:
            json.dump(results, f, ensure_ascii=False, indent=2)
    return 0


if __name__ == "__main__":
    sys.exit(main())
