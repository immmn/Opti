"""Перевірка інтерфейсу: усі сторінки, теми, палітра, майстер, діалоги.

Нічого в системі не змінюється: натискаються лише безпечні елементи, вікна закриваються без застосування.
Налаштування й історія під час тестів не зберігаються на диск.
"""

import os
import sys
import tempfile
import time
import tkinter as tk
import unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from opti.ui import app as app_module  # noqa: E402
from opti.ui.app import PAGES, App  # noqa: E402


def pump(app, seconds, until=None):
    end = time.time() + seconds
    # перевірити відразу — уникає зайвого update(), якщо умова вже true
    if until and until():
        return True
    while time.time() < end:
        app.root.update()
        if until and until():
            return True
        time.sleep(0.02)
    return False


class UiTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        # тести не чіпають справжні налаштування й історію та не показують трей
        orig_settings, orig_history = app_module.Settings, app_module.History
        cls._orig_heal = app_module.settings_module.heal_autostart
        app_module.Settings = lambda: _memory_settings(orig_settings)
        app_module.History = lambda: orig_history(path="")
        app_module.settings_module.heal_autostart = lambda reg, settings: None  # тести не пишуть у реєстр
        cls.app = App("overview", hidden=True)
        cls.app.stop_tray()
        app_module.Settings, app_module.History = orig_settings, orig_history

    @classmethod
    def tearDownClass(cls):
        app_module.settings_module.heal_autostart = cls._orig_heal
        cls.app.root.destroy()

    def test_all_pages_open(self):
        for key, *_ in PAGES:
            self.app.show(key)
            # очікуємо, поки сторінка стане поточною (transition миттєвий, без анімації)
            pump(self.app, 1.0, until=lambda k=key: self.app.current == k)
            self.assertEqual(self.app.current, key)

    def test_tweaks_summary_and_profiles(self):
        self.app.show("tweaks")
        page = self.app.pages["tweaks"]
        self.assertTrue(pump(self.app, 20, lambda: bool(page.applied)), "стан оптимізацій не завантажився")
        page.reset_choice()
        self.assertEqual(page.changes(), [])
        tid = next(t for t, ok in page.available.items() if ok)
        page.vars[tid].set(not page.applied[tid])
        self.assertEqual(len(page.changes()), 1)
        self.assertIn("Буде змінено", page.summary.get())
        self.assertTrue(page.apply_btn.enabled)
        page.select_profile("max")
        self.assertEqual(page.selected_profile, "max")
        page.reset_choice()
        self.assertEqual(page.changes(), [])

    def test_apps_page_sets_and_selection(self):
        self.app.show("apps")
        page = self.app.pages["apps"]
        self.assertTrue(pump(self.app, 90, lambda: page.loaded and page.loading == 0), "програми не завантажилися")
        # вибір лише вмикає кнопку — нічого не встановлюється
        if page.app_vars:
            for key, *_ in __import__("opti.apps", fromlist=["SETS"]).SETS:
                page.select_set(key)
            pump(self.app, 0.1)
            self.assertTrue(page.install_btn.enabled)
            page.clear_selection()
            pump(self.app, 0.1)
            self.assertFalse(page.install_btn.enabled)

    def test_drivers_display_look_pages_load(self):
        self.app.show("drivers")
        page = self.app.pages["system"]._tab_pages["drivers"]
        self.assertTrue(pump(self.app, 60, lambda: not page.spinner.running), "drivers не завантажилась")
        self.assertTrue(page.box.winfo_children())
        self.app.show("display")
        page = self.app.pages["display"]
        self.assertTrue(pump(self.app, 60, lambda: not page.spinner.running), "display не завантажилась")
        self.assertTrue(page.mon_box.winfo_children())
        self.app.show("look")
        # look тепер вкладка settings
        self.assertIn(self.app.pages["settings"]._tab_pages["look"].cur_chip.text, ("стандартні",) + tuple(
            f"✓ {name}" for name, *_ in __import__("opti.cursors", fromlist=["SCHEMES"]).SCHEMES.values()))

    def test_speed_test_card_present(self):
        self.app.show("network")
        page = self.app.pages["network"]
        self.assertEqual(set(page.speedtest), {"down", "up"})
        self.assertTrue(page.speed_btn.enabled)

    def test_startup_lists(self):
        self.app.show("startup")
        page = self.app.pages["startup"]
        self.assertTrue(pump(self.app, 20, lambda: bool(page.items)), "список автозапуску не завантажився")
        self.assertIn("Увімкнено", page.summary_label.cget("text"))
        page._set_tab("tasks")
        self.assertTrue(pump(self.app, 40, lambda: page.tasks_loaded and not page.spinner.running))
        page._set_tab("apps")

    def test_overview_score(self):
        self.app.show("overview")
        page = self.app.pages["overview"]
        self.assertTrue(pump(self.app, 40, lambda: page.info is not None))
        self.assertTrue(page.parts_box.winfo_children())

    def test_disk_old_files_tab(self):
        self.app.show("disk")
        page = self.app.pages["disk"]
        # скануємо тимчасову теку, а не теку «Завантаження» користувача: реальний пошук
        # залежить від навантаження й нестабільний за часом (тест падав під навантаженням)
        with tempfile.TemporaryDirectory() as tmp:
            page.old_folder, page.old_days = tmp, 0
            page.select_tab("old")
            self.assertTrue(pump(self.app, 30, lambda: not page.old_spinner.running),
                            "пошук старих файлів не завершився")
        self.assertTrue(page.old_summary.cget("text"))
        page.select_tab("map")

    def test_animations_do_not_break(self):
        from opti.ui import widgets as w
        self.app.show("overview")
        page = self.app.pages["overview"]
        skeleton = w.Skeleton(page)
        pump(self.app, 0.3)
        skeleton.destroy()
        page.header_tile.pop()
        button = w.Button(page, "Тест", None)
        button._press(type("E", (), {"x": 5, "y": 5})())
        pump(self.app, 0.6)
        self.assertIsNone(button.wave, "хвиля має згаснути")
        button.destroy()

    def test_processes_rows(self):
        self.app.show("processes")
        page = self.app.pages["processes"]
        self.assertTrue(pump(self.app, 10, lambda: page.rows[0].group is not None))

    def test_theme_switch_rebuilds(self):
        s = self.app.settings
        s["theme"] = "light"
        self.app.apply_appearance()
        pump(self.app, 0.3)
        from opti.ui import widgets as w
        self.assertFalse(w.IS_DARK)
        s["theme"] = "dark"
        self.app.apply_appearance()
        self.assertTrue(w.IS_DARK)

    def test_palette_filters(self):
        from opti.ui.palette import CommandPalette
        self.app.root.deiconify()
        try:
            palette = CommandPalette(self.app)
            palette.query.set("днс")
            pump(self.app, 0.2)
            self.assertTrue(palette.visible)
            self.assertTrue(all("днс" in (i[0] + " " + i[5]).lower() for i in palette.visible))
            palette.query.set("щось-неіснуюче")
            pump(self.app, 0.1)
            self.assertEqual(palette.visible, [])
            palette.close()
        finally:
            self.app.root.withdraw()

    def test_wizard_reaches_plan_and_closes(self):
        from opti.ui.wizard import QuickOptimize
        self.app.root.deiconify()
        try:
            wizard = QuickOptimize(self.app)
            self.assertTrue(pump(self.app, 60, lambda: hasattr(wizard, "do_clean")), "аналіз не завершився")
            wizard.close()  # нічого не застосовуємо
        finally:
            self.app.root.withdraw()

    def test_dialog_escape(self):
        from opti.ui import widgets as w
        root = self.app.root
        root.deiconify()

        def press_escape():
            dialogs = [c for c in root.winfo_children() if isinstance(c, tk.Toplevel)]
            if dialogs:
                dialogs[-1].event_generate("<Escape>")
            else:
                root.after(100, press_escape)

        root.after(300, press_escape)
        try:
            self.assertFalse(w.ask(root, "Тест", "Escape має повернути «ні»"))
            self.app.toast("Перевірка", "ok")
        finally:
            root.withdraw()


def _memory_settings(cls):
    s = cls()
    s.path = None  # без запису на диск
    s.data["first_run_done"] = True
    s.data["tray"] = False
    return s


if __name__ == "__main__":
    unittest.main()
