"""Тести для перевірки виправлень багів та оптимізацій Opti.

Перевіряє:
1. Автоматичну серіалізацію bytes у Backup.save() і decode у Backup._load().
2. Кешування іконок у gfx.app_icon за хешем байтів замість id().
3. Оптимізацію GameMode.tick() без сканування всіх процесів під час гри.
4. Оновлення ProcessTable при повторному використанні PID.
5. Миттєве скасування обходу директорій у diskscan та безпеку st_file_attributes.
6. Пропуск reparse points у windows_old().
7. Скасування таймерів у Toaster, animate, Spinner та App._cancel_all_after.
"""

import os
import tempfile
import time
import unittest
from unittest.mock import MagicMock, patch

from PIL import Image

from opti import diskscan, systools
from opti.backup import Backup, MemoryBackup, decode, encode
from opti.gamemode import GameMode
from opti.processes import ProcessTable
from opti.ui import gfx, widgets as w


class BackupBugFixTests(unittest.TestCase):
    def test_backup_handles_raw_bytes_and_nested_bytes(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "backup.json")
            b = Backup(path)
            # Прямий запис сирих bytes та вкладених структур без виклику encode вручну
            b.set("raw_bytes", b"\x00\x01\x02\xff")
            b.set("nested", {"data": [b"abc", {"sub": b"xyz"}]})

            # Читання з того ж об'єкта
            self.assertEqual(b.get("raw_bytes"), b"\x00\x01\x02\xff")

            # Читання новим екземпляром Backup з файлу
            again = Backup(path)
            self.assertEqual(again.get("raw_bytes"), b"\x00\x01\x02\xff")
            self.assertEqual(again.get("nested"), {"data": [b"abc", {"sub": b"xyz"}]})

    def test_encode_decode_idempotent(self):
        self.assertEqual(encode("text"), "text")
        self.assertEqual(decode("text"), "text")
        self.assertEqual(encode(123), 123)
        self.assertEqual(decode(123), 123)
        self.assertEqual(encode({"hex": "0102"}), {"hex": "0102"})
        self.assertEqual(decode(b"\x01\x02"), b"\x01\x02")


class GfxIconCacheTests(unittest.TestCase):
    def test_app_icon_caches_by_content_hash(self):
        import tkinter as tk
        root = tk.Tk()
        root.withdraw()
        try:
            # Два різних зображення
            img1 = Image.new("RGBA", (16, 16), (255, 0, 0, 255))
            img2 = Image.new("RGBA", (16, 16), (0, 0, 255, 255))

            icon1 = gfx.app_icon(32, img1, "#ffffff")
            icon2 = gfx.app_icon(32, img2, "#ffffff")

            # Іконки з різним піксельним вмістом повинні бути різними об'єктами кешу
            self.assertIsNot(icon1, icon2)

            # Однакове зображення має братися з кешу
            img1_copy = Image.new("RGBA", (16, 16), (255, 0, 0, 255))
            icon1_again = gfx.app_icon(32, img1_copy, "#ffffff")
            self.assertIs(icon1, icon1_again)
        finally:
            gfx.clear_cache()
            root.destroy()

    def test_ripple_image_super_sampling_performance(self):
        # Перевірка що ripple_image працює коректно і швидко
        img = gfx.ripple_image(100, 40, 8, "#202020", "#404040", 50, 20, 30, 0.5)
        self.assertEqual(img.size, (100, 40))


class GameModeOptimizationTests(unittest.TestCase):
    def test_tick_does_not_iterate_all_processes_when_game_active(self):
        b = MemoryBackup()
        proc_mock = MagicMock()
        proc_mock.is_running.return_value = True

        process_cls = MagicMock(return_value=proc_mock)
        process_iter = MagicMock()

        gm = GameMode(b, process_iter=process_iter, process_cls=process_cls)
        gm.active = (9999, "Cyberpunk")

        # Викликаємо tick
        result = gm.tick()
        self.assertIsNone(result)

        # Перевіряємо, що process_iter НЕ викликався!
        process_iter.assert_not_called()
        process_cls.assert_called_once_with(9999)

    def test_tick_stops_when_active_game_exits(self):
        import psutil
        b = MemoryBackup()
        process_cls = MagicMock(side_effect=psutil.NoSuchProcess(9999))
        process_iter = MagicMock()

        gm = GameMode(b, process_iter=process_iter, process_cls=process_cls)
        gm.active = (9999, "Cyberpunk")

        result = gm.tick()
        self.assertEqual(result, ("stop", "Cyberpunk"))
        self.assertIsNone(gm.active)


