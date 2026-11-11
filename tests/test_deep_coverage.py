"""Глибоке тестування Registry, Processes, Common, PageSettings, OptiSetup та розширених віджетів UI.
Жодна реальна система Windows не змінюється — використовуються суворі моки.
"""

import os
import sys
import tempfile
import time
import types
import unittest
from unittest.mock import MagicMock, PropertyMock, call, patch

import tkinter as tk

from opti.common import (
    DATA_DIR,
    LOG_PATH,
    SYSTEM_DRIVE,
    SYSTEM_ROOT,
    ago,
    close_splash,
    duration,
    files_word,
    free_space,
    human,
    is_admin,
    log,
    open_admin_console,
    plural,
    relaunch_as_admin,
    resource_path,
    run,
    run_elevated,
    run_ps,
    run_ps_elevated,
    shell_open,
)
from opti.processes import Group, ProcessTable, terminate
from opti.registry import FakeRegistry, Registry


class TestRealRegistry(unittest.TestCase):
    """Тестування реального класу Registry з моками winreg."""

    def setUp(self):
        self.reg = Registry()

    @patch("winreg.OpenKey")
    @patch("winreg.QueryValueEx")
    def test_read_success_and_error(self, mock_query, mock_open):
        mock_open.return_value.__enter__.return_value = MagicMock()
        mock_query.return_value = ("hello", 1)
        res = self.reg.read("HKCU", r"Software\Opti", "Theme")
        self.assertEqual(res, (1, "hello"))

        mock_open.side_effect = OSError("Key not found")
        self.assertIsNone(self.reg.read("HKCU", r"Software\Opti", "Missing"))

    @patch("winreg.CreateKeyEx")
    @patch("winreg.SetValueEx")
    def test_write(self, mock_set, mock_create):
        mock_create.return_value.__enter__.return_value = MagicMock()
        self.reg.write("HKLM", r"Software\Opti", "Version", 1, "2.4.0")
        mock_create.assert_called_once()
        mock_set.assert_called_once()

    @patch("winreg.OpenKey")
    @patch("winreg.DeleteValue")
    def test_delete(self, mock_del, mock_open):
        mock_open.return_value.__enter__.return_value = MagicMock()
        self.reg.delete("HKCU", r"Software\Opti", "OldVal")
        mock_del.assert_called_once()

        mock_open.side_effect = FileNotFoundError()
        # Should not raise
        self.reg.delete("HKCU", r"Software\Opti", "NotFound")

    @patch("winreg.OpenKey")
    def test_key_exists(self, mock_open):
        key_mock = MagicMock()
        mock_open.return_value = key_mock
        self.assertTrue(self.reg.key_exists("HKCU", r"Software\Opti"))
        key_mock.Close.assert_called_once()

        mock_open.side_effect = OSError()
        self.assertFalse(self.reg.key_exists("HKCU", r"Software\NonExistent"))

    @patch("winreg.DeleteKeyEx")
    @patch("winreg.EnumKey")
    @patch("winreg.OpenKey")
    def test_delete_tree(self, mock_open, mock_enum, mock_del_key):
        k_mock = MagicMock()
        mock_open.return_value.__enter__.return_value = k_mock
        # First call has 1 subkey, then OSError; recursive call has no subkeys
        mock_enum.side_effect = ["SubKey1", OSError(), OSError()]
        self.reg.delete_tree("HKCU", r"Software\Opti")
        self.assertGreaterEqual(mock_del_key.call_count, 1)

        mock_open.side_effect = FileNotFoundError()
        self.reg.delete_tree("HKCU", r"Software\Missing")

    @patch("winreg.EnumKey")
    @patch("winreg.OpenKey")
    def test_subkeys(self, mock_open, mock_enum):
        k_mock = MagicMock()
        mock_open.return_value.__enter__.return_value = k_mock
        mock_enum.side_effect = ["Sub1", "Sub2", OSError()]
        res = self.reg.subkeys("HKLM", r"Software\Opti")
        self.assertEqual(res, ["Sub1", "Sub2"])

        mock_open.side_effect = OSError()
        self.assertEqual(self.reg.subkeys("HKLM", r"Software\Missing"), [])

    @patch("winreg.EnumValue")
    @patch("winreg.OpenKey")
    def test_values(self, mock_open, mock_enum_val):
        k_mock = MagicMock()
        mock_open.return_value.__enter__.return_value = k_mock
        mock_enum_val.side_effect = [("Val1", "data1", 1), ("Val2", 123, 4), OSError()]
        res = self.reg.values("HKCU", r"Software\Opti")
        self.assertEqual(res, [("Val1", 1, "data1"), ("Val2", 4, 123)])

        mock_open.side_effect = OSError()
        self.assertEqual(self.reg.values("HKCU", r"Software\Missing"), [])

    def test_fake_registry_extended(self):
        fake = FakeRegistry({
            ("HKCU", r"Software\Opti", "theme"): (1, "dark"),
            ("HKCU", r"Software\Opti\Sub", "test"): (4, 1),
        })
        self.assertEqual(fake.read("HKCU", r"Software\Opti", "theme"), (1, "dark"))
        self.assertTrue(fake.key_exists("HKCU", r"Software\Opti"))
        self.assertTrue(fake.key_exists("HKCU", r"Software\Opti\Sub"))
        self.assertEqual(fake.subkeys("HKCU", r"Software\Opti"), ["sub"])
        vals = fake.values("HKCU", r"Software\Opti")
        self.assertEqual(len(vals), 1)
        self.assertEqual(vals[0][0], "theme")

        fake.delete("HKCU", r"Software\Opti", "theme")
        self.assertIsNone(fake.read("HKCU", r"Software\Opti", "theme"))

        fake.delete_tree("HKCU", r"Software\Opti")
        self.assertFalse(fake.key_exists("HKCU", r"Software\Opti\Sub"))


