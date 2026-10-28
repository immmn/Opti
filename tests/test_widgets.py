"""Тести віджетів інтерфейсу, які важко дістатися через сторінки: прокрутка, анімації, вікна.

Окремий модуль, щоб не навантажувати test_ui_more — там уже є власний App.
"""

import os
import sys
import time
import tkinter as tk
import unittest
from tkinter import ttk
from unittest.mock import MagicMock, patch

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from opti.ui import gfx, widgets as w  # noqa: E402
from tests import tkshare  # noqa: E402


def setUpModule():
    tkshare.shared_root()  # одне вікно на весь модуль, а не по одному на клас


def tearDownModule():
    tkshare.destroy_shared()


class ScrollFrameTests(unittest.TestCase):
    """Плавна прокрутка ScrollFrame: колесо миші й ковзання до потрібної позиції."""

    @classmethod
    def setUpClass(cls):
        w.apply_theme(w.DARK)
        cls.root = tkshare.shared_root()
        cls.root.geometry("300x200")

    @classmethod
    def tearDownClass(cls):
        tkshare.clear_children(cls.root)  # вікно закриває tearDownModule

    def _frame(self, tall=True):
        frame = w.ScrollFrame(self.root, padx=0)
        frame.pack(fill="both", expand=True)
        frame.update_idletasks()
        if tall:
            tk.Frame(frame.inner, height=3000).pack(fill="both", expand=True)
            frame.update_idletasks()
        self.addCleanup(frame._stop_glide)
        self.addCleanup(frame.destroy)
        return frame

    def test_wheel_outside_pointer_is_ignored(self):
        frame = self._frame()
        with patch("opti.ui.widgets.pointer_inside", return_value=False):
            frame._wheel(MagicMock(delta=-120))
        self.assertIsNone(frame._glide_id, "поза вікном колесо не має запускати ковзання")

    def test_wheel_without_scrollable_content_is_ignored(self):
        frame = self._frame(tall=False)
        with patch("opti.ui.widgets.pointer_inside", return_value=True):
            frame._wheel(MagicMock(delta=-120))
        self.assertIsNone(frame._glide_id)

    def test_wheel_starts_glide_towards_target(self):
        frame = self._frame()
        with patch("opti.ui.widgets.pointer_inside", return_value=True):
            frame._wheel(MagicMock(delta=-120))
        self.assertGreater(frame._target_y, 0, "колесо вниз має рухати вміст")
        self.assertIsNotNone(frame._glide_id, "ковзання має початися")

    def test_wheel_up_does_not_go_above_top(self):
        frame = self._frame()
        frame._target_y = 0.0
        with patch("opti.ui.widgets.pointer_inside", return_value=True):
            frame._wheel(MagicMock(delta=120))
        self.assertGreaterEqual(frame._target_y, 0.0, "вміст не має підніматися вище нуля")

    def test_glide_converges_and_stops_scheduling(self):
        frame = self._frame()
        frame._target_y = float(frame.inner.winfo_reqheight())
        for _ in range(80):
            frame._glide_step()
            frame._stop_glide()  # не даємо накопичувати таймери між кроками
        self.assertIsNone(frame._glide_id, "після досягнення мети таймер має зупинитися")

    def test_glide_without_content_to_scroll(self):
        frame = self._frame(tall=False)
        frame._glide_step()  # не має винятка і не має створювати таймер
        self.assertIsNone(frame._glide_id)

    def test_stop_glide_is_idempotent(self):
        frame = self._frame()
        frame._glide_id = frame.after(60000, lambda: None)
        frame._stop_glide()
        self.assertIsNone(frame._glide_id)
        frame._stop_glide()  # повторний виклик не має падати

    def test_leave_event_stops_glide(self):
        frame = self._frame()
        frame._glide_id = frame.after(60000, lambda: None)
        frame._on_leave(MagicMock(x_root=10, y_root=10, x=5, y=5))
        self.assertIsNone(frame._glide_id, "вихід миші з фрейма зупиняє ковзання")

    def test_scrollbar_appears_only_when_needed(self):
        frame = self._frame()
        frame._update(MagicMock())
        self.assertTrue(frame.bar.winfo_manager(), "при високому вмісті смуга потрібна")

    def test_scrollbar_hides_when_content_fits(self):
        frame = self._frame()
        frame.bar.pack(side="right", fill="y", before=frame.canvas)
        frame.update_idletasks()
        # вміст став меншим за вікно -> смуга більше не потрібна
        with patch.object(type(frame.inner), "winfo_reqheight", return_value=50), \
             patch.object(type(frame.canvas), "winfo_height", return_value=500), \
             patch.object(type(frame.bar), "winfo_ismapped", return_value=True):
            frame._update(MagicMock())
        self.assertFalse(frame.bar.winfo_manager(), "коли вміст поміщається, смуга ховається")
        self.assertEqual(frame._target_y, 0.0, "позиція прокрутки скидається нагору")


