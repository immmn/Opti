"""Opti — оптимізація та очищення Windows.

    python opti.py                    — графічний інтерфейс
    python opti.py --page tweaks      — відкрити одразу потрібний розділ
                                        (overview, cleaner, startup, tweaks, tools)
    python opti.py --scan [категорії] — показати, скільки сміття можна видалити
    python opti.py --clean [категорії]— очистити (без категорій — увімкнені за замовчуванням)
    python opti.py --selftest         — перевірка на цьому ПК лише в режимі читання
    python opti.py --tray             — запуск у треї (для автозапуску з Windows)
    Opti.exe --uninstall              — видалити встановлену Opti (так її викликають «Програми» Windows)
"""

import sys


def console_scan_or_clean(mode, keys):
    from opti import cleaner
    from opti.common import SYSTEM_DRIVE, free_space, human, is_admin

    keys = keys or [c.key for c in cleaner.CATEGORIES if c.default]
    unknown = [k for k in keys if k not in cleaner.CATEGORY_BY_KEY]
    if unknown:
        print("Невідомі категорії:", ", ".join(unknown))
        print("Доступні:", ", ".join(cleaner.CATEGORY_BY_KEY))
        return 1
    if not is_admin():
        print("Увага: без прав адміністратора системні теки очистяться лише частково.\n")
    total = 0
    for key in keys:
        cat = cleaner.CATEGORY_BY_KEY[key]
        if mode == "--scan":
            size, count = cleaner.scan(cat)
            print(f"  {cat.name:<38} {human(size):>10}  ({count} файлів)")
            total += size
        else:
            freed, deleted, skipped = cleaner.clean(cat)
            print(f"  {cat.name:<38} звільнено {human(freed):>10}  (видалено {deleted}, зайнято {skipped})")
            total += freed
    print(f"\n{'Можна звільнити' if mode == '--scan' else 'Звільнено'}: {human(total)}"
          f"   Вільно на {SYSTEM_DRIVE} {human(free_space())}")
    return 0


def selftest():
    """Збирає все, що показує програма, нічого не змінюючи в системі."""
    import time

    from opti import startup, sysinfo, tweaks
    from opti.backup import MemoryBackup
    from opti.common import duration, human, is_admin
    from opti.registry import Registry

    t0 = time.time()
    reg = Registry()
    info = sysinfo.collect(reg)
    print("== Система")
    print(f"  {info.windows}\n  {info.cpu} ({info.cores} потоків)\n  GPU: {', '.join(info.gpus)}")
    print(f"  RAM {human(info.ram_total)}, зайнято {info.ram_used_pct}%, аптайм {duration(info.uptime)}")
    print(f"  Схема живлення: {info.power_plan} [{info.power_guid}]")
    for d in info.drives:
        print(f"  {d.letter}: {d.label or '-'} {d.media or '?'}  вільно {human(d.free)} з {human(d.total)}")

    items = startup.list_items(reg)
    print(f"\n== Автозапуск ({sum(i.enabled for i in items)} з {len(items)} увімкнено)")
    for i in items:
        flag = "ON " if i.enabled else "off"
        miss = "" if i.exists else "  [файл відсутній]"
        print(f"  {flag} {i.title:<28} {i.company[:28]:<28} {i.source}{miss}")

    # MemoryBackup — щоб навіть читання не створювало файлів
    ctx = tweaks.Context(reg, MemoryBackup())
    print(f"\n== Оптимізації (адмін: {is_admin()}, батарея: {ctx.battery})")
    pending = 0
    for t in tweaks.TWEAKS:
        ok, reason = t.available(ctx)
        applied = t.is_applied(ctx)
        rec = t.is_recommended(ctx)
        pending += rec and ok and not applied
        state = "ДІЄ " if applied else "  - "
        print(f"  {state} {t.name:<42} {'реком.' if rec else '':<7} {reason}")

    print("\n== Рекомендації")
    for level, text, page in sysinfo.recommendations(info, sum(i.enabled for i in items), pending):
        print(f"  [{level}] {text}" + (f"  → {page}" if page else ""))
    print(f"\nГотово за {time.time() - t0:.1f} с")
    return 0


def _remove_old_build():
    """Після оновлення поруч може лишитися Opti.old.exe (попередня версія, яка тоді ще працювала)."""
    import os
    if getattr(sys, "frozen", False):
        old = os.path.join(os.path.dirname(sys.executable), "Opti.old.exe")
        try:
            os.remove(old)
        except OSError:
            pass  # немає або ще запущений — спробуємо наступного разу


def main(argv):
    from opti.common import close_splash
    if "--tray" in argv:
        close_splash()  # запуск разом з Windows — тихо, без екрана завантаження
    if argv and sys.stdout is not None:  # у зібраному exe без консолі stdout відсутній
        try:
            sys.stdout.reconfigure(encoding="utf-8")
        except Exception:
            pass
        if argv[0] in ("--scan", "--clean"):
            close_splash()
            return console_scan_or_clean(argv[0], argv[1:])
        if argv[0] == "--selftest":
            close_splash()
            return selftest()

    from opti.ui import instance
    from opti.ui.app import App

    uninstall = "--uninstall" in argv  # так Opti запускають «Програми» Windows для видалення
    if instance.activate_existing(instance.UNINSTALL if uninstall else instance.MESSAGE):
        close_splash()
        return 0  # Opti вже запущено — показали його вікно (або попросили почати видалення)
    from opti.common import is_admin, relaunch_as_admin, splash_windows, wait_for_new_splash
    from opti.settings import Settings
    if Settings()["run_as_admin"] and not is_admin() and "--no-elevate" not in argv:
        before = splash_windows()
        if relaunch_as_admin([*argv, "--no-elevate"]):  # копія з правами адміністратора стартує замість цієї
            # Копія з правами покаже свою заставку — нехай вона зʼявиться
            # раніше, ніж зникне наша, щоб між ними не було порожнього столу.
            wait_for_new_splash(before)
            close_splash()
            return 0
    _remove_old_build()
    page = argv[argv.index("--page") + 1] if "--page" in argv[:-1] else "overview"
    try:
        app = App("settings" if uninstall else page, hidden="--tray" in argv and not uninstall)
    except Exception:
        close_splash()  # запуск впав — не залишаємо заставку на екрані
        raise
    try:
        app.server = instance.Server(lambda: app.post(app.show_window), lambda: app.post(app.start_uninstall))
    except OSError:
        pass  # порт зайнятий — працюємо без захисту від другої копії
    if uninstall:
        app.root.after(600, app.start_uninstall)
    app.run()
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