class TestProcessesModule(unittest.TestCase):
    """Тестування модуля opti/processes.py."""

    def test_group_properties(self):
        # Protected by name
        g_sys = Group(name="explorer.exe", pids=[100])
        self.assertTrue(g_sys.protected)
        self.assertEqual(g_sys.title, "explorer")

        # Protected by current pid
        g_self = Group(name="my_app.exe", pids=[os.getpid()])
        self.assertTrue(g_self.protected)

        # Unprotected
        g_free = Group(name="Notepad.EXE", pids=[999999])
        self.assertFalse(g_free.protected)
        self.assertEqual(g_free.title, "Notepad")

        g_no_exe = Group(name="PID 1234", pids=[1234])
        self.assertEqual(g_no_exe.title, "PID 1234")

    @patch("psutil.cpu_count", return_value=4)
    @patch("psutil.process_iter")
    def test_process_table_snapshot(self, mock_iter, mock_cpu_count):
        import psutil

        p1 = MagicMock()
        p1.pid = 101
        p1.info = {"name": "app1.exe", "exe": "C:\\app1.exe", "memory_info": MagicMock(rss=1024 * 1024)}
        p1.cpu_percent.return_value = 20.0

        p_idle = MagicMock()
        p_idle.pid = 0
        p_idle.info = {"name": "System Idle Process", "exe": "", "memory_info": None}
        p_idle.cpu_percent.return_value = 0.0

        p_err = MagicMock()
        p_err.pid = 102
        p_err.info = {"name": "", "exe": None, "memory_info": None}
        p_err.cpu_percent.side_effect = psutil.NoSuchProcess(102)

        mock_iter.return_value = [p1, p_idle, p_err]

        table = ProcessTable()
        snap1 = table.snapshot()
        self.assertEqual(len(snap1), 2)  # system idle process popped
        g1 = next(g for g in snap1 if g.name == "app1.exe")
        self.assertEqual(g1.cpu, 0.0)  # first snapshot cpu is 0.0
        self.assertEqual(g1.memory, 1024 * 1024)
        self.assertEqual(g1.exe, "C:\\app1.exe")

        # Second snapshot: p1 is already in procs, calculates cpu
        p1.cpu_percent.side_effect = None
        p1.cpu_percent.return_value = 40.0
        # p_err threw error on second snapshot
        p_err.cpu_percent.side_effect = psutil.AccessDenied(102)
        mock_iter.return_value = [p1, p_err]

        snap2 = table.snapshot()
        g1_second = next(g for g in snap2 if g.name == "app1.exe")
        self.assertEqual(g1_second.cpu, 10.0)  # 40 / 4 cores = 10.0

        # Process disappeared in third snapshot
        mock_iter.return_value = []
        snap3 = table.snapshot()
        self.assertEqual(len(snap3), 0)
        self.assertEqual(len(table.procs), 0)

    @patch("psutil.wait_procs")
    @patch("psutil.Process")
    def test_terminate(self, mock_proc_cls, mock_wait):
        import psutil

        # Group protected
        g_prot = Group(name="csrss.exe", pids=[10])
        self.assertEqual(terminate(g_prot), 0)

        # Unprotected group with success and exception
        # wait_procs повертає (gone, alive) — рахуємо лише справді зниклі процеси
        p1 = MagicMock()
        mock_proc_cls.side_effect = [p1, psutil.NoSuchProcess(202)]
        mock_wait.return_value = ([p1], [])
        g = Group(name="test_app.exe", pids=[201, 202])
        count = terminate(g)
        self.assertEqual(count, 1)
        p1.terminate.assert_called_once()
        mock_wait.assert_called_once()


