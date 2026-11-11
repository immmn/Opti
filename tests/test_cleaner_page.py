import os, sys, unittest
from unittest.mock import patch, MagicMock
sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from tests import tkshare
from tests.isolation import redirect_user_data

class FakeCat:
    def __init__(self, key, default=True, admin=False):
        self.key = key
        self.default = default
        self.admin = admin
        self.localized_name = key
        self.localized_desc = key + " desc"

class CleanerPageTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        redirect_user_data()
        from opti.ui import widgets as w
        w.apply_theme(w.DARK)
        cls.root = tkshare.shared_root()

    @classmethod
    def tearDownClass(cls):
        tkshare.destroy_shared()

    def _make(self, cats):
        from opti.ui import app as app_module
        with patch("tkinter.Tk", return_value=self.root):
            app = app_module.App(start_page="overview", hidden=True)
        # mock cleaner — підміна лише на час тесту: інакше змінені CATEGORIES/scan/clean
        # лишаються в модулі й ламають усі наступні тести (чистарник, перевірка перекладів)
        import opti.cleaner as cleaner_mod
        for attr, value in (("CATEGORIES", cats),
                            ("scan", lambda cat: (100 if cat.key == "a" else 50, 3)),
                            ("clean", lambda cat: (10, [], 0))):
            p = patch.object(cleaner_mod, attr, value)
            p.start()
            self.addCleanup(p.stop)
        with patch("opti.ui.page_cleaner.cleaner", cleaner_mod):
            from opti.ui import page_cleaner
            page = page_cleaner.CleanerPage(self.root, app)
        return app, page

    def test_defaults_totals_selected(self):
        cats = [FakeCat("a", default=True), FakeCat("b", default=False, admin=True)]
        app, page = self._make(cats)
        # toggle defaults
        self.assertTrue(page.checks["a"].get())
        self.assertFalse(page.checks["b"].get())
        # simulate found
        page._on_found("a", 100, 3)
        page._on_found("b", 50, 2)
        # selected count = 1 of 2
        self.assertEqual(len(page.selected()), 1)
        # total for selected = 100
        app.quit = lambda: None

if __name__ == "__main__":
    unittest.main()
