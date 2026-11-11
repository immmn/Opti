"""Тести паралельного збору даних сторінки «Система».

Перевіряють дві речі, які важливі для поведінки:
1) результат збігається з послідовним виконанням (порядок і склад даних);
2) збій одного завдання не ламає решту — інші картки заповнюються як завжди.
"""

import os
import sys
import unittest
from unittest.mock import MagicMock, patch

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from opti.ui import page_system  # noqa: E402


class SystemWorkTests(unittest.TestCase):
    """Запити сторінки «Система» виконуються незалежно один від одного."""

    def setUp(self):
        self.captured = []
        self.patches = {
            "status": MagicMock(return_value="ЛІЦЕНЗІЯ"),
            "disks_health": MagicMock(return_value=[{"Name": "SSD"}]),
            "boot_times": MagicMock(return_value=[{"boot": 1000}]),
            "restore_points": MagicMock(return_value=[{"Description": "точка"}]),
            "reboot_pending": MagicMock(return_value=True),
            "scan": MagicMock(return_value="ДРАЙВЕРИ"),
            "check": MagicMock(return_value="ПЕРЕВІРКИ"),
        }

    def _work(self, admin=True):
        """Виконує work() сторінки «Система» під підмінами й повертає результат."""
        app = MagicMock()
        app.admin = admin
        app.reg = MagicMock()
        page = page_system.SystemPage.__new__(page_system.SystemPage)
        page.app = app
        page.loaded = False
        page.spinner = MagicMock()
        app.bg = lambda work, done: self.captured.append(work)
        with patch.multiple(page_system.licensing, status=self.patches["status"]), \
             patch.multiple(page_system.systools, disks_health=self.patches["disks_health"],
                            boot_times=self.patches["boot_times"],
                            restore_points=self.patches["restore_points"],
                            reboot_pending=self.patches["reboot_pending"]), \
             patch.multiple(page_system.drivers, scan=self.patches["scan"]), \
             patch.multiple(page_system.security, check=self.patches["check"]):
            page.refresh()
            work = self.captured[0]
            return work()

    def test_result_matches_sequential_order(self):
        lic, disks, boots, points, reboot, report, checks = self._work()
        self.assertEqual(lic, "ЛІЦЕНЗІЯ")
        self.assertEqual(disks, [{"Name": "SSD"}])
        self.assertEqual(boots, [{"boot": 1000}])
        self.assertEqual(points, [{"Description": "точка"}])
        self.assertTrue(reboot)
        self.assertEqual(report, "ДРАЙВЕРИ")
        self.assertEqual(checks, "ПЕРЕВІРКИ")

    def test_non_admin_skips_admin_only_queries(self):
        # Без прав адміністратора точки відновлення й час завантаження не читаємо.
        self.patches["boot_times"].side_effect = AssertionError("не можна читати без прав")
        self.patches["restore_points"].side_effect = AssertionError("не можна читати без прав")
        lic, disks, boots, points, reboot, report, checks = self._work(admin=False)
        self.assertIsNone(boots)
        self.assertIsNone(points)
        self.assertEqual(disks, [{"Name": "SSD"}])
        self.assertEqual(report, "ДРАЙВЕРИ")

    def test_one_failing_query_does_not_break_others(self):
        # Один запит падає — решта все одно повертає свої дані.
        self.patches["scan"].side_effect = RuntimeError("драйвери недоступні")
        lic, disks, boots, points, reboot, report, checks = self._work()
        self.assertEqual(lic, "ЛІЦЕНЗІЯ")
        self.assertEqual(disks, [{"Name": "SSD"}])
        self.assertEqual(boots, [{"boot": 1000}])
        self.assertEqual(points, [{"Description": "точка"}])
        self.assertTrue(reboot)
        self.assertIsNone(report)          # збій -> запасний варіант, як у послідовному коді
        self.assertEqual(checks, "ПЕРЕВІРКИ")

    def test_failing_query_uses_same_fallback_as_sequential(self):
        # Послідовний код повертав None від drivers.scan() при помилці.
        self.patches["scan"].side_effect = RuntimeError("помилка")
        result = self._work()
        self.assertIsNone(result[5])

    def test_every_query_runs_even_when_others_fail(self):
        # Усі сім запитів мають виконуватися, навіть якщо один із них падає.
        self.patches["status"].side_effect = RuntimeError("ліцензія")
        self._work()
        for name in ("status", "disks_health", "boot_times", "restore_points",
                     "reboot_pending", "scan", "check"):
            self.assertTrue(self.patches[name].called, "%s не виконувався" % name)


if __name__ == "__main__":
    unittest.main()
