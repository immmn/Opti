import os, sys, unittest
from unittest.mock import patch, MagicMock
sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from tests import tkshare
from tests.isolation import redirect_user_data


class FakeTweak:
    def __init__(self, tid, category="perf", admin=False, recommended=False):
        self.id = tid
        self.category = category
        self.admin = admin
        self.localized_name = tid
        self.localized_desc = tid + " desc"
        self.note = None
    def is_applied(self, ctx):
        return False
    def available(self, ctx):
        return (True, "")
    def description(self, ctx):
        return self.localized_desc
    def is_recommended(self, ctx):
        return False


class TweaksPageTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        redirect_user_data()
        from opti.ui import widgets as w
        w.apply_theme(w.DARK)
        cls.root = tkshare.shared_root()

    @classmethod
    def tearDownClass(cls):
        tkshare.destroy_shared()

    def _make(self):
        from opti.ui import app as app_module
        from unittest.mock import patch
        with patch("tkinter.Tk", return_value=self.root):
            app = app_module.App(start_page="overview", hidden=True)
        app.admin = True
        cats = ["perf"]
        tweaks = [FakeTweak("t1", recommended=True), FakeTweak("t2", admin=True)]
        with patch("opti.ui.page_tweaks.TWEAKS", tweaks), \
             patch("opti.ui.page_tweaks.CATEGORY_ORDER", cats), \
             patch("opti.ui.page_tweaks.CATEGORY_STYLE", {"perf": ("speed", "blue", "cat.sub.perf")}), \
             patch("opti.ui.page_tweaks.PROFILES", {}):
            from opti.ui import page_tweaks
            page = page_tweaks.TweaksPage(self.root, app)
            states = [(t, t.is_applied(app.ctx), t.available(app.ctx), t.description(app.ctx), t.is_recommended(app.ctx)) for t in tweaks]
            page._render(states)
        return app, page

    def test_counts_and_buttons(self):
        app, page = self._make()
        self.assertEqual(len(page.applied), 2)
        self.assertFalse(page.apply_btn.enabled)
        self.assertFalse(page.reset_btn.enabled)
        # toggle defaults false
        self.assertFalse(page.vars["t1"].get())
        self.assertFalse(page.vars["t2"].get())


if __name__ == "__main__":
    unittest.main()
