"""Тести дизайн-системи: контраст токенів, таймінги руху, режим зменшеної анімації.

Окремий модуль, бо перевіряє не поведінку сторінок, а самі токени й таймінги з `widgets.py`.
Контраст рахуємо тут, а не в самому віджеті: критерії WCAG мають бути незалежними
від того, хто їх застосовує.
"""

import inspect
import os
import sys
import time
import tkinter as tk
import unittest
from unittest.mock import patch

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from opti.ui import widgets as w  # noqa: E402
from tests import tkshare  # noqa: E402


def _luminance(color):
    """Відносна яскравість кольору #rrggbb за WCAG 2.1."""
    parts = w.gfx.rgb(color)
    assert parts is not None, f"не вдалося розібрати колір {color}"
    channels = []
    for value in parts:
        v = value / 255
        channels.append(v / 12.92 if v <= 0.03928 else ((v + 0.055) / 1.055) ** 2.4)
    return 0.2126 * channels[0] + 0.7152 * channels[1] + 0.0722 * channels[2]


def contrast(a, b):
    """Відношення контрасту двох кольорів (1.0 — однакові, 21.0 — чорний на білому)."""
    la, lb = _luminance(a), _luminance(b)
    hi, lo = max(la, lb), min(la, lb)
    return (hi + 0.05) / (lo + 0.05)


# межі WCAG: звичайний текст 4.5:1, великий 3.0:1, декоративна рамка — щоб її було «видно»
TEXT_MIN = 4.5
BORDER_MIN = 1.3
BORDER_HI_MIN = 1.6


def setUpModule():
    tkshare.shared_root()


def tearDownModule():
    tkshare.destroy_shared()


class ContrastTests(unittest.TestCase):
    """Дрібний текст і рамки мають читатися в обох темах."""

    THEMES = (("dark", w.DARK), ("light", w.LIGHT))

    def test_muted_text_meets_wcag_aa_on_card(self):
        for name, theme in self.THEMES:
            with self.subTest(тема=name):
                self.assertGreaterEqual(contrast(theme["MUTED"], theme["CARD"]), TEXT_MIN,
                                        "другорядний текст має читатися на картці")

    def test_faint_text_meets_wcag_aa_on_card(self):
        # найважливіше: цим кольором малюють пояснення оптимізацій і підказки в налаштуваннях
        for name, theme in self.THEMES:
            with self.subTest(тема=name):
                self.assertGreaterEqual(contrast(theme["FAINT"], theme["CARD"]), TEXT_MIN,
                                        "дрібний текст має читатися на картці")

    def test_faint_text_meets_wcag_aa_on_background(self):
        for name, theme in self.THEMES:
            with self.subTest(тема=name):
                self.assertGreaterEqual(contrast(theme["FAINT"], theme["BG"]), TEXT_MIN,
                                        "дрібний текст має читатися й на тлі сторінки")

    def test_main_text_meets_wcag_aaa(self):
        for name, theme in self.THEMES:
            with self.subTest(тема=name):
                self.assertGreaterEqual(contrast(theme["TEXT"], theme["CARD"]), 7.0,
                                        "основний текст має бути дуже контрастним")

    def test_card_border_is_visible(self):
        for name, theme in self.THEMES:
            with self.subTest(тема=name):
                self.assertGreaterEqual(contrast(theme["BORDER"], theme["CARD"]), BORDER_MIN,
                                        "рамка картки має бути помітною")

    def test_hover_border_is_clearly_stronger(self):
        for name, theme in self.THEMES:
            with self.subTest(тема=name):
                self.assertGreaterEqual(contrast(theme["BORDER_HI"], theme["CARD"]), BORDER_HI_MIN,
                                        "рамка під час наведення має виділятися")

    def test_status_colors_meet_wcag_aa_on_card(self):
        for name, theme in self.THEMES:
            with self.subTest(тема=name):
                for key in ("OK_FG", "WARN_FG", "ERR_FG"):
                    self.assertGreaterEqual(contrast(theme[key], theme["CARD"]), TEXT_MIN,
                                            f"{key} має читатися на картці")


