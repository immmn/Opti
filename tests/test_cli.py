import io
import importlib.util
import os
import sys
import tempfile
import tkinter as tk
import unittest
from unittest.mock import MagicMock, patch

_root_dir = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
_spec = importlib.util.spec_from_file_location("opti_cli", os.path.join(_root_dir, "opti.py"))
opti = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(opti)

import opti_setup
from opti.registry import FakeRegistry


class CliTests(unittest.TestCase):
    @patch("opti.cleaner.scan")
    def test_console_scan(self, mock_scan):
        mock_scan.return_value = (1024 * 1024, 10)
        buf = io.StringIO()
        with patch("sys.stdout", buf):
            code = opti.console_scan_or_clean("--scan", ["temp"])
        self.assertEqual(code, 0)
        self.assertIn("Можна звільнити", buf.getvalue())

    @patch("opti.cleaner.clean")
    def test_console_clean(self, mock_clean):
        mock_clean.return_value = (1024 * 1024, 10, 0)
        buf = io.StringIO()
        with patch("sys.stdout", buf):
            code = opti.console_scan_or_clean("--clean", ["temp"])
        self.assertEqual(code, 0)
        self.assertIn("Звільнено", buf.getvalue())

    def test_console_unknown_category(self):
        buf = io.StringIO()
        with patch("sys.stdout", buf):
            code = opti.console_scan_or_clean("--scan", ["unknown_cat_123"])
        self.assertEqual(code, 1)
        self.assertIn("Невідомі категорії", buf.getvalue())

    def test_selftest_executes_safely(self):
        buf = io.StringIO()
        with patch("sys.stdout", buf):
            code = opti.selftest()
        self.assertEqual(code, 0)
        self.assertIn("== Система", buf.getvalue())
        self.assertIn("== Автозапуск", buf.getvalue())
        self.assertIn("== Оптимізації", buf.getvalue())
        self.assertIn("Готово за", buf.getvalue())

    def test_remove_old_build(self):
        temp_dir = tempfile.mkdtemp()
        old_exe = os.path.join(temp_dir, "Opti.old.exe")
        with open(old_exe, "w") as f:
            f.write("old")

        with patch("sys.frozen", True, create=True), patch("sys.executable", os.path.join(temp_dir, "Opti.exe")):
            opti._remove_old_build()
            self.assertFalse(os.path.exists(old_exe))

    def test_main_cli_modes(self):
        with patch.object(opti, "console_scan_or_clean", return_value=0):
            self.assertEqual(opti.main(["--scan"]), 0)
            self.assertEqual(opti.main(["--clean"]), 0)

    def test_main_selftest(self):
        with patch.object(opti, "selftest", return_value=0):
            self.assertEqual(opti.main(["--selftest"]), 0)

    @patch("opti.ui.instance.activate_existing")
    def test_main_already_running(self, mock_activate):
        mock_activate.return_value = True
        self.assertEqual(opti.main([]), 0)


class SetupTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        try:
            cls.root = tk.Tk()
            cls.root.withdraw()
        except tk.TclError:
            cls.root = None

    @classmethod
    def tearDownClass(cls):
        if cls.root:
            cls.root.destroy()

    @patch("socket.create_connection")
    def test_opti_running(self, mock_conn):
        mock_conn.return_value.__enter__.return_value = MagicMock()
        self.assertTrue(opti_setup.opti_running())

        mock_conn.side_effect = OSError("Connection refused")
        self.assertFalse(opti_setup.opti_running())

    @patch("opti_setup.payload")
    @patch("opti.installer.install")
    def test_main_silent(self, mock_install, mock_payload):
        # інсталятор перевіряє наявність вбудованого Opti.exe — у вихідниках його немає
        mock_payload.return_value = __file__
        mock_install.return_value = (True, "OK")
        self.assertEqual(opti_setup.main(["--silent"]), 0)

        mock_install.return_value = (False, "Error")
        self.assertEqual(opti_setup.main(["--silent"]), 1)

    @patch("opti_setup.payload")
    @patch("ctypes.windll.user32.MessageBoxW")
    def test_main_missing_payload(self, mock_msg, mock_payload):
        mock_payload.return_value = r"C:\nonexistent\Opti.exe"
        self.assertEqual(opti_setup.main([]), 1)
        self.assertTrue(mock_msg.called)

    def test_setup_window_screens(self):
        if not self.root:
            self.skipTest("Tkinter not available")
        win = opti_setup.SetupWindow(self.root, source=__file__)
        win.show_done(True, "Встановлено успішно", launch=False)
        self.assertTrue(win.body.winfo_children())

        win.show_done(False, "Встановлено частково", launch=False)
        self.assertTrue(win.body.winfo_children())

        win.show_done(None, "Помилка доступу", launch=False)
        self.assertTrue(win.body.winfo_children())


if __name__ == "__main__":
    unittest.main()
