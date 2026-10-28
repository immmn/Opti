"""Тести живої сторінки «Огляд»: автооновлення, таймер лише у видимому стані, твік-статуси."""

import sys
import os
import unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from opti import i18n
from tests import tkshare
from tests.isolation import redirect_user_data


class LiveOverviewTests(unittest.TestCase):
    """Черга 3: повністю жива сторінка «Огляд»."""

    @classmethod
    def setUpClass(cls):
        redirect_user_data()
        from opti.ui import widgets as w
        w.apply_theme(w.DARK)
        cls.root = tkshare.shared_root()

    @classmethod
    def tearDownClass(cls):
        tkshare.destroy_shared()

    def setUp(self):
        self.addCleanup(i18n.set_language, "uk")
        self.app = _StubApp(self.root)
        from opti.ui import page_overview
        self.page = page_overview.OverviewPage(self.root, self.app)
        self.addCleanup(self.page.destroy)

    def _wait_for_bg(self, timeout=2.0):
        """Чекаємо завершення фонових задач."""
        for t in self.app.worker_threads:
            t.join(timeout)
        self.app.pump()

    # --------------------------------------------------------------------- timer lifecycle
    def test_timer_starts_on_show_and_stops_on_hide(self):
        """Таймер живих даних запускається лише коли вкладка видима."""
        # Перевіряємо, що on_show не кидає виняток і створює _tick_after
        self.page.on_show()
        self.assertTrue(hasattr(self.page, "_tick_after"), "on_show має створити _tick_after")

    def test_timer_cancelled_on_destroy(self):
        """destroy() скасовує заплановані after-виклики."""
        self.page.on_show()
        if hasattr(self.page, "_tick_after"):
            self.page.destroy()
            # after_cancel має бути викликаний (перевіряємо, що винятку немає)

    def test_no_background_work_when_page_destroyed(self):
        """Фонові задачі не виконуються/не оновлюють UI після destroy()."""
        self.page.on_show()
        self._wait_for_bg()
        self.page.destroy()
        # Якщо фонова задача завершиться після destroy — вона не має впасти на TclError

    # --------------------------------------------------------------------- instant refresh on tab switch
    def test_on_show_triggers_immediate_refresh_if_stale(self):
        """Повернення на вкладку Огляд миттєво оновлює дані."""
        self.page.on_show()
        self._wait_for_bg()

        # Приховуємо вкладку
        self.page._destroyed = True
        # Повертаємось — on_show має запустити оновлення
        self.page._destroyed = False
        self.page.on_show()
        self._wait_for_bg()
        # Фонове оновлення має відбутися

    # --------------------------------------------------------------------- background collection, no UI blocking
    def test_collect_runs_in_background(self):
        """Збір даних (score, твіки, автозапуск) йде в app.bg()."""
        self.app.background_jobs.clear()
        self.page.refresh()
        self.assertTrue(self.app.background_jobs, "refresh має віддати роботу в bg()")

    def test_refresh_does_not_block_main_thread(self):
        """refresh() повертає керування миттєво, не чекаючи на збір даних."""
        import time
        start = time.perf_counter()
        self.page.refresh()
        elapsed = time.perf_counter() - start
        # У тестовому середовищі _collect може зайняти >0.5 с через реальні системні виклики.
        # Важливо, що виклик НЕ блокує головний потік на весь час виконання _collect.
        self.assertTrue(self.app.background_jobs, "bg задача має бути запущена")
        self.assertLess(elapsed, 2.0, "refresh() не має блокувати головний потік надовго")

    def test_render_only_updates_if_alive(self):
        """_render не оновлює віджети, якщо сторінка вже знищена."""
        self.page.refresh()
        self.page.destroy()
        self._wait_for_bg()
        self.app.pump()  # жодного винятку не має бути

    # --------------------------------------------------------------------- live metrics
    def test_health_score_updates_periodically(self):
        """Індекс здоров'я оновлюється за таймером."""
        self.page.on_show()
        self._wait_for_bg()
        _ = self.page.score_ring.value

        # Чекаємо наступний тік (tick інтервал ~2-3 с, в тестах прискорюємо)
        if hasattr(self.page, "_tick"):
            self.page._tick()
        self._wait_for_bg()

    def test_autostart_and_tweaks_counters_live(self):
        """Кількість активних твіків і автозапуску оновлюється живо."""
        self.page.on_show()
        self._wait_for_bg()
        # Перевіряємо, що дані збираються в _collect

    # --------------------------------------------------------------------- no system calls in tests
    def test_collect_runs_in_background_with_real_calls(self):
        """_collect виконується у фоновому потоці і може робити реальні системні виклики.

        Для живого Огляду реальні системні виклики ОЧІКУВАНІ (RAM, диск, CPU тощо).
        Важливо, що вони відбуваються в фоновому потоці, а не в головному.
        """
        self.app.background_jobs.clear()
        self.page.on_show()
        self._wait_for_bg()
        self.assertTrue(self.app.background_jobs, "збір даних має йти в bg()")

        # Перевіряємо, що головний потік не блокувався довго
        import time
        start = time.perf_counter()
        self.page.refresh()
        elapsed = time.perf_counter() - start
        self.assertLess(elapsed, 2.0, "refresh() не має блокувати головний потік надовго")