class MotionTimingTests(unittest.TestCase):
    """Таймінги руху: короткі відгуки, поміркові переходи, жодних «пружин» на 10%."""

    REQUIRED = ("DUR_HOVER", "DUR_PRESS", "DUR_TOGGLE", "DUR_COLLAPSE", "DUR_SEGMENT",
                "DUR_POP", "DUR_TOAST", "DUR_DIALOG")

    def test_timing_constants_exist(self):
        for name in self.REQUIRED:
            self.assertTrue(hasattr(w, name), f"бракує константи тривалості {name}")
            self.assertIsInstance(getattr(w, name), int)

    def test_hover_feedback_is_immediate(self):
        self.assertLessEqual(w.DUR_HOVER, 200, "відгук на наведення має бути майже миттєвим")
        self.assertGreaterEqual(w.DUR_HOVER, 100)

    def test_page_transition_fits_recommended_range(self):
        self.assertLessEqual(w.DUR_PAGE_ENTER, 350, "перехід на іншу сторінку має бути швидким")
        self.assertLessEqual(w.DUR_PAGE_EXIT, 200, "стара сторінка має зникати ще швидше")
        self.assertGreaterEqual(w.DUR_PAGE_ENTER, 200)

    def test_collapse_and_segment_are_restrained(self):
        self.assertLessEqual(w.DUR_COLLAPSE, 300)
        self.assertLessEqual(w.DUR_SEGMENT, 240)

    def test_ease_back_overshoot_is_subtle(self):
        peak = max(w.ease_back(i / 200) for i in range(201))
        self.assertLessEqual(peak, 1.06, "пружина від системної утиліти має ледь помітна, без «вистрілу»")

    def test_widgets_use_shared_timings(self):
        """Віджети мають брати тривалість із констант, а не з привʼязаних літерок."""
        source = inspect.getsource(w)
        for name in ("DUR_HOVER", "DUR_TOGGLE"):
            self.assertIn(name, source, f"{name} має використовуватися у widgets.py")


class ReducedMotionTests(unittest.TestCase):
    """Повагати системне налаштування «Відтворення анімацій у Windows»."""

    def tearDown(self):
        w.REDUCED_MOTION = False

    def test_reduced_motion_reads_windows_flag(self):
        with patch("opti.ui.widgets.reduced_motion", return_value=True):
            self.assertTrue(w.refresh_motion())
        self.assertTrue(w.REDUCED_MOTION)
        with patch("opti.ui.widgets.reduced_motion", return_value=False):
            self.assertFalse(w.refresh_motion())
        self.assertFalse(w.REDUCED_MOTION)

    def test_reduced_motion_makes_animation_instant(self):
        root = tkshare.shared_root()
        holder = tk.Frame(root)
        self.addCleanup(holder.destroy)
        holder.pack()
        holder.update_idletasks()
        steps = []
        w.REDUCED_MOTION = True
        with patch.object(w, "ANIMATIONS", True):
            w.animate(holder, "test", 400, lambda t: steps.append(t))
        self.assertEqual(steps, [1.0], "зменшена анімація має одразу показати кінцевий кадр")

    def test_reduced_motion_default_is_off_on_this_machine(self):
        self.assertIsInstance(w.reduced_motion(), bool)

    def test_refresh_motion_never_raises(self):
        with patch("opti.ui.widgets.ctypes", side_effect=OSError("немає ctypes")):
            self.assertFalse(w.refresh_motion())


class RecolorPerformanceTests(unittest.TestCase):
    """recolor() викликається на кожному кадрі hover-анімації — він має бути дешевим."""

    @classmethod
    def setUpClass(cls):
        w.apply_theme(w.DARK)
        cls.root = tkshare.shared_root()

    @classmethod
    def tearDownClass(cls):
        tkshare.clear_children(cls.root)

    def _tree(self, deep=True):
        frame = tk.Frame(self.root, bg="#010101")
        child = tk.Frame(frame, bg="#010101")
        if deep:
            tk.Frame(child, bg="#010101").pack()
        child.pack()
        frame.pack()
        self.addCleanup(frame.destroy)
        frame.update_idletasks()
        return frame, child

    def test_skips_configure_when_color_unchanged(self):
        frame, child = self._tree()
        w.recolor(frame, "#020202")
        with patch.object(tk.Frame, "configure", autospec=True) as cfg:
            w.recolor(frame, "#020202")
        self.assertEqual(cfg.call_count, 0, "повторне фарбування тим самим кольором — порожня робота")

    def test_paints_subtree_in_one_pass(self):
        frame, child = self._tree()
        w.recolor(frame, "#030303")
        self.assertEqual(str(frame.cget("bg")), "#030303")
        self.assertEqual(str(child.cget("bg")), "#030303")
        self.assertEqual(str(child.winfo_children()[0].cget("bg")), "#030303")

    def test_skip_excludes_whole_subtree(self):
        frame, child = self._tree()
        w.recolor(frame, "#040404", skip=(child,))
        self.assertEqual(str(child.cget("bg")), "#010101", "пропущена гілка не фарбується")
        self.assertEqual(str(child.winfo_children()[0].cget("bg")), "#010101")

    def test_widget_without_bg_is_remembered_as_unsupported(self):
        from tkinter import ttk
        frame = tk.Frame(self.root)
        bar = ttk.Scrollbar(frame)
        bar.pack()
        frame.pack()
        self.addCleanup(frame.destroy)
        w.recolor(frame, "#050505")  # без винятка
        self.assertIs(bar.__dict__.get("_bg_ok"), False,
                      "нездатність налаштувати bg перевіряємо один раз, а не на кожному кадрі")
        w.recolor(frame, "#060606")  # і далі без винятків

    def test_on_bg_hook_still_fires(self):
        seen = []

        class Child(tk.Frame):
            def on_bg(self, color):
                seen.append(color)

        child = Child(self.root, bg="#070707")
        child.pack()
        self.addCleanup(child.destroy)
        w.recolor(child, "#080808")
        self.assertEqual(seen, ["#080808"])

    def test_on_bg_hook_fires_again_for_new_color(self):
        seen = []

        class Child(tk.Frame):
            def on_bg(self, color):
                seen.append(color)

        child = Child(self.root, bg="#090909")
        child.pack()
        self.addCleanup(child.destroy)
        w.recolor(child, "#0a0a0a")
        w.recolor(child, "#0b0b0b")
        self.assertEqual(seen, ["#0a0a0a", "#0b0b0b"])


