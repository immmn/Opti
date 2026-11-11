"""Тести паралельного збору додаткових попереджень на сторінці «Огляд».

Перевіряють дві речі, які важливі для поведінки:
1) результат збігається з послідовним виконанням (порядок і склад попереджень);
2) збій одного виклику не ламає решту — інші попередження лишаються.
"""

import os
import sys
import unittest
from unittest.mock import MagicMock, patch

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from opti.ui import page_overview  # noqa: E402


class OverviewCollectTests(unittest.TestCase):
    """_collect() на сторінці «Огляд» збирає мережу та безпеку паралельно."""

    def setUp(self):
        # Гігабітна карта на 100 Мбіт/с — link_warnings() дає для неї попередження.
        self.adapters = MagicMock(return_value=[{"Alias": "Ethernet", "Speed": "100 Mbps",
                                                 "Desc": "Realtek PCIe GbE"}])
        self.checks = MagicMock(return_value=[MagicMock(ok=False, severe=True, title="UAC",
                                                       text="Вимкнено")])
        self.reboot = MagicMock(return_value=False)
        self.old_windows = MagicMock(return_value=False)

    def _page(self):
        from opti.backup import MemoryBackup
        from opti.registry import FakeRegistry

        app = MagicMock()
        app.reg = FakeRegistry()
        # реальний ctx: порівняння ctx.build < min_build має лишатися справжнім
        app.ctx = MagicMock(build=26100, admin=False, battery=True, backup=MemoryBackup(),
                             reg=app.reg)
        page = page_overview.OverviewPage.__new__(page_overview.OverviewPage)
        page.app = app
        page.loaded = False
        page._extra_cache = None
        page._extra_time = 0
        return page

    def _collect(self, page):
        with patch.multiple(page_overview.network, adapters=self.adapters), \
             patch.multiple(page_overview.security, check=self.checks), \
             patch.multiple(page_overview.systools, reboot_pending=self.reboot,
                            windows_old_exists=self.old_windows):
            with patch.object(page_overview, "sysinfo") as sysinfo_mock, \
                 patch.object(page_overview, "startup") as startup_mock:
                sysinfo_mock.collect.return_value = MagicMock()
                startup_mock.list_items.return_value = []
                return page._collect()

    def test_result_matches_sequential_order(self):
        info, enabled, rec_total, rec_applied, extra = self._collect(self._page())
        # попередження мережі йдуть першими, далі — перевірка безпеки
        self.assertEqual(len(extra), 2)
        self.assertEqual(extra[0][1], "network")
        self.assertIsNone(extra[1][1])
        self.assertTrue(self.adapters.called)
        self.assertTrue(self.checks.called)

    def test_one_failing_call_does_not_break_others(self):
        # Перевірка безпеки падає — попередження про мережу лишається.
        self.checks.side_effect = RuntimeError("безпека недоступна")
        info, enabled, rec_total, rec_applied, extra = self._collect(self._page())
        self.assertEqual(len(extra), 1)
        self.assertEqual(extra[0][1], "network")

    def test_failing_adapters_uses_same_fallback_as_sequential(self):
        # Послідовний код повертав [] від network.adapters() при помилці.
        self.adapters.side_effect = RuntimeError("мережа недоступна")
        info, enabled, rec_total, rec_applied, extra = self._collect(self._page())
        # попередження мережі немає, але перевірка безпеки лишається
        self.assertEqual(len(extra), 1)
        self.assertIsNone(extra[0][1])

    def test_cache_avoids_repeated_calls(self):
        # Другий виклик під час життя кешу бере результат, а не йде в PowerShell знову.
        page = self._page()
        self._collect(page)
        self.adapters.reset_mock()
        self.checks.reset_mock()
        self._collect(page)
        self.assertFalse(self.adapters.called)
        self.assertFalse(self.checks.called)

    def test_explicit_refresh_drops_cache(self):
        # Ручне оновлення скидає кеш — запити виконуються знову.
        page = self._page()
        page.spinner = MagicMock()
        self._collect(page)
        self.adapters.reset_mock()
        self.checks.reset_mock()
        # refresh() запускає збір у фоні; виконуємо його одразу, щоб побачити виклики.
        captured = []
        page.app.bg = lambda work, done: captured.append(work)
        with patch.multiple(page_overview.network, adapters=self.adapters), \
             patch.multiple(page_overview.security, check=self.checks), \
             patch.multiple(page_overview.systools, reboot_pending=self.reboot,
                            windows_old_exists=self.old_windows):
            page.refresh()
            self.assertIsNone(page._extra_cache)  # кеш скинуто до нового збору
            captured[0]()
        self.assertTrue(self.adapters.called)
        self.assertTrue(self.checks.called)


if __name__ == "__main__":
    unittest.main()