class TestCommonUtilities(unittest.TestCase):
    """Тестування модуля opti/common.py."""

    @patch("ctypes.windll.shell32.IsUserAnAdmin")
    def test_is_admin(self, mock_is_admin):
        mock_is_admin.return_value = 1
        self.assertTrue(is_admin())
        mock_is_admin.return_value = 0
        self.assertFalse(is_admin())
        mock_is_admin.side_effect = Exception("failed")
        self.assertFalse(is_admin())

    @patch("builtins.open")
    @patch("os.makedirs")
    def test_log(self, mock_dirs, mock_open):
        mock_file = MagicMock()
        mock_open.return_value.__enter__.return_value = mock_file
        log("Test log entry")
        mock_file.write.assert_called_once()

        mock_open.side_effect = OSError()
        # Should not raise
        log("Fail log")

    @patch("ctypes.windll.kernel32.GetOEMCP")
    def test_oem_encoding(self, mock_cp):
        from opti.common import _oem_encoding
        mock_cp.return_value = 866
        self.assertEqual(_oem_encoding(), "cp866")
        mock_cp.side_effect = Exception()
        self.assertEqual(_oem_encoding(), "utf-8")

    @patch("subprocess.run")
    def test_run_and_run_ps(self, mock_sub_run):
        mock_res = MagicMock(returncode=0, stdout=b"OK output", stderr=b"")
        mock_sub_run.return_value = mock_res
        code, out = run(["echo", "1"])
        self.assertEqual(code, 0)
        self.assertIn("OK output", out)

        mock_sub_run.side_effect = OSError("Cmd error")
        code, out = run(["bad_cmd"])
        self.assertEqual(code, -1)
        self.assertIn("Cmd error", out)

        mock_sub_run.side_effect = None
        mock_sub_run.return_value = mock_res
        code_ps, out_ps = run_ps("Get-Process")
        self.assertEqual(code_ps, 0)
        self.assertIn("OK output", out_ps)

        mock_sub_run.side_effect = OSError("PS error")
        code_ps, out_ps = run_ps("Bad-PS")
        self.assertEqual(code_ps, -1)
        self.assertIn("PS error", out_ps)

    @patch("ctypes.windll.shell32.ShellExecuteW")
    def test_relaunch_as_admin(self, mock_exec):
        mock_exec.return_value = 42
        with patch.object(sys, "frozen", True, create=True):
            self.assertTrue(relaunch_as_admin(["--test"]))
        with patch.object(sys, "frozen", False, create=True):
            mock_exec.return_value = 10
            self.assertFalse(relaunch_as_admin([]))

    @patch("ctypes.windll.kernel32.CloseHandle")
    @patch("ctypes.windll.kernel32.GetExitCodeProcess")
    @patch("ctypes.windll.kernel32.WaitForSingleObject")
    @patch("ctypes.windll.shell32.ShellExecuteExW")
    def test_run_elevated(self, mock_exec_ex, mock_wait, mock_get_code, mock_close):
        # ShellExecuteExW failed
        mock_exec_ex.return_value = 0
        self.assertIsNone(run_elevated("test.exe", "args"))

        # Success case
        def fill_process(byref_info):
            info = byref_info._obj
            info.hProcess = 12345
            return 1
        mock_exec_ex.side_effect = fill_process

        def fill_code(handle, byref_code):
            byref_code._obj.value = 0
            return 1
        mock_get_code.side_effect = fill_code

        res = run_elevated("test.exe", "args")
        self.assertEqual(res, 0)
        mock_wait.assert_called_once()
        mock_close.assert_called_once()

    @patch("opti.common.run_elevated")
    def test_run_ps_elevated(self, mock_run_el):
        mock_run_el.return_value = 0
        self.assertEqual(run_ps_elevated("Write-Host 'test'"), 0)
        mock_run_el.assert_called_once()

    @patch("ctypes.windll.shell32.ShellExecuteW")
    @patch("opti.common.is_admin")
    def test_open_admin_console_and_shell_open(self, mock_admin, mock_exec):
        mock_exec.return_value = 42
        mock_admin.return_value = True
        self.assertTrue(open_admin_console("Title", "dir"))
        mock_admin.return_value = False
        self.assertTrue(open_admin_console("Title", "dir"))

        self.assertTrue(shell_open("C:\\test.txt"))

    def test_close_splash(self):
        # Without pyi_splash
        close_splash()
        # With pyi_splash
        fake_mod = types.ModuleType("pyi_splash")
        fake_mod.close = MagicMock()
        with patch.dict(sys.modules, {"pyi_splash": fake_mod}):
            close_splash()
            fake_mod.close.assert_called_once()

    def test_resource_path(self):
        path1 = resource_path("test.ico")
        self.assertTrue(path1.endswith("test.ico"))
        with patch.object(sys, "_MEIPASS", "C:\\fake_temp", create=True):
            path2 = resource_path("test.ico")
            self.assertEqual(path2, os.path.join("C:\\fake_temp", "test.ico"))

    def test_formatting_helpers(self):
        self.assertEqual(human(500), "500 Б")
        self.assertEqual(human(1024), "1.0 КБ")
        self.assertEqual(human(1024 * 1024 * 5), "5.0 МБ")
        self.assertEqual(human(1024**3 * 2), "2.0 ГБ")
        self.assertEqual(human(1024**4 * 3), "3.0 ТБ")

        self.assertEqual(plural(1, "файл", "файли", "файлів"), "файл")
        self.assertEqual(plural(2, "файл", "файли", "файлів"), "файли")
        self.assertEqual(plural(5, "файл", "файли", "файлів"), "файлів")
        self.assertEqual(plural(11, "файл", "файли", "файлів"), "файлів")
        self.assertEqual(plural(21, "файл", "файли", "файлів"), "файл")
        self.assertEqual(files_word(3), "файли")

        self.assertEqual(ago(10), "10 днів тому")
        self.assertEqual(ago(90), "3 місяці тому")
        self.assertEqual(ago(750), "2 роки тому")

        self.assertEqual(duration(86400 * 2 + 3600 * 5), "2 дні 5 год")
        self.assertEqual(duration(3600 * 3 + 60 * 15), "3 год 15 хв")
        self.assertEqual(duration(60 * 25), "25 хв")

    @patch("shutil.disk_usage")
    def test_free_space(self, mock_usage):
        mock_usage.return_value = MagicMock(free=1000000000)
        self.assertEqual(free_space(), 1000000000)
        mock_usage.side_effect = OSError()
        self.assertEqual(free_space(), 0)


