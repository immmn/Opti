"""Тести для оптимізацій інтерфейсу та виправлення багів (плавний скрол, пресети без зависань, анімації)."""

import os
import sys
import time
import tkinter as tk
import unittest
from unittest.mock import MagicMock, patch

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from opti.ui import gfx, widgets as w  # noqa: E402
from opti.ui.page_overview import OverviewPage  # noqa: E402
from opti.ui.page_tweaks import TweaksPage  # noqa: E402
from opti.tweaks import TWEAKS, PROFILES  # noqa: E402


class UiPerfFixesTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.root = tk.Tk()
        cls.root.withdraw()

    @classmethod
    def tearDownClass(cls):
        try:
            cls.root.destroy()
        except Exception:
            pass

    def test_scroll_frame_init_and_glide(self):
        parent = tk.Frame(self.root)
        parent.pack()
        sf = w.ScrollFrame(parent)
        sf.pack()

        # Canvas повинен мати yscrollincrement=1 для піксельної плавності
        self.assertEqual(int(sf.canvas.cget("yscrollincrement")), 1)

        # Синхронізація скролбара
        sf._on_scroll_sync(0.2, 0.6)
        self.assertAlmostEqual(sf._target_y, sf.canvas.canvasy(0))

        # Перевірка зупинки ковзання
        sf._glide_id = "after#99"
        with patch.object(sf, "after_cancel") as mock_cancel:
            sf._stop_glide()
            mock_cancel.assert_called_once_with("after#99")
            self.assertIsNone(sf._glide_id)

        # Тест кроку ковзання (glide_step)
        sf._target_y = 100.0
        with patch.object(sf.inner, "winfo_reqheight", return_value=1000), \
             patch.object(sf.canvas, "winfo_height", return_value=200), \
             patch.object(sf.canvas, "canvasy", return_value=0.0), \
             patch.object(sf.canvas, "yview_moveto") as mock_moveto, \
             patch.object(sf, "after", return_value="after#100"):
            sf._glide_step()
            mock_moveto.assert_called_once()
            # Повинен запланувати наступний кадр ковзання
            self.assertEqual(sf._glide_id, "after#100")

        # Перевірка pointer_inside при _wheel
        event = MagicMock()
        event.delta = -120
        with patch("opti.ui.widgets.pointer_inside", return_value=False):
            sf._wheel(event)
            # Якщо курсор не над фреймом, ціль не змінюється
            self.assertEqual(sf._target_y, 100.0)

        parent.destroy()

    def test_toggle_snap_and_no_anim(self):
        var = tk.BooleanVar(value=False)
        toggle = w.Toggle(self.root, var)

        # snap перемикає значення миттєво без анімації
        toggle.snap(True)
        self.assertTrue(var.get())
        self.assertEqual(toggle.t, 1.0)

        # _no_anim запобігає запуску animate при зміні var
        toggle._no_anim = True
        with patch("opti.ui.widgets.animate") as mock_anim:
            var.set(False)
            mock_anim.assert_not_called()
            self.assertEqual(toggle.t, 0.0)
        toggle._no_anim = False

        toggle.destroy()

    def test_chip_skips_identical_updates(self):
        chip = w.Chip(self.root, "початковий", "ok")
        with patch.object(chip, "delete") as mock_delete:
            # Повторний виклик із тим самим текстом і типом не перемальовує canvas
            chip.set("початковий", "ok")
            mock_delete.assert_not_called()

            # Зміна тексту викликає перемальовування
            chip.set("новий", "warn")
            mock_delete.assert_called_once_with("all")

        chip.destroy()

    def test_bar_caching_and_rendering(self):
        bar = w.Bar(self.root, height=6)
        with patch.object(bar, "winfo_width", return_value=200):
            bar._paint()
            track_item = bar._track_item
            self.assertIsNotNone(track_item)

            # Встановлюємо значення: підкладка не повинна наново генеруватися
            bar.value = 50.0
            bar._paint()
            self.assertEqual(bar._track_item, track_item)
            self.assertIsNotNone(bar._fill_item)

            # Повторний _paint з тим самим fw не створює новий fill_img
            old_fill = bar.fill_img
            bar._paint()
            self.assertEqual(bar.fill_img, old_fill)

        bar.destroy()

    def test_ring_gfx_and_widget_optimization(self):
        # gfx.ring округлює відсотки з кроком 0.5% для високої плавності
        img1 = gfx.ring(100, 45.2, "#ffffff", "#000000", 10)
        img2 = gfx.ring(100, 45.1, "#ffffff", "#000000", 10)
        # Обидва округлюються до 45.0% і повертають один кешований об'єкт
        self.assertEqual(img1, img2)

        ring = w.Ring(self.root, size=100)
        with patch.object(gfx, "ring", wraps=gfx.ring) as mock_ring:
            ring._paint(50.0)
            mock_ring.assert_called_once()
            # Повторний виклик із тим самим округленим значенням не викликає gfx.ring наново
            mock_ring.reset_mock()
            ring._paint(50.1)
            mock_ring.assert_not_called()

        ring.destroy()

    def test_spinner_frames_and_smooth_tick(self):
        spinner = w.Spinner(self.root, size=22)
        self.assertEqual(len(spinner.frames), 36)
        with patch.object(spinner, "after") as mock_after:
            spinner.running = True
            spinner._tick()
            mock_after.assert_called_once_with(33, spinner._tick)
        spinner.destroy()

    def test_tweaks_page_batch_set_and_profile_selection(self):
        app = MagicMock()
        app.admin = True
        app.ctx = MagicMock()
        app.ctx.build = 26100
        app.settings = {"game_mode": False, "game_priority": True, "game_background": False, "game_power": False}
        app.game.active = None

        page = TweaksPage(self.root, app)
        page.applied = {t.id: False for t in TWEAKS}
        page.available = {t.id: True for t in TWEAKS}

        # Тест batch_set: update_summary має викликатися лише 1 раз
        with patch.object(page, "update_summary") as mock_summary:
            targets = {t.id: True for t in TWEAKS[:10]}
            page._batch_set(targets)
            mock_summary.assert_called_once()

        # Тест select_profile
        with patch.object(page, "_batch_set") as mock_batch:
            pid = list(PROFILES.keys())[0]
            page.select_profile(pid)
            mock_batch.assert_called_once()

        page.destroy()

    def test_overview_page_extra_caching(self):
        app = MagicMock()
        app.ctx.build = 26100
        page = OverviewPage(self.root, app)

        with patch("opti.sysinfo.collect", return_value=MagicMock(uptime=100, ram_used_pct=40)), \
             patch("opti.startup.list_items", return_value=[]), \
             patch("opti.network.adapters", return_value=[]), \
             patch("opti.security.check", return_value=[]), \
             patch("opti.systools.reboot_pending", return_value=False), \
             patch("opti.systools.windows_old_exists", return_value=False):

            # Перший збір: мережа й безпека викликаються
            data1 = page._collect()
            self.assertIsNotNone(page._extra_cache)

            # Другий збір: використовується кеш
            with patch("opti.network.adapters") as mock_adapters:
                data2 = page._collect()
                mock_adapters.assert_not_called()
                self.assertEqual(data1[4], data2[4])

            # refresh() скидає кеш
            page.refresh()
            self.assertIsNone(page._extra_cache)

        page.destroy()

    def test_page_transition_animations(self):
        # Тестуємо плавний перехід exit -> enter та токен-інвалідацію
        from opti.ui.app import App
        app = MagicMock()
        app._transition_token = 0
        app.pages = {}
        p1 = tk.Frame(self.root)
        p2 = tk.Frame(self.root)
        p3 = tk.Frame(self.root)
        p1.place(x=0, y=0, relwidth=1, relheight=1)
        app.pages["p1"] = p1
        app.pages["p2"] = p2
        app.pages["p3"] = p3
        app.current = "p1"
        app.sidebar = MagicMock()
        app.monitor = MagicMock()
        app.host = self.root

        orig_anim = w.ANIMATIONS
        w.ANIMATIONS = True
        try:
            App.show(app, "p2")
            self.assertEqual(app.current, "p2")
            token1 = app._transition_token

            # Швидке перемикання на p3 інвалідує попередній перехід і скасовує анімації
            App.show(app, "p3")
            self.assertEqual(app.current, "p3")
            self.assertGreater(app._transition_token, token1)
        finally:
            w.ANIMATIONS = orig_anim
            p1.destroy()
            p2.destroy()
            p3.destroy()


if __name__ == "__main__":
    unittest.main()
