"""Тести кешу шрифтів (opti/ui/widgets.py).

Кеш існує, щоб не створювати новий tkfont.Font на кожне вимірювання тексту.
Ці тести перевіряють, що кеш не ламає вимірювання й не залишає застарілих
записів, коли змінюються шрифти або вікно.
"""

import os
import sys
import tkinter as tk
import tkinter.font as tkfont
import unittest
from unittest.mock import patch

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from opti.ui import widgets as w  # noqa: E402


class FontCacheTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.root = tk.Tk()
        cls.root.withdraw()
        w.setup(cls.root)

    @classmethod
    def tearDownClass(cls):
        try:
            cls.root.destroy()
        except Exception:
            pass

    def setUp(self):
        w.clear_font_cache()

    def test_measure_matches_plain_tkfont(self):
        # Вимірювання через кеш має давати те саме, що й без нього.
        import tkinter.font as tkfont
        for font in ((w.DISPLAY, 9), (w.FONT, 10), (w.ICON_FONT, 12)):
            for text in ("", "текст", "Довгий текст для вимірювання 1234567890"):
                expected = tkfont.Font(font=font).measure(text)
                self.assertEqual(w._measure(text, font), expected,
                                 "шрифт %r, текст %r" % (font, text))

    def test_same_font_object_is_reused(self):
        a = w._font((w.DISPLAY, 9))
        b = w._font((w.DISPLAY, 9))
        self.assertIs(a, b)

    def test_different_size_gives_different_object(self):
        a = w._font((w.DISPLAY, 9))
        b = w._font((w.DISPLAY, 10))
        self.assertIsNot(a, b)

    def test_key_includes_weight_and_slant(self):
        # Ключ має вміщувати все, що впливає на метрики.
        base = w._font((w.DISPLAY, 9))
        bold = w._font((w.DISPLAY, 9, "bold"))
        italic = w._font((w.DISPLAY, 9, "italic"))
        self.assertIsNot(base, bold)
        self.assertIsNot(base, italic)
        self.assertIsNot(bold, italic)

    def test_language_change_does_not_invalidate_fonts(self):
        # Мова змінює лише текст, а не шрифти: кеш має лишатися дійсним,
        # і вимірювання — тим самим.
        from opti import i18n
        font = w._font((w.DISPLAY, 9))
        before = w._measure("текст", (w.DISPLAY, 9))
        try:
            i18n.set_language("en")
            self.assertIs(w._font((w.DISPLAY, 9)), font)
            self.assertEqual(w._measure("текст", (w.DISPLAY, 9)), before)
        finally:
            i18n.set_language("uk")

    def test_theme_change_clears_cache(self):
        # Зміна теми скидає кеш явно, тож застарілих записів не лишається.
        w._font((w.DISPLAY, 9))
        self.assertTrue(w._font_cache)
        w.apply_theme("light")
        self.assertFalse(w._font_cache)
        w.apply_theme("dark")

    def test_different_family_gives_different_object(self):
        a = w._font((w.DISPLAY, 9))
        b = w._font((w.FONT, 9))
        self.assertIsNot(a, b)

    def test_cache_is_cleared_explicitly(self):
        w._font((w.DISPLAY, 9))
        self.assertTrue(w._font_cache)
        w.clear_font_cache()
        self.assertFalse(w._font_cache)

    def test_cache_survives_new_root(self):
        # Для іншого вікна (іншого Tcl-інтерпретатора) попередні шрифти недійсні,
        # тож кеш має скинутися сам. Другий Tk() у цьому середовищі не піднімається,
        # тож імітуємо зміну інтерпретатора підміною вікна з реальним root.
        first = w._font((w.DISPLAY, 9), self.root)
        self.assertIs(w._font((w.DISPLAY, 9), self.root), first)
        self.assertTrue(w._font_cache)

        class OtherRoot:
            """Вікно з іншим інтерпретатором."""

            def __init__(self, real):
                self._real = real

            @property
            def tk(self):
                return "інший інтерпретатор"

            def __getattr__(self, name):
                return getattr(self._real, name)

        # інтерпретатор інший -> кеш скидається -> шрифт створюється заново
        w._font_cache[(w.DISPLAY, 9)] = first
        with patch.object(tkfont, "Font") as mock_font:
            second = w._font((w.DISPLAY, 9), OtherRoot(self.root))
        self.assertIsNot(second, first)
        self.assertTrue(mock_font.called)

    def test_widgets_use_cache(self):
        # Кнопка й мітка вимірюють текст через кеш, а не створюють шрифт щоразу.
        btn = w.Button(self.root, "Кнопка", icon="refresh")
        try:
            w.clear_font_cache()
            btn.set_text("Інший текст")
            self.assertTrue(w._font_cache)
        finally:
            btn.destroy()

    def test_chip_uses_cache(self):
        chip = w.Chip(self.root, "текст", "ok")
        try:
            w.clear_font_cache()
            chip.set("новий", "warn")
            self.assertTrue(w._font_cache)
        finally:
            chip.destroy()


if __name__ == "__main__":
    unittest.main()
