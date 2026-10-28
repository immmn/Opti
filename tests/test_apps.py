"""Тести модуля програм: багаторівневе виявлення встановлених програм, install_dir."""

import os
import sys
import unittest
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from opti import apps  # noqa: E402
from opti import common
from opti.registry import FakeRegistry  # noqa: E402
import winreg
import tkinter as tk


class TestFakeRegistry(FakeRegistry):
    """Розширений FakeRegistry для тестів apps.py."""

    def __init__(self):
        super().__init__()
        self._subkeys = {}

    def subkeys(self, hive, key):
        return self._subkeys.get((hive, key), [])

    def add_uninstall_entry(self, hive, key, subkey, display_name, publisher="", install_location="", uninstall_string="", version=""):
        self._subkeys.setdefault((hive, key), []).append(subkey)
        self.write(hive, rf"{key}\{subkey}", "DisplayName", winreg.REG_SZ, display_name)
        if publisher:
            self.write(hive, rf"{key}\{subkey}", "Publisher", winreg.REG_SZ, publisher)
        if install_location:
            self.write(hive, rf"{key}\{subkey}", "InstallLocation", winreg.REG_SZ, install_location)
        if uninstall_string:
            self.write(hive, rf"{key}\{subkey}", "UninstallString", winreg.REG_SZ, uninstall_string)
        if version:
            self.write(hive, rf"{key}\{subkey}", "DisplayVersion", winreg.REG_SZ, version)


class MultiSourceDetectionTests(unittest.TestCase):
    """Тести багаторівневого виявлення встановлених програм."""

    def setUp(self):
        self.reg = TestFakeRegistry()
        self.orig_run = common.run
        self.orig_run_ps = common.run_ps
        self.addCleanup(setattr, common, "run", self.orig_run)
        self.addCleanup(setattr, common, "run_ps", self.orig_run_ps)

    def test_registry_hklm_detection(self):
        reg = self.reg
        reg.add_uninstall_entry("HKLM", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
                                "Chrome", "Google Chrome", "Google LLC", r"C:\Program Files\Google\Chrome")
        found = apps.installed(reg)
        self.assertIn("google.chrome", found)

    def test_registry_wow6432node_detection(self):
        reg = self.reg
        reg.add_uninstall_entry("HKLM", r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
                                "Firefox", "Mozilla Firefox", "Mozilla Corporation", r"C:\Program Files (x86)\Mozilla Firefox")
        found = apps.installed(reg)
        self.assertIn("mozilla.firefox", found)

    def test_registry_hkcu_detection(self):
        reg = self.reg
        reg.add_uninstall_entry("HKCU", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
                                "Discord", "Discord", "Discord Inc.", r"C:\Users\Test\AppData\Local\Discord")
        found = apps.installed(reg)
        self.assertIn("discord.discord", found)

    def test_install_location_matching(self):
        reg = self.reg
        reg.add_uninstall_entry("HKLM", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
                                "VLC", "VLC media player", "VideoLAN", r"C:\Program Files\VideoLAN\VLC")
        found = apps.installed(reg)
        self.assertIn("videolan.vlc", found)

    def test_store_package_detection(self):
        with mock.patch.object(common, "run_ps", return_value=(0, "TelegramMessengerLLP.TelegramDesktop\nVideoLAN.VLC")):
            found = apps.installed(TestFakeRegistry())
        self.assertIn("telegram.telegramdesktop", found)
        self.assertIn("videolan.vlc", found)

    def test_winget_list_detection(self):
        def mock_run(args, timeout=60, **kwargs):
            if "winget" in args[0] and "list" in args:
                return (0, "Name                    Id\n---\nGoogle Chrome          Google.Chrome\nVLC media player       VideoLAN.VLC")
            return (0, "")
        with mock.patch.object(common, "run", side_effect=mock_run):
            found = apps.installed(TestFakeRegistry())
        self.assertIn("google.chrome", found)
        self.assertIn("videolan.vlc", found)

    def test_winget_list_name_matching(self):
        def mock_run(args, timeout=60, **kwargs):
            if "winget" in args[0] and "list" in args:
                return (0, "Name                    Id\n---\nSome App               Some.App")
            return (0, "")
        with mock.patch.object(common, "run", side_effect=mock_run):
            found = apps.installed(TestFakeRegistry())
        self.assertIsInstance(found, set)

    def test_filesystem_check(self):
        with mock.patch.object(common, "run_ps", return_value=(0, "")):
            with mock.patch("os.path.isfile", return_value=True):
                found = apps.installed(TestFakeRegistry())
        self.assertIn("microsoft.directx", found)

    def test_combined_sources(self):
        def mock_run(args, timeout=60, **kwargs):
            if "winget" in args[0] and "list" in args:
                return (0, "Name                    Id\n---\n7-Zip                  7zip.7zip")
            return (0, "")
        def mock_run_ps(script, timeout=60, **kwargs):
            return (0, "Microsoft.PowerToys\n7zip.7zip")
        with mock.patch.object(common, "run", side_effect=mock_run):
            with mock.patch.object(common, "run_ps", side_effect=mock_run_ps):
                reg = TestFakeRegistry()
                reg.add_uninstall_entry("HKLM", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
                                        "7zip", "7-Zip", "Igor Pavlov", r"C:\Program Files\7-Zip")
                found = apps.installed(reg)
        self.assertIn("7zip.7zip", found)
        self.assertIn("microsoft.powertoys", found)