class TestPageSettings(unittest.TestCase):
    """Тестування opti/ui/page_settings.py."""

    @classmethod
    def setUpClass(cls):
        cls.root = tk.Tk()
        cls.root.withdraw()

    @classmethod
    def tearDownClass(cls):
        try:
            cls.root.destroy()
        except Exception:
            pass

    def setUp(self):
        self.reg = FakeRegistry()
        self.app = MagicMock()
        self.app.root = self.root
        self.app.reg = self.reg
        self.app.admin = True
        self.app.settings = {
            "theme": "dark",
            "accent": "brand",
            "animations": True,
            "tray": False,
            "minimize_to_tray": False,
            "run_as_admin": False,
            "autostart": False,
            "autostart_cmd": "",
            "last_auto_clean": 0,
            "auto_clean": "off",
            "low_disk_alert": False,
        }
        self.app.junk_bytes = 1024
        self.app.ctx = MagicMock()
        self.app.ctx.reg = self.reg
        self.app.ctx.backup = MagicMock()
        self.app.ctx.backup.has.return_value = False
        self.app.ctx.build = 22631
        self.app.ctx.run.return_value = (0, "Scheme GUID: 381b4222-f694-41f0-9685-ff5bb260df2e  (Balanced)")
        self.app.bg.side_effect = lambda work, done, on_error=None: done(work()) if done else work()

    def test_settings_page_controls_and_options(self):
        from opti.ui.page_settings import SettingsPage

        with patch("opti.installer.can_install", return_value=True), \
             patch("opti.installer.is_installed", return_value=False), \
             patch("opti.installer.running_installed", return_value=False):
            page = SettingsPage(self.root, self.app)

        # Theme & Accent
        with patch.object(self.app, "apply_appearance") as mock_appear:
            page._set_theme("light")
            self.assertEqual(self.app.settings["theme"], "light")
            page._set_accent("emerald")
            self.assertEqual(self.app.settings["accent"], "emerald")
            mock_appear.assert_called()

        # Animations
        page._set_animations(False)
        self.assertFalse(self.app.settings["animations"])

        # Tray
        page._set_tray(True)
        self.app.start_tray.assert_called_once()
        page._set_tray(False)
        self.app.stop_tray.assert_called_once()

        # Autostart success
        with patch("opti.settings.set_autostart", return_value=True), \
             patch("opti.settings.launch_command", return_value="C:\\Opti.exe --tray"):
            page._set_autostart(True)
            self.assertTrue(self.app.settings["autostart"])
            self.assertEqual(self.app.settings["autostart_cmd"], "C:\\Opti.exe --tray")
            self.app.toast.assert_called()

        # Autostart failure
        with patch("opti.settings.set_autostart", return_value=False):
            page._set_autostart(False)
            self.app.toast.assert_called_with("Не вдалося змінити автозапуск", "error")

        # Run as admin
        self.app.settings["autostart"] = False
        page._set_run_as_admin(True)
        self.assertTrue(self.app.settings["run_as_admin"])

        # Run as admin with autostart and non-admin prompt
        self.app.settings["autostart"] = True
        self.app.admin = False
        with patch("opti.settings.set_autostart", return_value=True), \
             patch.object(self.app, "ask", return_value=True):
            page._set_run_as_admin(True)
            self.app.elevate.assert_called_once()

    def test_install_and_uninstall(self):
        from opti.ui.page_settings import SettingsPage

        with patch("opti.installer.can_install", return_value=True), \
             patch("opti.installer.is_installed", return_value=True), \
             patch("opti.installer.running_installed", return_value=True):
            page = SettingsPage(self.root, self.app)

        # Install success
        with patch("opti.installer.install", return_value=(True, "Успішно")), \
             patch.object(self.app, "ask", return_value=True):
            page.desk_var = tk.BooleanVar(value=True)
            page.install()
            self.app.history.add.assert_called_once()
            self.app.launch_installed.assert_called_once()

        # Install failure
        with patch("opti.installer.install", return_value=(False, "Помилка")):
            page.install()
            self.app.info.assert_called_with("Встановлено частково", "Помилка", kind="warn")

        # Uninstall flow
        dummy_tweak = MagicMock(name="Tweak1", admin=True)
        self.app.ctx = MagicMock()
        self.app.ctx.backup.has.return_value = True

        # User cancels dialog
        with patch("opti.ui.widgets.dialog", return_value=None):
            page._confirm_uninstall(([dummy_tweak], True))

        # User chooses revert but not admin -> asks to elevate
        self.app.admin = False
        with patch("opti.ui.widgets.dialog", return_value="revert"), \
             patch.object(self.app, "ask", return_value=True):
            page._confirm_uninstall(([dummy_tweak], True))
            self.app.elevate.assert_called_with(["--uninstall"])

        # User chooses keep -> _run_uninstall
        self.app.admin = True
        with patch.object(page, "_run_uninstall") as mock_run_un, \
             patch("opti.ui.widgets.dialog", return_value="keep"):
            page._confirm_uninstall(([dummy_tweak], True))
            mock_run_un.assert_called_once_with([], False)

    def test_run_uninstall_and_make_report(self):
        from opti.ui.page_settings import SettingsPage

        with patch("opti.installer.can_install", return_value=False):
            page = SettingsPage(self.root, self.app)

        dummy_tweak = MagicMock()
        dummy_tweak.name = "TestTweak"
        with patch("opti.ui.page_settings.apply_changes", return_value=[(dummy_tweak, False, None)]), \
             patch("opti.network.revert_dns", return_value=0), \
             patch("opti.settings.set_autostart"), \
             patch("opti.gpu.read_state", return_value=True), \
             patch("opti.gpu.remove_autorestart") as mock_rm_gpu, \
             patch("opti.installer.uninstall"), \
             patch("opti.installer.schedule_delete") as mock_del:
            page._run_uninstall([dummy_tweak], True)
            mock_rm_gpu.assert_called_once()
            mock_del.assert_called_once()
            self.app.quit.assert_called_once()

        # make_report
        with patch("opti.sysinfo.collect") as mock_sysinfo, \
             patch("opti.startup.list_items", return_value=[]), \
             patch("shutil.disk_usage", return_value=MagicMock(free=10**9, total=2 * 10**9)), \
             patch("opti.score.compute", return_value=(95, {})), \
             patch("opti.report.build", return_value="<html></html>"), \
             patch("opti.report.save", return_value="C:\\report.html"), \
             patch("opti.ui.page_settings.shell_open") as mock_open:
            mock_sysinfo.return_value = MagicMock(uptime="1d", ram_used_pct=40)
            page.make_report()
            mock_open.assert_called_with("C:\\report.html")
            self.app.toast.assert_called()


class TestOptiSetupModule(unittest.TestCase):
    """Тестування opti_setup.py."""

    @classmethod
    def setUpClass(cls):
        cls.root = tk.Tk()
        cls.root.withdraw()

    @classmethod
    def tearDownClass(cls):
        try:
            cls.root.destroy()
        except Exception:
            pass

    def test_opti_running_and_payload(self):
        import opti_setup

        with patch("socket.create_connection") as mock_conn:
            mock_conn.return_value.__enter__.return_value = MagicMock()
            self.assertTrue(opti_setup.opti_running())

            mock_conn.side_effect = OSError()
            self.assertFalse(opti_setup.opti_running())

        self.assertTrue(opti_setup.payload().endswith("Opti.exe"))

    @patch("opti.installer.installed_version", return_value="2.3.0")
    @patch("opti_setup.opti_running", return_value=True)
    def test_setup_window_workflow(self, mock_running, mock_ver):
        import opti_setup

        win = opti_setup.SetupWindow(self.root, source="C:\\dummy\\Opti.exe")
        self.assertIsNotNone(win.install_btn)

        # show_done variations
        win.show_done(ok=None, text="Помилка копіювання", launch=False)
        win.show_done(ok=False, text="Частково встановлено", launch=False)

        with patch.object(win, "open_opti") as mock_open:
            win.show_done(ok=True, text="Готово", launch=True)
            mock_open.assert_called_once()

        # open_opti
        with patch("subprocess.Popen") as mock_popen, \
             patch.object(self.root, "destroy") as mock_destroy:
            win.open_opti()
            mock_popen.assert_called_once()
            mock_destroy.assert_called_once()

    def test_main_cli_and_silent(self):
        import opti_setup

        # --silent success (payload — вбудований Opti.exe, у вихідниках його немає)
        with patch("opti_setup.payload", return_value=__file__), \
             patch("opti.installer.install", return_value=(True, "OK")):
            self.assertEqual(opti_setup.main(["--silent"]), 0)

        # --silent failure
        with patch("opti_setup.payload", return_value=__file__), \
             patch("opti.installer.install", return_value=(False, "Fail")):
            self.assertEqual(opti_setup.main(["--silent"]), 1)

        # Payload missing
        with patch("os.path.isfile", return_value=False), \
             patch("ctypes.windll.user32.MessageBoxW") as mock_msg:
            self.assertEqual(opti_setup.main([]), 1)
            mock_msg.assert_called_once()

        # Normal launch
        with patch("os.path.isfile", return_value=True), \
             patch("tkinter.Tk", return_value=self.root), \
             patch("opti_setup.SetupWindow"), \
             patch.object(self.root, "mainloop"):
            self.assertEqual(opti_setup.main([]), 0)


