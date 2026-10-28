"""Регресійний тест: сторінка Огляд не має падати на -command у UA-мові."""
import sys
import os
import unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from opti import i18n
from tests import tkshare
from tests.isolation import redirect_user_data
from tests.test_overview_live import _StubApp


class OverviewRecsUkTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        redirect_user_data()
        from opti.ui import widgets as w
        w.apply_theme(w.DARK)
        cls.root = tkshare.shared_root()

    @classmethod
    def tearDownClass(cls):
        tkshare.destroy_shared()

    def setUp(self):
        self.addCleanup(i18n.set_language, "uk")
        i18n.set_language("uk")
        self.app = _StubApp(self.root)
        from opti.ui import page_overview
        self.page = page_overview.OverviewPage(self.root, self.app)
        self.addCleanup(self.page.destroy)

    def _wait(self):
        for t in self.app.worker_threads:
            t.join(5)
        self.app.pump()

    def test_no_unknown_command_toast_in_uk(self):
        # Рядок спочатку без кнопки, потім з кнопкою, потім оновлення — саме тут ламалося.
        self.page._update_recommendations([("warn", "без сторінки", None)])
        self.page._update_recommendations([("warn", "зі сторінкою", "network")])
        self.page._update_recommendations([("warn", "зі сторінкою 2", "network")])
        bad = [t for t in self.app.toasts if "unknown option" in str(t) or "command" in str(t).lower()]
        self.assertFalse(bad, f"З'явився toast про помилку: {bad}")

    def test_recommendation_page_language_independent(self):
        from unittest.mock import patch, MagicMock
        for lang in ("uk", "en"):
            self.addCleanup(i18n.set_language, "uk")
            i18n.set_language(lang)
            page = None
            from opti.ui import page_overview
            p = page_overview.OverviewPage(self.root, self.app)
            self.addCleanup(p.destroy)
            with patch("opti.ui.page_overview.sysinfo.collect", return_value=MagicMock()), \
                 patch("opti.ui.page_overview.startup.list_items", return_value=[]), \
                 patch("opti.ui.page_overview.TWEAKS", []), \
                 patch("opti.ui.page_overview.network.adapters", return_value=[]), \
                 patch("opti.ui.page_overview.network.link_warnings", return_value=["tip"]), \
                 patch("opti.ui.page_overview.systools.reboot_pending", return_value=False), \
                 patch("opti.ui.page_overview.security.check", return_value=[]), \
                 patch("opti.ui.page_overview.systools.windows_old_exists", return_value=False):
                p._extra_cache = None
                extras = p._collect()[-1]
            self.assertTrue(any(isinstance(x, tuple) and x[1] == "network" for x in extras),
                            f"lang={lang}: network-рекомендація має page='network'")


if __name__ == "__main__":
    unittest.main()
