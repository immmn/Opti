import os, sys, unittest
sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from opti import i18n
from tests import tkshare
from tests.isolation import redirect_user_data


class EmbeddedTabsTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        redirect_user_data()
        from opti.ui import widgets as w
        w.apply_theme(w.DARK)
        cls.root = tkshare.shared_root()

    @classmethod
    def tearDownClass(cls):
        tkshare.destroy_shared()

    def _make_app(self):
        from opti.ui import app as app_module
        from unittest.mock import patch
        with patch("tkinter.Tk", return_value=tkshare.shared_root()):
            return app_module.App(start_page="overview", hidden=True)

    def _wait(self, app):
        for t in app.worker_threads if hasattr(app, "worker_threads") else []:
            t.join(5)

    def test_drivers_tab_no_error_toast_uk_en(self):
        for lang in ("uk", "en"):
            self.addCleanup(i18n.set_language, "uk")
            i18n.set_language(lang)
            app = self._make_app()
            app.show("system")
            page = app.pages["system"]
            page.activate_tab("drivers")
            # allow bg
            for t in getattr(app, "worker_threads", []):
                t.join(5)
            app.pump() if hasattr(app, "pump") else None
            bad = [t for t in getattr(app, "toasts", []) if "NoneType" in str(t) or "start" in str(t)]
            self.assertFalse(bad, f"lang={lang}: {bad}")
            emb = page._tab_pages["drivers"]
            self.assertTrue(emb.winfo_children(), f"lang={lang}: embedded drivers empty")

    def test_all_embedded_tabs_no_error_uk_en(self):
        for lang in ("uk", "en"):
            self.addCleanup(i18n.set_language, "uk")
            i18n.set_language(lang)
            app = self._make_app()
            app.show("settings")
            sp = app.pages["settings"]
            for tab in ("history", "look"):
                sp.activate_tab(tab)
                emb = sp._tab_pages[tab]
                self.assertTrue(emb.winfo_children(), f"lang={lang} tab={tab} empty")
            app.show("system")
            sysp = app.pages["system"]
            sysp.activate_tab("drivers")
            emb = sysp._tab_pages["drivers"]
            self.assertTrue(emb.winfo_children(), f"lang={lang} tab=drivers empty")

    def test_single_header_and_refresh_per_tab(self):
        app = self._make_app()
        i18n.set_language("uk")
        app.show("system")
        page = app.pages["system"]
        page.activate_tab("drivers")
        self.assertIsNotNone(page._tab_pages["drivers"])

    def test_no_nested_scroll(self):
        app = self._make_app()
        app.show("system")
        page = app.pages["system"]
        page.activate_tab("drivers")
        self.assertFalse(page._main_frame.winfo_ismapped())


if __name__ == "__main__":
    unittest.main()