class TestExtendedWidgets(unittest.TestCase):
    """Тестування додаткових елементів opti/ui/widgets.py."""

    @classmethod
    def setUpClass(cls):
        cls.root = tk.Tk()
        cls.root.withdraw()
        from opti.ui import widgets as w
        w.apply_theme("dark")
        cls.root.configure(bg=w.BG)

    @classmethod
    def tearDownClass(cls):
        try:
            cls.root.destroy()
        except Exception:
            pass

    def test_widgets_helpers_and_components(self):
        from opti.ui import widgets as w

        # dark_titlebar
        w.dark_titlebar(self.root)

        # Chip
        chip = w.Chip(self.root, "OK", kind="ok")
        chip.on_bg("#121212")
        chip.set("WARN", kind="warn")
        chip.set("")  # empty text
        self.assertEqual(chip.text, "")

        # Card toggle
        card = w.Card(self.root, title="Картка", collapsible=True)
        card.set_border("#333333")
        card.toggle()  # collapse
        self.assertTrue(card.collapsed)
        card.toggle()  # expand
        self.assertFalse(card.collapsed)

        # Button states
        clicked = []
        btn = w.Button(self.root, "Кнопка", command=lambda: clicked.append(1), icon="check", small=True)
        btn.on_bg("#111111")
        btn.set_text("Новий текст")
        btn.set_enabled(False)
        self.assertFalse(btn.enabled)
        self.assertEqual(btn.state(), ("disabled",))
        btn.state(["!disabled"])
        self.assertTrue(btn.enabled)

        # Toggle
        var = tk.BooleanVar(value=False)
        tgl = w.Toggle(self.root, variable=var, command=lambda v: clicked.append(v))
        tgl.on_bg("#111111")
        tgl._click(None)
        self.assertTrue(var.get())
        tgl.set_enabled(False)
        tgl._click(None)  # disabled -> should not toggle
        self.assertTrue(var.get())

        # Ring, Bar, Sparkline, BarChart
        ring = w.Ring(self.root, caption="ЦП")
        ring.set(50.0, label="50%")
        ring.set_caption("Пам'ять")

        bar = w.Bar(self.root)
        bar.set(85.0)

        spark = w.Sparkline(self.root)
        spark.set([10, 20, 50, 80], maxv=100)

        chart = w.BarChart(self.root)
        chart.set([("C:", 40), ("D:", 80)])

        # Skeleton & Spinner
        skel = w.Skeleton(self.root)
        skel._draw()
        spinner = w.Spinner(self.root)
        spinner.start()
        spinner.stop()

        # Segmented
        seg = w.Segmented(self.root, [("opt1", "Опція 1"), ("opt2", "Опція 2")])
        seg.on_bg("#222222")
        seg.select("opt2")
        self.assertEqual(seg.value, "opt2")

        # ScrollFrame & admin_note
        scroll = w.ScrollFrame(self.root)
        note = w.admin_note(self.root, MagicMock(), "Увага адмін")
        self.assertIsNotNone(note)

        # Toaster
        toaster = w.Toaster(self.root)
        toaster.show("Повідомлення", kind="ok", ms=100)

        # dialog, ask, prompt, info with mocked wait_window
        with patch.object(self.root, "wait_window"):
            res_ask = w.ask(self.root, "Запитання", "Текст?", ok="Так")
            self.assertFalse(res_ask)  # default cancel is False

            res_info = w.info(self.root, "Інфо", "Деталі", details=["рядок 1"])
            self.assertIsNone(res_info)

            res_prompt = w.prompt(self.root, "Введіть", "Текст:", value="Тест")
            self.assertIsNone(res_prompt)

        # confetti
        with patch("opti.ui.widgets.ANIMATIONS", False):
            w.confetti(self.root)


class TestAudioModule(unittest.TestCase):
    """Тестування модуля opti/audio.py."""

    def test_find_config_dir_fallback(self):
        import opti.audio as audio
        reg = FakeRegistry()
        with patch("os.environ.get", return_value="C:\\Program Files"), \
             patch("os.path.isdir", side_effect=lambda p: p.endswith("config")):
            path = audio.config_dir(reg)
            self.assertIsNotNone(path)

    def test_audio_write_and_apply_disable(self):
        import opti.audio as audio
        with tempfile.TemporaryDirectory() as tmp_dir:
            staging = os.path.join(tmp_dir, "staging")

            # Non-admin write with run_ps_elevated
            with patch("opti.audio.run_ps_elevated", return_value=0) as mock_ps:
                files = {"test.txt": "content"}
                ok = audio._write(tmp_dir, files, admin=False, staging=staging)
                self.assertTrue(ok)
                mock_ps.assert_called_once()

            # Apply when config.txt missing (OSError)
            with patch.object(audio, "_write", return_value=True):
                ok_apply = audio.apply(tmp_dir, "flat", admin=True, staging=staging)
                self.assertTrue(ok_apply)

            # Disable when backup file missing
            with patch.object(audio, "_write", return_value=True):
                ok_dis = audio.disable(tmp_dir, admin=True, staging=staging)
                self.assertTrue(ok_dis)