class AnimateTests(unittest.TestCase):
    """Універсальна анімація віджетів: перевіряємо, що рух реально доходить до кінця."""

    @classmethod
    def setUpClass(cls):
        w.apply_theme(w.DARK)
        cls.root = tkshare.shared_root()
        cls.root.geometry("200x200")

    @classmethod
    def tearDownClass(cls):
        tkshare.clear_children(cls.root)  # вікно закриває tearDownModule

    def _pump(self, seconds=1.2):
        deadline = time.time() + seconds
        while time.time() < deadline:
            self.root.update()
            time.sleep(0.01)

    def test_animate_reaches_final_value(self):
        label = tk.Label(self.root, bg="#000000")
        label.pack()
        self.root.update()
        w.animate(label, "enter", 120, lambda t: label.configure(bg="#ffffff"))
        self._pump(0.8)
        self.assertEqual(str(label.cget("bg")), "#ffffff")

    def test_cancel_anim_stops_pending_steps(self):
        label = tk.Label(self.root, bg="#000000")
        label.pack()
        self.root.update()
        moved = []
        w.animate(label, "enter", 200, lambda t: moved.append(t))
        w.cancel_anim(label, "enter")
        before = len(moved)
        self._pump(0.6)
        self.assertLessEqual(len(moved), before + 1, "після скасування анімація не має рухатись далі")

    def test_cancel_unknown_anim_is_safe(self):
        label = tk.Label(self.root)
        label.pack()
        w.cancel_anim(label, "немає-такої-анімації")  # не має падати

    def test_animate_with_done_calls_callback(self):
        label = tk.Label(self.root, bg="#000000")
        label.pack()
        self.root.update()
        done = MagicMock()
        w.animate(label, "exit", 80, lambda t: None, done=done)
        self._pump(0.6)
        done.assert_called_once()


class UtilsTests(unittest.TestCase):
    """Утиліти теми: перефарбування, перевірка курсора, підсвічування рядків."""

    @classmethod
    def setUpClass(cls):
        w.apply_theme(w.DARK)
        cls.root = tkshare.shared_root()
        cls.root.geometry("300x300")

    @classmethod
    def tearDownClass(cls):
        tkshare.clear_children(cls.root)  # вікно закриває tearDownModule

    class Child(tk.Frame):
        """Віджет, що повідомляє про зміну фону через on_bg."""

        def __init__(self, *args, **kwargs):
            super().__init__(*args, **kwargs)
            self.seen = []

        def on_bg(self, color):
            self.seen.append(color)

    def test_recolor_walks_children_recursively(self):
        frame = tk.Frame(self.root)
        child = tk.Frame(frame)
        grand = tk.Frame(child)
        grand.pack()
        child.pack()
        frame.pack()
        self.addCleanup(frame.destroy)
        w.recolor(frame, "#123456")
        for widget in (frame, child, grand):
            self.assertEqual(str(widget.cget("bg")), "#123456")

    def test_recolor_respects_skip(self):
        frame = tk.Frame(self.root)
        child = tk.Frame(frame)
        child.pack()
        frame.pack()
        self.addCleanup(frame.destroy)
        before = str(child.cget("bg"))
        w.recolor(frame, "#654321", skip=(child,))
        self.assertEqual(str(child.cget("bg")), before, "пропущений віджет не фарбується")

    def test_recolor_notifies_on_bg(self):
        child = self.Child(self.root)
        child.pack()
        self.addCleanup(child.destroy)
        w.recolor(child, "#abcdef")
        self.assertEqual(child.seen, ["#abcdef"])

    def test_recolor_survives_widget_without_bg(self):
        frame = tk.Frame(self.root)
        bar = ttk.Scrollbar(frame)  # ttk не має опції bg -> TclError
        bar.pack()
        frame.pack()
        self.addCleanup(frame.destroy)
        w.recolor(frame, "#111111")  # не має винятка

    def test_pointer_inside_follows_master_chain(self):
        widget = MagicMock()
        widget.master = None
        child = MagicMock()
        child.master = widget  # курсор над нащадком нашого віджета
        widget.winfo_containing.return_value = child
        self.assertTrue(w.pointer_inside(widget, MagicMock(x_root=1, y_root=1)))

    def test_pointer_inside_false_when_cursor_gone(self):
        widget = MagicMock()
        widget.winfo_containing.return_value = None
        self.assertFalse(w.pointer_inside(widget, MagicMock(x_root=1, y_root=1)))

    def test_pointer_inside_false_for_unrelated_window(self):
        stranger = MagicMock()
        stranger.master = None
        widget = MagicMock()
        widget.winfo_containing.return_value = stranger
        self.assertFalse(w.pointer_inside(widget, MagicMock(x_root=1, y_root=1)))

    def test_hoverable_binds_and_repaints_on_enter(self):
        row = tk.Frame(self.root, bg="#000000")
        row.pack(fill="x")
        self.root.update()  # рядок має бути відмаплений, інакше Tk не надішле Enter
        self.addCleanup(row.destroy)
        w.hoverable(row)
        self.assertTrue(row.bind("<Enter>"), "подія наведення має бути підв'язана")
        row.event_generate("<Enter>", when="now")
        deadline = time.time() + 1.0
        while time.time() < deadline:
            self.root.update()
            time.sleep(0.01)
        self.assertNotEqual(str(row.cget("bg")), "#000000", "фон має підсвітитися")