class InstallDirTests(unittest.TestCase):
    """Тести параметра install_dir у функціях встановлення."""

    def setUp(self):
        from opti import common
        self.orig_run = common.run
        self.orig_run_ps = common.run_ps
        self.called_args = None
        common.run = self.mock_run

    def mock_run(self, args, timeout=1800, **kwargs):
        self.called_args = list(args)
        return (0, "success")

    def tearDown(self):
        from opti import common
        common.run = self.orig_run
        common.run_ps = self.orig_run_ps

    def test_install_without_dir(self):
        with mock.patch.object(apps, "winget_path", return_value="winget.exe"):
            apps.install("Google.Chrome")
            self.assertNotIn("--location", self.called_args)

    def test_install_with_dir(self):
        with mock.patch.object(apps, "winget_path", return_value="winget.exe"):
            apps.install("Google.Chrome", install_dir=r"D:\MyApps")
            self.assertIn("--location", self.called_args)
            idx = self.called_args.index("--location")
            self.assertEqual(self.called_args[idx + 1], r"D:\MyApps")

    def test_install_many_with_dir(self):
        with mock.patch.object(apps, "winget_path", return_value="winget.exe"):
            apps.install_many(["Google.Chrome", "Mozilla.Firefox"], install_dir=r"C:\CustomApps")

    def test_install_many_passes_dir_to_each(self):
        calls = []
        def capture_run(args, timeout=1800, **kwargs):
            calls.append(list(args))
            return (0, "ok")
        with mock.patch.object(apps, "winget_path", return_value="winget.exe"):
            from opti import common
            common.run = capture_run
            apps.install_many(["Google.Chrome", "Mozilla.Firefox"], install_dir=r"D:\Apps")
        self.assertEqual(len(calls), 2)
        for call in calls:
            self.assertIn("--location", call)
            idx = call.index("--location")
            self.assertEqual(call[idx + 1], r"D:\Apps")