class TestDisplayModule(unittest.TestCase):
    """Тестування модуля opti/display.py."""

    def test_display_helpers(self):
        import opti.display as disp

        # _current returns None when EnumDisplaySettingsW fails
        with patch("ctypes.windll.user32.EnumDisplaySettingsW", return_value=0):
            self.assertIsNone(disp._current(r"\\.\DISPLAY1"))

        # _config_info failure branches
        with patch("ctypes.windll.user32.GetDisplayConfigBufferSizes", return_value=1):
            self.assertEqual(disp._config_info(), {})

        with patch("ctypes.windll.user32.GetDisplayConfigBufferSizes", return_value=0), \
             patch("ctypes.windll.user32.QueryDisplayConfig", return_value=1):
            self.assertEqual(disp._config_info(), {})

        # monitors() exception fallback
        with patch("opti.display._config_info", side_effect=OSError("Old OS")), \
             patch("opti.display._gdi_devices", return_value=[]):
            self.assertEqual(disp.monitors(), [])

        # _gdi_devices
        with patch("ctypes.windll.user32.EnumDisplayDevicesW") as mock_enum:
            def fake_enum(dev, i, byref_dd, flags):
                if i == 0:
                    byref_dd._obj.StateFlags = 1
                    byref_dd._obj.DeviceName = r"\\.\DISPLAY1"
                    return 1
                return 0
            mock_enum.side_effect = fake_enum
            devs = disp._gdi_devices()
            self.assertEqual(devs, [r"\\.\DISPLAY1"])

        # set_mode
        with patch.object(disp, "_current", return_value=None):
            self.assertFalse(disp.set_mode(r"\\.\DISPLAY1", 1920, 1080, 60))

        mock_devmode = disp.DEVMODEW()
        mock_devmode.dmPelsWidth = 1920
        mock_devmode.dmPelsHeight = 1080
        mock_devmode.dmDisplayFrequency = 60
        with patch.object(disp, "_current", return_value=mock_devmode), \
             patch("ctypes.windll.user32.ChangeDisplaySettingsExW", return_value=-1):
            self.assertFalse(disp.set_mode(r"\\.\DISPLAY1", 1920, 1080, 60))

        with patch.object(disp, "_current", return_value=mock_devmode), \
             patch("ctypes.windll.user32.ChangeDisplaySettingsExW", return_value=0):
            self.assertTrue(disp.set_mode(r"\\.\DISPLAY1", 1920, 1080, 60))


class TestSettingsDeep(unittest.TestCase):
    """Глибоке тестування opti/settings.py."""

    def test_save_error_and_system_theme(self):
        import opti.settings as st

        # save() OSError
        with tempfile.TemporaryDirectory() as tmp_dir:
            cfg_path = os.path.join(tmp_dir, "nonexistent", "sub", "settings.json")
            s = st.Settings(cfg_path)
            with patch("builtins.open", side_effect=OSError("Permission denied")), \
                 patch("opti.settings.log") as mock_log:
                s.save()
                mock_log.assert_called_once()

        # system_theme() fallback
        with patch("winreg.OpenKey", side_effect=OSError()):
            self.assertEqual(st.system_theme(), "dark")

        # launch_parts frozen
        with patch.object(sys, "frozen", True, create=True):
            exe, args = st.launch_parts(tray=True)
            self.assertEqual(exe, sys.executable)
            self.assertEqual(args, "--tray")

        # _run_admin_ps
        with patch("opti.common.is_admin", return_value=True), \
             patch("opti.common.run_ps", return_value=(0, "OK")):
            self.assertEqual(st._run_admin_ps("test"), 0)

        with patch("opti.common.is_admin", return_value=False), \
             patch("opti.common.run_ps_elevated", return_value=0):
            self.assertEqual(st._run_admin_ps("test"), 0)

        # set_autostart failure branches
        reg = FakeRegistry()
        with patch.object(st, "_run_admin_ps", return_value=5):
            self.assertFalse(st.set_autostart(reg, True, elevated=True))

        with patch.object(st, "_run_admin_ps", return_value=None):
            self.assertFalse(st.set_autostart(reg, False, had_task=True))

        # heal_autostart
        settings_dict = {
            "autostart": True,
            "run_as_admin": True,
            "autostart_cmd": "C:\\Old\\Opti.exe --tray",
        }
        with patch("opti.settings._target_missing", return_value=True), \
             patch("opti.common.is_admin", return_value=True), \
             patch.object(st, "_run_admin_ps", return_value=0):
            msg = st.heal_autostart(reg, settings_dict)
            self.assertIn("завдання автозапуску оновлено", msg)

        settings_dict["autostart_cmd"] = "C:\\Missing\\Opti.exe --tray"
        with patch("opti.settings._target_missing", return_value=True), \
             patch("opti.common.is_admin", return_value=False):
            msg2 = st.heal_autostart(reg, settings_dict)
            self.assertIn("увімкніть автозапуск", msg2)


class TestNetworkDeep(unittest.TestCase):
    """Глибоке тестування opti/network.py."""

    def test_parse_response_and_ping(self):
        import opti.network as net

        self.assertIsNone(net.parse_response(b"short", 1))

        # ping gethostbyname error
        with patch("socket.gethostbyname", side_effect=OSError()):
            self.assertIsNone(net.ping("invalid.local"))

        # ping handle is None
        with patch("socket.gethostbyname", return_value="127.0.0.1"), \
             patch("ctypes.windll.iphlpapi.IcmpCreateFile", return_value=0):
            self.assertIsNone(net.ping("127.0.0.1"))

        # ping send failed
        with patch("socket.gethostbyname", return_value="127.0.0.1"), \
             patch("ctypes.windll.iphlpapi.IcmpCreateFile", return_value=123), \
             patch("ctypes.windll.iphlpapi.IcmpSendEcho", return_value=0), \
             patch("ctypes.windll.iphlpapi.IcmpCloseHandle"):
            self.assertIsNone(net.ping("127.0.0.1"))

    def test_adapters_json_error_and_dns(self):
        import opti.network as net

        with patch("opti.network.run_ps", return_value=(0, "[invalid json")):
            self.assertEqual(net.adapters(), [])

        self.assertEqual(net.provider_of(["1.1.1.1"]), "Cloudflare")
        self.assertIsNone(net.provider_of(["10.0.0.1"]))

    def test_download_and_upload(self):
        import opti.network as net

        # _download
        mock_resp = MagicMock()
        mock_resp.read.side_effect = [b"12345", b""] * 10
        mock_resp.__enter__.return_value = mock_resp

        clock = [0.0]

        def fake_perf():
            clock[0] += 0.1
            return clock[0]

        with patch("urllib.request.urlopen", return_value=mock_resp), \
             patch("time.perf_counter", side_effect=fake_perf):
            bytes_added = []
            net._download(lambda n: bytes_added.append(n), deadline=0.3, chunk=100)
            self.assertIn(5, bytes_added)

        # _upload
        clock[0] = 0.0
        with patch("urllib.request.urlopen", return_value=mock_resp), \
             patch("time.perf_counter", side_effect=fake_perf):
            bytes_up = []
            net._upload(lambda n: bytes_up.append(n), deadline=0.3, chunk=100)
            self.assertIn(100, bytes_up)


