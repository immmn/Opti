import os, sys, unittest
sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from tests import tkshare
from tests.isolation import redirect_user_data


class PageAliasTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        redirect_user_data()

    def _make_app(self):
        from opti.ui import app as app_module
        a = app_module.App.__new__(app_module.App)
        # minimal init not needed; use real constructor with hidden
        return app_module.App(start_page="overview", hidden=True)

    def test_alias_history_opens_settings_tab(self):
        app = self._make_app()
        app.show("history")
        self.assertEqual(app.current, "settings")
        self.assertEqual(app.pages["settings"]._current_tab, "history")
        app.quit()

    def test_alias_drivers_opens_system_tab(self):
        app = self._make_app()
        app.show("drivers")
        self.assertEqual(app.current, "system")
        self.assertEqual(app.pages["system"]._current_tab, "drivers")
        app.quit()

    def test_stale_last_page_history_opens_settings(self):
        app = self._make_app()
        app.show("history")
        self.assertEqual(app.current, "settings")
        app.quit()

    def test_alias_look_opens_settings_tab(self):
        app = self._make_app()
        app.show("look")
        self.assertEqual(app.current, "settings")
        self.assertEqual(app.pages["settings"]._current_tab, "look")
        app.quit()

    def test_alias_drivers_opens_system_tab(self):
        # duplicate guard
        app = self._make_app()
        app.show("drivers")
        self.assertEqual(app.current, "system")
        self.assertEqual(app.pages["system"]._current_tab, "drivers")
        app.quit()

    def test_palette_has_no_dead_merged_entries(self):
        from opti.ui import palette
        app = self._make_app()
        keys = [item[5] for item in palette.commands(app)]
        for dead in ("history", "look", "drivers"):
            self.assertNotIn(dead, keys, f"палітра містить мертвий ключ {dead}")
        app.quit()

    def test_stale_last_page_look_opens_settings(self):
        app = self._make_app()
        app.show("look")
        self.assertEqual(app.current, "settings")
        app.quit()

    def test_stale_last_page_drivers_opens_system(self):
        app = self._make_app()
        app.show("drivers")
        self.assertEqual(app.current, "system")
        app.quit()


if __name__ == "__main__":
    unittest.main()