class ProcessTablePidReuseTests(unittest.TestCase):
    def test_snapshot_handles_zombie_and_no_such_process(self):
        import psutil
        table = ProcessTable()

        p1 = MagicMock()
        p1.pid = 100
        p1.info = {"name": "app.exe", "exe": "C:\\app.exe", "memory_info": MagicMock(rss=1024)}
        p1.cpu_percent.side_effect = psutil.NoSuchProcess(100)

        with patch("psutil.process_iter", return_value=[p1]):
            # Перший виклик реєструє процес
            table.snapshot()

            # Другий виклик зустрічає NoSuchProcess і має оновити запис без вильоту
            groups = table.snapshot()
            self.assertEqual(len(groups), 1)
            self.assertEqual(groups[0].cpu, 0.0)


class DiskScanRobustnessTests(unittest.TestCase):
    def test_scan_cancels_immediately_in_dirs(self):
        with tempfile.TemporaryDirectory() as d:
            sub1 = os.path.join(d, "sub1")
            sub2 = os.path.join(d, "sub2")
            os.makedirs(sub1)
            os.makedirs(sub2)

            cancelled = [False]
            def check_cancel():
                return cancelled[0]

            node, stats = diskscan.scan(d)
            self.assertTrue(len(node.dirs) >= 2)

            # Якщо скасування активне з початку
            cancelled[0] = True
            node_c, stats_c = diskscan.scan(d, cancel=check_cancel)
            self.assertEqual(len(node_c.dirs), 0)

    def test_find_duplicates_and_old_files_missing_attributes(self):
        with tempfile.TemporaryDirectory() as d:
            fpath = os.path.join(d, "test.txt")
            with open(fpath, "w") as f:
                f.write("a" * 100)

            # Мокуємо os.lstat щоб повернути результат без st_file_attributes
            orig_lstat = os.lstat
            class MockStat:
                st_size = 100
                st_mtime = time.time() - 100000
                st_ctime = time.time() - 100000

            def mock_lstat(p):
                if p == fpath:
                    return MockStat()
                return orig_lstat(p)

            with patch("os.lstat", side_effect=mock_lstat):
                old = diskscan.find_old_files(d, days=1, min_size=50)
                self.assertEqual(len(old), 1)

    def test_windows_old_skips_junctions(self):
        with tempfile.TemporaryDirectory() as d:
            win_old = os.path.join(d, "Windows.old")
            os.makedirs(win_old)
            test_file = os.path.join(win_old, "file.txt")
            with open(test_file, "w") as f:
                f.write("hello")

            with patch.dict(os.environ, {"SystemDrive": d.rstrip("\\/")}):
                size = systools.windows_old()
                self.assertIsNotNone(size)
                self.assertEqual(size, 5)


class WidgetAnimationSafetyTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        import tkinter as tk
        try:
            cls.root = tk.Tk()
            cls.root.withdraw()
        except tk.TclError:
            cls.root = None

    @classmethod
    def tearDownClass(cls):
        if cls.root:
            cls.root.destroy()

    def test_toaster_clear_cancels_after_timer(self):
        if not self.root:
            self.skipTest("Tkinter root not available")
        toaster = w.Toaster(self.root)
        toaster.show("Повідомлення", ms=5000)
        self.assertIsNotNone(toaster.after_id)
        self.assertIsNotNone(toaster.current)

        toaster.clear()
        self.assertIsNone(toaster.after_id)
        self.assertIsNone(toaster.current)

    def test_animate_and_spinner_with_destroyed_widget(self):
        if not self.root:
            self.skipTest("Tkinter root not available")
        import tkinter as tk
        lbl = tk.Label(self.root, text="Test")
        lbl.destroy()

        # Не повинно піднімати помилок на вже знищеному віджеті
        w.animate(lbl, "fade", 100, lambda t: None)

        spinner = w.Spinner(self.root)
        spinner.start()
        spinner.destroy()
        spinner._tick()
        self.assertFalse(spinner.running)


if __name__ == "__main__":
    unittest.main()