class TestWizardExecution(unittest.TestCase):
    """Тестування кроків виконання швидкої оптимізації opti/ui/wizard.py."""

    @classmethod
    def setUpClass(cls):
        cls.root = tk.Tk()
        cls.root.withdraw()
        from opti.ui import widgets as w
        w.apply_theme("dark")
        cls.root.configure(bg=w.BG)

    @classmethod
    def tearDownClass(cls):
        try:
            cls.root.destroy()
        except Exception:
            pass

    def test_wizard_step_run_and_done(self):
        from opti.ui.wizard import QuickOptimize

        app = MagicMock()
        app.root = self.root
        app.reg = FakeRegistry()
        app.ctx = MagicMock()
        app.ctx.reg = app.reg
        app.history = MagicMock()
        app.bg.side_effect = lambda work, done, on_error=None: done(work()) if done else work()

        with patch.object(QuickOptimize, "step_analyze"):
            wiz = QuickOptimize(app)
        wiz.do_clean = tk.BooleanVar(value=True)
        wiz.do_tweaks = tk.BooleanVar(value=True)
        dummy_cat = MagicMock(name="Cat1", items=[])
        wiz.cats = [dummy_cat]
        dummy_tweak = MagicMock()
        dummy_tweak.name = "Tweak1"
        dummy_tweak.id = "tweak_1"
        wiz.tweaks = [dummy_tweak]

        # step_run with clean=True and tweaks=True
        with patch("opti.cleaner.clean", return_value=(1024, 5)), \
             patch("opti.ui.wizard.apply_changes", return_value=[(dummy_tweak, True, None)]):
            wiz.step_run()
            app.history.add.assert_called()

        # step_run when both disabled -> close
        wiz.do_clean.set(False)
        wiz.do_tweaks.set(False)
        with patch.object(wiz, "close") as mock_close:
            wiz.step_run()
            mock_close.assert_called_once()

        try:
            wiz.top.destroy()
        except Exception:
            pass


class TestLookAndDriversPages(unittest.TestCase):
    """Тестування opti/ui/page_look.py та opti/ui/page_drivers.py."""

    @classmethod
    def setUpClass(cls):
        try:
            cls.root = tk.Tk()
            cls.root.withdraw()
            from opti.ui import widgets as w
            w.apply_theme("dark")
            cls.root.configure(bg=w.BG)
        except tk.TclError:
            cls.root = None

    @classmethod
    def tearDownClass(cls):
        if cls.root:
            try:
                cls.root.destroy()
            except Exception:
                pass

    def test_look_page(self):
        if not self.root:
            self.skipTest("Tkinter not available")
        from opti.ui.page_look import LookPage

        app = MagicMock()
        app.root = self.root
        app.reg = FakeRegistry()
        app.ctx = MagicMock()
        app.ctx.reg = app.reg
        app.ctx.build = 22631
        app.admin = True
        app.bg.side_effect = lambda work, done, on_error=None: done(work()) if done else work()

        page = LookPage(self.root, app)
        self.assertIsNotNone(page)

    def _look_page(self):
        from opti.ui.page_look import LookPage
        from opti import cursors

        app = MagicMock()
        app.root = self.root
        app.reg = FakeRegistry()
        app.ctx = MagicMock()
        app.ctx.reg = app.reg
        app.ctx.build = 22631
        app.admin = True
        app.backup.has.return_value = False
        page = LookPage(self.root, app)
        self.addCleanup(page.destroy)
        self.addCleanup(lambda: setattr(app.backup, "has", MagicMock(return_value=False)))
        return page, app, cursors

    def test_look_update_shows_standard_cursor_when_none_installed(self):
        page, _app, _cursors = self._look_page()
        page._update()
        self.assertEqual(page.cur_chip.text, "стандартні",
                         "без встановленого набору має бути чесно «стандартні»")

    def test_look_update_marks_active_scheme(self):
        page, app, cursors = self._look_page()
        key = sorted(cursors.SCHEMES)[0]
        with patch("opti.ui.page_look.cursors.current", return_value=key):
            page._update()
        self.assertIn(cursors.SCHEMES[key][0], page.cur_chip.text)

    def test_look_restore_button_disabled_without_backup(self):
        page, _app, _cursors = self._look_page()
        with patch("opti.ui.page_look.cursors.current", return_value=""):
            page._update()
        self.assertFalse(page.restore_btn.enabled, "без встановлених курсорів кнопка відкату зайва")

    def test_look_restore_button_enabled_when_backup_exists(self):
        # набори могли залишитися від попередньої версії Opti — тоді кнопка потрібна навіть без active
        page, app, _cursors = self._look_page()
        app.backup.has.return_value = True
        with patch("opti.ui.page_look.cursors.current", return_value=""):
            page._update()
        self.assertTrue(page.restore_btn.enabled)

    def test_look_install_reports_history_and_toast(self):
        page, app, cursors = self._look_page()
        key = sorted(cursors.SCHEMES)[0]
        with patch("opti.ui.page_look.cursors.install") as install, \
             patch.object(page, "_update") as update:
            page.install(key)
        install.assert_called_once()
        app.history.add.assert_called_once()
        app.toast.assert_called_once()
        update.assert_called_once()

    def test_look_install_failure_is_visible_and_changes_nothing(self):
        # відмова у доступі до файлу курсорів не має лишатися мовчки: користувач мусить знати
        page, app, cursors = self._look_page()
        key = sorted(cursors.SCHEMES)[0]
        with patch("opti.ui.page_look.cursors.install", side_effect=OSError("файл зайнятий")), \
             patch.object(page, "_update") as update:
            page.install(key)
        self.assertEqual(app.toast.call_args[0][1], "error")
        self.assertIn("файл зайнятий", app.toast.call_args[0][0])
        app.history.add.assert_not_called()
        update.assert_not_called()

    def test_look_restore_returns_previous_cursors(self):
        page, app, cursors = self._look_page()
        with patch("opti.ui.page_look.cursors.restore") as restore, \
             patch.object(page, "_update") as update:
            page.restore()
        restore.assert_called_once()
        app.history.add.assert_called_once()
        app.toast.assert_called_once()
        update.assert_called_once()

    def test_look_page_survives_missing_preview_image(self):
        # картинка набору — прикраса; її відсутність не має ламати сторінку
        from opti.ui.page_look import LookPage
        app = MagicMock()
        app.root = self.root
        app.reg = FakeRegistry()
        app.admin = True
        app.backup.has.return_value = False
        with patch("opti.ui.page_look.Image.open", side_effect=OSError("немає файлу")):
            page = LookPage(self.root, app)
            self.addCleanup(page.destroy)
        self.assertTrue(page.scheme_cards, "схеми мають лишатися доступними без картинки")

    def test_drivers_page(self):
        if not self.root:
            self.skipTest("Tkinter not available")
        from opti.ui.page_drivers import DriversPage

        app = MagicMock()
        app.root = self.root
        app.reg = FakeRegistry()
        app.ctx = MagicMock()
        app.ctx.reg = app.reg
        app.ctx.build = 22631
        app.admin = True
        app.bg.side_effect = lambda work, done, on_error=None: done(work()) if done else work()

        with patch("opti.drivers.scan", return_value=MagicMock(devices=[], generic=[], machine=("Dell", "XPS", "Board"))):
            page = DriversPage(self.root, app)
            page.refresh()
            self.assertIsNotNone(page.box)