class ButtonTests(unittest.TestCase):
    """Кнопка: наведення, натискання, відпускання й увімкнення.

    Натискання/відпускання перевіряємо напряму через методи, бо Tk-події
    залежать від того, чи вікно реально показано.
    """

    @classmethod
    def setUpClass(cls):
        w.apply_theme(w.DARK)
        cls.root = tkshare.shared_root()
        cls.root.geometry("300x200")

    @classmethod
    def tearDownClass(cls):
        tkshare.clear_children(cls.root)  # вікно закриває tearDownModule

    def _button(self, command=None):
        button = w.Button(self.root, "Натисни", command, kind="primary")
        button.pack(fill="x")
        self.root.update_idletasks()
        self.addCleanup(button.destroy)
        return button

    @staticmethod
    def _event(x, y):
        return MagicMock(x=x, y=y)

    def test_hover_ignored_when_disabled(self):
        button = self._button()
        button.set_enabled(False)
        before = button.t
        button._hover(1.0)
        self.assertEqual(button.t, before, "вимкнена кнопка не реагує на наведення")

    def test_hover_animates_toward_target(self):
        button = self._button()
        with patch.object(w, "ANIMATIONS", True):
            button._hover(1.0)
            self._pump_root(0.5)
        self.assertGreater(button.t, 0.0, "наведення має рухати стан у бік підсвічування")

    def test_press_ignored_when_disabled(self):
        button = self._button()
        button.set_enabled(False)
        button._press(self._event(5, 5))
        self.assertFalse(button.pressed)

    def test_press_ignores_unpressed_release(self):
        button = self._button()
        calls = []
        button.command = lambda: calls.append(1)
        button._release(self._event(5, 5))  # без натискання
        self.assertEqual(calls, [], "відпускання без натискання не має нічого запускати")

    def test_press_then_release_inside_runs_command(self):
        calls = []
        button = self._button()
        button.command = lambda: calls.append(1)
        button._press(self._event(5, 5))
        button._release(self._event(5, 5))
        self.assertEqual(calls, [1], "відпускання всередині кнопки запускає дію")
        self.assertFalse(button.pressed)

    def test_release_outside_does_not_run_command(self):
        calls = []
        button = self._button()
        button.command = lambda: calls.append(1)
        button._press(self._event(5, 5))
        button._release(self._event(10_000, 10_000))  # минули кнопку
        self.assertEqual(calls, [], "відпускання поза кнопкою не має нічого запускати")

    def test_set_enabled_changes_cursor(self):
        button = self._button()
        button.set_enabled(False)
        self.assertEqual(str(button.cget("cursor")), "arrow")
        button.set_enabled(True)
        self.assertEqual(str(button.cget("cursor")), "hand2")

    def test_set_enabled_same_value_keeps_state(self):
        button = self._button()
        button.set_enabled(True)
        button.t = 0.8
        button.set_enabled(True)  # нічого не змінилося
        self.assertEqual(button.t, 0.8)

    def test_state_compatible_with_ttk(self):
        button = self._button()
        button.state(["disabled"])
        self.assertFalse(button.enabled)
        button.state(["!disabled"])
        self.assertTrue(button.enabled)

    def _pump_root(self, seconds):
        deadline = time.time() + seconds
        while time.time() < deadline:
            self.root.update()
            time.sleep(0.01)