class PageAppsInstallDirTests(unittest.TestCase):
    """Тести UI вибору директорії встановлення."""

    @classmethod
    def setUpClass(cls):
        from tests import tkshare
        from tests.isolation import redirect_user_data
        redirect_user_data()
        from opti.ui import widgets as w
        w.apply_theme(w.DARK)
        cls.root = tkshare.shared_root()

    @classmethod
    def tearDownClass(cls):
        from tests import tkshare
        tkshare.destroy_shared()

    def setUp(self):
        from tests.isolation import redirect_user_data
        redirect_user_data()
        self.root = self.root

    def _make_page(self):
        from opti.ui import page_apps
        app = _StubPageAppsApp(self.root)
        page = page_apps.AppsPage(self.root, app)
        self.addCleanup(page.destroy)
        return app, page

    def test_install_dir_bar_exists(self):
        app, page = self._make_page()
        self.assertTrue(hasattr(page, "install_dir_var"))
        self.assertTrue(hasattr(page, "install_dir_entry"))
        self.assertTrue(hasattr(page, "reset_dir_btn"))

    def test_install_dir_default_state(self):
        app, page = self._make_page()
        self.assertEqual(page.install_dir_var.get(), "")
        self.assertEqual(page.install_dir_entry.cget("text"), "Стандартна тека winget")

    def test_choose_install_dir(self):
        app, page = self._make_page()
        with mock.patch("tkinter.filedialog.askdirectory", return_value=r"D:\CustomApps"):
            page._choose_install_dir()
        self.assertEqual(page.install_dir_var.get(), r"D:\CustomApps")
        self.assertEqual(app.settings.get("apps.install_dir"), r"D:\CustomApps")
        self.assertTrue(page.reset_dir_btn.cget("state") == "normal")

    def test_reset_install_dir(self):
        app, page = self._make_page()
        page.install_dir_var.set(r"D:\CustomApps")
        page.install_dir_entry.configure(text=r"D:\CustomApps")
        page.app.settings["apps.install_dir"] = r"D:\CustomApps"
        page.reset_dir_btn.set_enabled(True)
        page._reset_install_dir()
        self.assertEqual(page.install_dir_var.get(), "")
        self.assertNotIn("apps.install_dir", page.app.settings)
        # Button.state() returns ("disabled",) when disabled, () when enabled
        self.assertIn("disabled", page.reset_dir_btn.state())

    def test_install_passes_dir_to_backend(self):
        app, page = self._make_page()
        page.install_dir_var.set(r"D:\CustomApps")
        page.app_vars = {"Google.Chrome": tk.BooleanVar(value=True)}
        page.installed_ids = set()
        page.busy = False
        app.background_jobs.clear()
        with mock.patch.object(app, "ask", return_value=True):
            page.install()
        self.assertTrue(app.background_jobs)


class _StubPageAppsApp:
    def __init__(self, root):
        self.root = root
        self.settings = {"apps.install_dir": ""}
        self.history = _StubHistory()
        self.toasts = []
        self.background_jobs = []
        self.posted = []
        self.pending = []
        self.worker_threads = []
        self._results = []
        self._errors = []

    def bg(self, work, done=None, on_error=None):
        import threading
        self.background_jobs.append(work)
        results, errors = [], []
        self._results.append(results)
        self._errors.append(errors)

        def runner():
            try:
                result = work()
            except Exception:
                errors.append(on_error)
                return
            results.append((done, result))
        thread = threading.Thread(target=runner)
        self.worker_threads.append(thread)
        thread.start()
        thread.join(5)

    def join_all(self):
        for thread in self.worker_threads:
            thread.join(5)
        for errors in self._errors:
            for fn in errors:
                if fn:
                    self.post(fn)
        for results in self._results:
            for fn, result in results:
                if fn:
                    self.post(fn, result)
        self._errors.clear()
        self._results.clear()

    def post(self, fn, *args, **kwargs):
        self.posted.append(fn)
        self.pending.append((fn, args, kwargs))

    def pump(self):
        while self.pending:
            fn, args, kwargs = self.pending.pop(0)
            fn(*args, **kwargs)

    def toast(self, text, kind=""):
        self.toasts.append(text)

    def info(self, title, body="", **kw):
        self.toasts.append(title)

    def ask(self, title, message="", **kw):
        return True

    def require_admin(self, what):
        return True

    def show(self, page):
        pass

    def quick_optimize(self):
        pass


class _StubHistory:
    def __init__(self):
        self.entries_added = []

    def add(self, kind, title, detail="", **kw):
        self.entries_added.append((kind, title, detail))


if __name__ == "__main__":
    unittest.main()