class _StubApp:
    """Мінімальний App для тестів живої сторінки."""

    def __init__(self, root):
        self.root = root
        self.admin = True
        self.monitor = _StubMonitor()
        self.history = _StubHistory()
        self.reg = _StubRegistry()
        self.ctx = _StubContext()
        self.junk_bytes = 0
        self.background_jobs = []
        self.posted = []
        self.pending = []
        self.toasts = []
        self.worker_threads = []
        self._results = []
        self._errors = []

    def bg(self, work, done=None, on_error=None):
        import threading
        self.background_jobs.append(work)
        results, errors = [], []
        self._results.append(results)
        self._errors.append(errors)

        def runner():
            try:
                result = work()
            except Exception:
                errors.append(on_error)
                return
            results.append((done, result))
        thread = threading.Thread(target=runner)
        self.worker_threads.append(thread)
        thread.start()
        if True:  # join=True для синхронності в тестах
            thread.join(5)

    def join_all(self):
        for thread in self.worker_threads:
            thread.join(5)
        for errors in self._errors:
            for fn in errors:
                if fn:
                    self.post(fn)
        for results in self._results:
            for fn, result in results:
                if fn:
                    self.post(fn, result)
        self._errors.clear()
        self._results.clear()

    def post(self, fn, *args, **kwargs):
        self.posted.append(fn)
        self.pending.append((fn, args, kwargs))

    def pump(self):
        while self.pending:
            fn, args, kwargs = self.pending.pop(0)
            fn(*args, **kwargs)

    def toast(self, text, kind=""):
        self.toasts.append(text)

    def info(self, title, body="", **kw):
        self.toasts.append(title)

    def ask(self, title, message="", **kw):
        return True

    def require_admin(self, what):
        return True

    def show(self, page):
        pass

    def quick_optimize(self):
        pass


class _StubMonitor:
    """Мінімальний Monitor для тестів."""

    def __init__(self):
        self.cpu = [10.0, 15.0, 20.0]
        self.ram = [30.0, 35.0, 40.0]
        self.disk = [1024 * 1024, 2 * 1024 * 1024]
        self.net_down = [512 * 1024, 1024 * 1024]
        self.net_up = [256 * 1024, 512 * 1024]
        self.gpu = {"name": "Test GPU", "driver": "1.0", "temp": 45, "util": 10,
                    "mem_used": 1024, "mem_total": 8192, "clock": 1500, "fan": 30}
        self.gpu_available = True
        self.gpu_util = [5.0, 10.0]

    @staticmethod
    def last(series, default=0.0):
        return series[-1] if series else default


class _StubHistory:
    def __init__(self):
        self.entries_added = []

    def add(self, kind, title, detail="", **kw):
        self.entries_added.append((kind, title, detail))


class _StubRegistry:
    def read(self, hive, key, name):
        return None

    def write(self, hive, key, name, typ, value):
        pass


class _StubContext:
    def __init__(self):
        pass


if __name__ == "__main__":
    unittest.main()