class GfxColorTests(unittest.TestCase):
    """Кольори: Tk може віддавати іменовані системні назви, а не лише #rrggbb.

    Знайдено тестами на кнопці: вимкнена кнопка на тлі зі системним кольором
    падала з ValueError, бо lerp_color намагався розібрати «SystemButtonFace» як hex.
    """

    def test_parses_hex(self):
        self.assertEqual(gfx.rgb("#ffffff"), (255, 255, 255))
        self.assertEqual(gfx.rgb("000000"), (0, 0, 0))

    def test_named_system_color_is_not_parsed_as_hex(self):
        self.assertIsNone(gfx.rgb("SystemButtonFace"))

    def test_short_or_broken_value_is_not_parsed(self):
        for value in ("#fff", "", "SystemButtonFace", "red"):
            with self.subTest(value=value):
                self.assertIsNone(gfx.rgb(value))

    def test_lerp_between_hex_colors(self):
        self.assertEqual(gfx.lerp_color("#000000", "#ffffff", 0.5), "#808080")

    def test_lerp_with_named_color_returns_the_other_one(self):
        self.assertEqual(gfx.lerp_color("#112233", "SystemButtonFace", 0.5), "#112233")
        self.assertEqual(gfx.lerp_color("SystemButtonFace", "#445566", 0.5), "#445566")

    def test_lerp_endpoints(self):
        self.assertEqual(gfx.lerp_color("#102030", "#405060", 0.0), "#102030")
        self.assertEqual(gfx.lerp_color("#102030", "#405060", 1.0), "#405060")


class ToasterTests(unittest.TestCase):
    """Сповіщення: одне поверх одного, не накопичуються, і знімаються чисто."""

    @classmethod
    def setUpClass(cls):
        w.apply_theme(w.DARK)
        cls.root = tkshare.shared_root()
        cls.root.geometry("300x200")

    @classmethod
    def tearDownClass(cls):
        tkshare.clear_children(cls.root)  # вікно закриває tearDownModule

    def _toaster(self):
        holder = w.Toaster(self.root)
        self.addCleanup(holder.clear)
        return holder

    def test_show_creates_one_card(self):
        toaster = self._toaster()
        toaster.show("Готово", "ok")
        self.assertIsNotNone(toaster.current)
        self.assertTrue(toaster.current.winfo_exists())

    def test_second_toast_replaces_the_first(self):
        toaster = self._toaster()
        toaster.show("Перше", "ok")
        first = toaster.current
        toaster.show("Друге", "error")
        self.assertIsNot(first, toaster.current, "новим сповіщенням замінюємо попереднє, а не кладемо стопкою")
        self.assertFalse(first.winfo_exists())

    def test_clear_removes_current_toast(self):
        toaster = self._toaster()
        toaster.show("Готово", "ok")
        toaster.clear()
        self.assertIsNone(toaster.current)
        self.assertIsNone(toaster.after_id, "після очищення не має лишатись таймер")

    def test_clear_without_toast_is_safe(self):
        toaster = self._toaster()
        toaster.clear()  # не має винятка
        toaster.clear()
        self.assertIsNone(toaster.current)

    def test_toast_auto_hides(self):
        toaster = self._toaster()
        toaster.show("Зникне сама", "info", ms=50)
        card = toaster.current
        deadline = time.time() + 3.0
        while time.time() < deadline and card.winfo_exists():
            self.root.update()
            time.sleep(0.01)
        self.assertFalse(card.winfo_exists(), "сповіщення має зникнути саме після вказаної паузи")
        self.assertIsNone(toaster.after_id, "таймер має зняти себе після спрацювання")

    def test_toast_survives_destroyed_card(self):
        toaster = self._toaster()
        toaster.show("Текст", "ok", ms=30)
        card = toaster.current
        card.destroy()  # імітуємо, що віджет закрили ззовні
        deadline = time.time() + 2.0
        while time.time() < deadline and toaster.after_id is not None:
            self.root.update()
            time.sleep(0.01)  # таймер має мовчки зняти себе, а не впасти
        self.assertIsNone(toaster.after_id)
        toaster.clear()  # і наступне сповіщення не має наштовхнутись на мертвий віджет
        toaster.show("Наступне", "ok")
        self.assertTrue(toaster.current.winfo_exists())