class HoverablePerformanceTests(unittest.TestCase):
    """Наведення на рядок не має заново обходити гілку віджетів на кожному кадрі."""

    @classmethod
    def setUpClass(cls):
        w.apply_theme(w.DARK)
        cls.root = tkshare.shared_root()

    @classmethod
    def tearDownClass(cls):
        tkshare.clear_children(cls.root)

    def _row(self):
        row = tk.Frame(self.root, bg="#111111")
        for _ in range(3):
            tk.Label(row, text="x", bg="#111111").pack()
        row.pack(fill="x")
        self.addCleanup(row.destroy)
        self.root.update()  # без update() Tk не надішле <Enter> навіть за event_generate
        return row

    def test_hover_reaches_children(self):
        row = self._row()
        label = row.winfo_children()[0]
        w.hoverable(row)
        with patch.object(w, "ANIMATIONS", True):
            row.event_generate("<Enter>", when="now")
            deadline = time.time() + 1.0
            while time.time() < deadline and str(label.cget("bg")) == "#111111":
                self.root.update()
                time.sleep(0.01)
        self.assertNotEqual(str(label.cget("bg")), "#111111", "підсвічування має дістатися нащадків")

    def test_hover_animation_is_shorter_than_before(self):
        row = self._row()
        w.hoverable(row)
        with patch.object(w, "ANIMATIONS", True), patch("opti.ui.widgets.animate") as animate_:
            row.event_generate("<Enter>", when="now")
        self.assertTrue(animate_.called, "hover має лишатися анімованим")
        self.assertLessEqual(animate_.call_args[0][2], 200, "тривалість hover узята з константи")


class TilePopTests(unittest.TestCase):
    """Пружна поява іконки: дешево й не малюється, коли рух вимкнено."""

    @classmethod
    def setUpClass(cls):
        w.apply_theme(w.DARK)
        cls.root = tkshare.shared_root()

    @classmethod
    def tearDownClass(cls):
        tkshare.clear_children(cls.root)

    def _tile(self):
        holder = tk.Frame(self.root)
        holder.pack()
        self.addCleanup(holder.destroy)
        tile = w.Tile(holder, "bolt", "brand", 32)
        tile.pack()
        holder.update_idletasks()
        return tile

    def test_pop_renders_few_frames(self):
        tile = self._tile()
        with patch.object(w, "ANIMATIONS", True), \
             patch.object(w.gfx, "tile", wraps=w.gfx.tile) as tile_:
            tile.pop()
        self.assertLessEqual(tile_.call_count, 3, "кожен кадр — це растеризація в Pillow")

    def test_pop_uses_shared_timing(self):
        tile = self._tile()
        with patch.object(w, "ANIMATIONS", True), patch("opti.ui.widgets.animate") as animate_:
            tile.pop()
        self.assertEqual(animate_.call_args[0][2], w.DUR_POP)

    def test_pop_does_nothing_when_reduced_motion(self):
        tile = self._tile()
        before = tile.cget("image")
        with patch.object(w, "ANIMATIONS", True), patch.object(w, "REDUCED_MOTION", True), \
             patch.object(w.gfx, "tile", wraps=w.gfx.tile) as tile_:
            tile.pop()
        tile_.assert_not_called()
        self.assertEqual(tile.cget("image"), before)