class TestScoreAndCursorsAndCleaner(unittest.TestCase):
    """Тестування граничних випадків score, cursors та cleaner."""

    def test_score_verdicts_and_scale(self):
        import opti.score as score

        self.assertEqual(score._scale(10, 5, 5), 1.0)
        self.assertEqual(score.verdict(90)[1], "green")
        self.assertEqual(score.verdict(70)[1], "blue")
        self.assertEqual(score.verdict(50)[1], "amber")
        self.assertEqual(score.verdict(20)[1], "red")

    def test_cursors_notify_and_restore(self):
        import opti.cursors as cur
        reg = FakeRegistry()
        backup = MagicMock()
        backup.has.return_value = False
        backup.get.return_value = None

        with patch("ctypes.windll.user32.SystemParametersInfoW", side_effect=OSError()):
            cur._notify()

        with patch("ctypes.windll.user32.SystemParametersInfoW"):
            cur.install(reg, backup, "w11_dark", copy=False)
            cur.restore(reg, backup)
            backup.remove.assert_called_with("cursors")

        with tempfile.TemporaryDirectory() as tmp_dir:
            for _, name in cur.ROLES:
                with open(os.path.join(tmp_dir, name), "w") as f:
                    f.write("cur")
            with patch("opti.cursors.source_dir", return_value=tmp_dir), \
                 patch("opti.cursors.target_dir", return_value=os.path.join(tmp_dir, "tgt")), \
                 patch("ctypes.windll.user32.SystemParametersInfoW"):
                cur.install(reg, backup, "w11_light", copy=True)

    def test_hardware_and_systools(self):
        import opti.hardware as hw
        import opti.systools as systools

        # hardware ValueError
        self.assertIsNone(hw.parse("{invalid json"))

        # systools ValueError
        self.assertEqual(systools._json("[invalid json"), [])

        # windows_old
        with patch("os.path.isdir", return_value=False):
            self.assertIsNone(systools.windows_old())

        with patch("os.path.isdir", return_value=True), \
             patch("os.walk", return_value=[("C:\\Windows.old", [], ["file.tmp"])]), \
             patch("os.lstat", side_effect=OSError()):
            self.assertEqual(systools.windows_old(), 0)

    def test_cleaner_edge_cases(self):
        import opti.cleaner as cl

        # steam_path OSError
        with patch("winreg.OpenKey", side_effect=OSError()):
            self.assertIsNone(cl.steam_path())

        # remove_file PermissionError -> chmod -> remove
        with patch("os.remove", side_effect=[PermissionError(), None]), \
             patch("os.chmod"):
            self.assertTrue(cl.remove_file("C:\\fake.tmp"))

        with patch("os.remove", side_effect=[PermissionError(), OSError()]), \
             patch("os.chmod"):
            self.assertFalse(cl.remove_file("C:\\fake.tmp"))

        with patch("os.remove", side_effect=OSError()):
            self.assertFalse(cl.remove_file("C:\\fake.tmp"))

        # walk reparse point
        fake_st = MagicMock(st_file_attributes=cl.REPARSE_POINT)
        with patch("os.lstat", return_value=fake_st):
            files, dirs = cl.walk("C:\\fake")
            self.assertEqual(files, [])

        # walk lstat OSError
        with patch("os.lstat", side_effect=OSError()):
            files, dirs = cl.walk("C:\\fake")
            self.assertEqual(files, [])

        # clean with recycle
        cat_rec = MagicMock(key="recycle")
        with patch("opti.cleaner.empty_recycle_bin", return_value=(100, 1, 0)):
            self.assertEqual(cl.clean(cat_rec), (100, 1, 0))

        # clean with min_age and skipped
        cat = MagicMock(key="temp", min_age=3600)
        with patch("opti.cleaner.unique_paths", return_value=["C:\\temp"]), \
             patch("opti.cleaner.walk", return_value=([("C:\\temp\\old.tmp", 10, time.time() - 7200),
                                                       ("C:\\temp\\young.tmp", 10, time.time()),
                                                       ("C:\\temp\\locked.tmp", 10, time.time() - 7200)],
                                                      ["C:\\temp\\subdir"])), \
             patch("opti.cleaner.remove_file", side_effect=[True, False]), \
             patch("os.rmdir", side_effect=OSError()):
            freed, deleted, skipped = cl.clean(cat)
            self.assertEqual(freed, 10)
            self.assertEqual(deleted, 1)
            self.assertEqual(skipped, 1)


if __name__ == "__main__":
    unittest.main()