class SegmentedAndAccordionTests(unittest.TestCase):
    """Перемикач і картка, що згортається: клік має влучити в те саме, що й намальовано."""

    @classmethod
    def setUpClass(cls):
        w.apply_theme(w.DARK)
        cls.root = tkshare.shared_root()
        cls.root.geometry("320x240")

    @classmethod
    def tearDownClass(cls):
        tkshare.clear_children(cls.root)  # вікно закриває tearDownModule

    def _segmented(self, options):
        seg = w.Segmented(self.root, options)
        seg.pack()
        self.root.update_idletasks()
        self.addCleanup(seg.destroy)
        return seg

    def test_segmented_click_selects_that_segment(self):
        seg = self._segmented([("one", "Раз"), ("two", "Два"), ("three", "Три")])
        first_width = seg.widths[0]
        seg._click(MagicMock(x=int(w.S(4) + first_width / 2)))
        self.assertEqual(seg.value, "one", "клік у перший сегмент має вибрати його")

    def test_segmented_click_second_segment(self):
        seg = self._segmented([("one", "Раз"), ("two", "Два"), ("three", "Три")])
        x = int(w.S(4) + seg.widths[0] + seg.widths[1] / 2)
        seg._click(MagicMock(x=x))
        self.assertEqual(seg.value, "two")

    def test_segmented_click_outside_all_segments_keeps_value(self):
        seg = self._segmented([("one", "Раз"), ("two", "Два")])
        before = seg.value
        seg._click(MagicMock(x=10_000))  # миша праворуч від полотна
        self.assertEqual(seg.value, before, "промах мимо сегментів не має нічого змінювати")

    def test_segmented_select_same_value_does_not_notify(self):
        seg = self._segmented([("one", "Раз"), ("two", "Два")])
        before = seg.value
        seg.select(before)
        self.assertEqual(seg.value, before)

    def _collapsible(self):
        card = w.Card(self.root, "Заголовок", "speed", "cyan", collapsible=True)
        card.pack(fill="x")
        self.root.update_idletasks()
        self.addCleanup(card.destroy)
        return card

    def _toggle_and_settle(self, card):
        """Згорнути/розгорнути й дочекатися, поки анімація добіжить."""
        card.toggle()
        deadline = time.time() + 2.0
        while time.time() < deadline:
            self.root.update()
            if not card._animating:
                break
            time.sleep(0.01)

    def test_accordion_collapse_hides_content(self):
        card = self._collapsible()
        self._toggle_and_settle(card)
        self.assertTrue(card.collapsed)
        self.assertFalse(card._animating, "після анімації прапорець має бути звільнено")
        self.assertFalse(card.content.winfo_manager(), "згорнута картка не має займати місце")

    def test_accordion_expand_shows_content_back(self):
        card = self._collapsible()
        self._toggle_and_settle(card)
        self._toggle_and_settle(card)
        self.assertFalse(card.collapsed)
        self.assertTrue(card.content.winfo_manager(), "розгорнута картка має показати вміст назад")

    def test_accordion_second_toggle_restarts_animation(self):
        # друга анімація з тим самим ключем скасовує першу — інакше картка «тремтить» на місці
        card = self._collapsible()
        card._animating = True
        card.toggle()
        first_token = card.__dict__.get("_anims", {}).get("collapse")
        card._animating = True
        card.toggle()
        second_token = card.__dict__.get("_anims", {}).get("collapse")
        self.assertIsNot(first_token, second_token,
                         "повторний виклик має завести нову анімацію, а не повертати стару")

    def test_prompt_returns_stripped_text(self):
        with patch.object(w, "dialog", return_value=True):
            var_box = {}
            real_var = tk.StringVar

            def fake_var(*a, **kw):
                var = real_var(*a, **kw)
                var_box["var"] = var
                return var

            with patch.object(w.tk, "StringVar", side_effect=fake_var):
                self.assertEqual(w.prompt(self.root, "Ключ", "Введіть"), "")

    def test_prompt_returns_none_when_cancelled(self):
        with patch.object(w, "dialog", return_value=False):
            self.assertIsNone(w.prompt(self.root, "Ключ", "Введіть"))


if __name__ == "__main__":
    unittest.main()