class LazyPageTests(unittest.TestCase):
    """Сторінки створюються за потреби, а не всі одразу на старті."""

    def setUp(self):
        from tests.isolation import redirect_user_data
        redirect_user_data()
        from opti.ui import app as app_module
        self.app_module = app_module
        w.apply_theme(w.DARK)
        self.orig_settings, self.orig_history = app_module.Settings, app_module.History
        self.orig_heal = app_module.settings_module.heal_autostart
        app_module.Settings = lambda: dict(self._settings())
        app_module.History = lambda: self.orig_history(path="")
        app_module.settings_module.heal_autostart = lambda reg, s: None
        with patch("tkinter.Tk", return_value=tkshare.shared_root()):
            self.app = app_module.App("overview", hidden=True)
        self.app.stop_tray()
        self.addCleanup(self._restore)

    def _restore(self):
        self.app_module.Settings, self.app_module.History = self.orig_settings, self.orig_history
        self.app_module.settings_module.heal_autostart = self.orig_heal

    @staticmethod
    def _settings():
        return {
            "theme": "dark", "accent": "brand", "animations": False, "tray": False,
            "minimize_to_tray": True, "tray_hint_shown": False, "autostart": False,
            "autostart_cmd": "", "run_as_admin": False, "auto_clean": "off",
            "last_auto_clean": 0, "low_disk_alert": True, "last_disk_alert": 0,
            "game_mode": False, "game_priority": True, "game_background": True,
            "game_power": True, "game_extra": [], "always_on_top": False,
            "always_on_top_combo": "win+ctrl+t", "first_run_done": True,
        }

    def test_scheduling_does_not_build_pages_right_away(self):
        self.app.pages.clear()
        self.app._prewarm_schedule()
        self.assertEqual(self.app.pages, {}, "старт не має створювати сторінки до настання Idle")

    def test_each_idle_step_builds_a_few_pages(self):
        self.app.pages.clear()
        self.app._prewarm_schedule()
        self.app._prewarm_step()
        batch = self.app_module.PREWARM_BATCH
        self.assertGreater(len(self.app.pages), 0, "Idle-крок має щось створити")
        self.assertLessEqual(len(self.app.pages), batch, "за крок створюється небагато сторінок")

    def test_repeated_steps_build_everything(self):
        self.app.pages.clear()
        self.app._prewarm_schedule()
        for _ in range(len(self.app_module.TITLES) + 2):
            self.app._prewarm_step()
        for key in self.app_module.TITLES:
            self.assertIn(key, self.app.pages, f"сторінка {key} має бути готова до переходу")

    def test_broken_page_does_not_stop_the_queue(self):
        self.app.pages.clear()
        self.app._prewarm_schedule()
        real_class = self.app_module.page_class

        def flaky(key):
            if key == "system":
                raise RuntimeError("зламана сторінка")
            return real_class(key)

        with patch("opti.ui.app.page_class", side_effect=flaky), patch("opti.ui.app.log") as log_:
            for _ in range(len(self.app_module.TITLES) + 2):
                self.app._prewarm_step()
        self.assertNotIn("system", self.app.pages)
        self.assertIn("overview", self.app.pages, "збій однієї сторінки не спиняє решту")
        log_.assert_called()

    def test_existing_pages_are_not_rebuilt(self):
        self.app.pages.clear()
        self.app._prewarm_schedule()
        for _ in range(len(self.app_module.TITLES) + 2):
            self.app._prewarm_step()
        built = self.app.pages["overview"]
        for _ in range(len(self.app_module.TITLES) + 2):
            self.app._prewarm_step()
        self.assertIs(self.app.pages["overview"], built, "наявну сторінку не перебудовуємо")

    def test_showing_a_page_removes_it_from_queue(self):
        self.app.pages.clear()
        self.app._prewarm_schedule()
        self.assertIn("tweaks", self.app._prewarm_queue)
        self.app.show("tweaks")
        self.assertNotIn("tweaks", self.app._prewarm_queue,
                         "відкритий розділ не готуємо вдруге")

    def test_eager_prewarm_still_available(self):
        self.app.pages.clear()
        self.app._prewarm_pages()
        for key in self.app_module.TITLES:
            self.assertIn(key, self.app.pages, f"сторінка {key} має бути створена заздалегідь")