"""Тести системних сервісів: звіти, стан системи, мережа, графіка, інструменти, утиліти."""

import json
import os
import shutil
import socket
import struct
import tempfile
import time
import unittest
from unittest.mock import MagicMock, call, patch

from opti import (appx, audio, cleaner, common, diskscan, gpu, history, network, processes, report,
                  schtasks, settings as settings_module, systools, tools)
from opti.backup import Backup
from opti.registry import FakeRegistry
from opti.score import Part
from opti.sysinfo import Drive, SystemInfo


class ReportTests(unittest.TestCase):
    def setUp(self):
        self.temp_dir = tempfile.mkdtemp()

    def tearDown(self):
        shutil.rmtree(self.temp_dir, ignore_errors=True)

    def test_build_complete_report(self):
        info = SystemInfo(
            windows="Windows 11 Pro 23H2", cpu="AMD Ryzen 7", cores=16,
            gpus=["NVIDIA GeForce RTX 4070"], ram_total=32 * 1024**3, ram_used_pct=45,
            uptime=7200, power_plan="Висока продуктивність", power_guid="{guid}",
            drives=[Drive("C", "System", 500 * 1024**3, 200 * 1024**3, "NVMe SSD")]
        )
        item = MagicMock(title="Discord", company="Discord Inc.", enabled=True)
        tweak_states = [("Вимкнути телеметрію", True), ("Ігровий режим", False)]
        parts = [Part("Диск C:", 25.0, 25, "200 GB", "cleaner")]
        history = [{"t": time.time(), "title": "Очищення", "detail": "Звільнено 500 MB"}]

        html_out = report.build(info, [item], tweak_states, score=85, parts=parts, history=history)
        self.assertIn("<!doctype html>", html_out)
        self.assertIn("Windows 11 Pro", html_out)
        self.assertIn("RTX 4070", html_out)
        self.assertIn("Discord", html_out)
        self.assertIn("Вимкнути телеметрію", html_out)
        self.assertIn("85", html_out)
        self.assertIn("Очищення", html_out)

    def test_build_minimal_report(self):
        info = SystemInfo(
            windows="Windows 10", cpu="Intel i5", cores=4,
            gpus=[], ram_total=8 * 1024**3, ram_used_pct=70,
            uptime=300, power_plan="", power_guid="", drives=[]
        )
        html_out = report.build(info, [], [], score=None, parts=(), history=())
        self.assertIn("<!doctype html>", html_out)
        self.assertNotIn("Оцінка стану", html_out)
        self.assertIn("—", html_out)

    def test_save_report(self):
        content = "<html><body>Test Report</body></html>"
        saved = report.save(content, folder=self.temp_dir)
        self.assertTrue(os.path.isfile(saved))
        with open(saved, "r", encoding="utf-8") as f:
            self.assertEqual(f.read(), content)

    def test_save_report_fallback_folder(self):
        content = "<html>Test Fallback</html>"
        invalid_folder = os.path.join(self.temp_dir, "nonexistent", "subdir")
        saved = report.save(content, folder=invalid_folder)
        self.assertTrue(os.path.isfile(saved))
        try:
            os.remove(saved)
        except OSError:
            pass


class SysToolsTests(unittest.TestCase):
    def test_json_parser(self):
        self.assertEqual(systools._json(""), [])
        self.assertEqual(systools._json("random text"), [])
        self.assertEqual(systools._json('header [{"a": 1}]'), [{"a": 1}])
        self.assertEqual(systools._json('prefix {"single": true}'), [{"single": True}])

    @patch("opti.systools.run_ps")
    def test_disks_health(self, mock_ps):
        mock_ps.return_value = (0, json.dumps([
            {"Name": "Samsung 980", "Media": "SSD", "Bus": "NVMe", "Health": "Healthy",
             "Size": 1000000000, "Wear": 1, "Temp": 38, "Hours": 120, "ReadErr": 0, "WriteErr": 0}
        ]))
        res = systools.disks_health()
        self.assertEqual(len(res), 1)
        self.assertEqual(res[0]["Name"], "Samsung 980")

    @patch("opti.systools.run_ps")
    def test_boot_times(self, mock_ps):
        mock_ps.return_value = (0, json.dumps([
            {"Time": "2026-10-10T12:00:00", "Boot": 15000, "MainPath": 10000, "PostBoot": 5000},
            {"Time": "2026-10-09T12:00:00", "Boot": 0}
        ]))
        times = systools.boot_times(count=5)
        self.assertEqual(len(times), 1)
        self.assertEqual(times[0]["boot"], 15000)

    @patch("opti.systools.run_ps")
    def test_restore_points(self, mock_ps):
        mock_ps.return_value = (0, json.dumps([
            {"Description": "Opti Backup", "Sequence": 1, "Time": "2026-10-01T10:00:00"},
            {"Description": "Opti Backup 2", "Sequence": 2, "Time": "2026-10-02T10:00:00"}
        ]))
        points = systools.restore_points()
        self.assertEqual(len(points), 2)
        self.assertEqual(points[0]["Sequence"], 2)  # sorted reverse by Time

    @patch("opti.systools.run_ps_elevated")
    def test_create_restore_point(self, mock_elevated):
        mock_elevated.return_value = 0
        self.assertEqual(systools.create_restore_point("Test RP"), 0)
        mock_elevated.return_value = -1
        self.assertEqual(systools.create_restore_point("Test RP"), -1)

    @patch("opti.systools.run_ps")
    def test_pending_updates(self, mock_ps):
        mock_ps.return_value = (0, json.dumps(["Security Update KB123456", "Cumulative Update KB789012"]))
        updates = systools.pending_updates()
        self.assertEqual(len(updates), 2)
        self.assertIn("Security Update KB123456", updates)

        mock_ps.return_value = (1, "")
        self.assertIsNone(systools.pending_updates())

    def test_reboot_pending(self):
        reg = FakeRegistry({
            ("HKLM", r"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired", ""): (1, "")
        })
        self.assertTrue(systools.reboot_pending(reg))
        empty_reg = FakeRegistry()
        self.assertFalse(systools.reboot_pending(empty_reg))

    def test_windows_old(self):
        temp_dir = tempfile.mkdtemp()
        try:
            fake_old = os.path.join(temp_dir, "Windows.old")
            os.makedirs(os.path.join(fake_old, "Sub"), exist_ok=True)
            with open(os.path.join(fake_old, "test.txt"), "w") as f:
                f.write("hello world")
            with open(os.path.join(fake_old, "Sub", "sub.txt"), "w") as f:
                f.write("test sub")

            with patch("opti.systools.os.environ", {"SystemDrive": temp_dir.rstrip("\\")}):
                self.assertTrue(systools.windows_old_exists())
                size = systools.windows_old()
                self.assertIsNotNone(size)
                self.assertGreater(size, 0)
        finally:
            shutil.rmtree(temp_dir, ignore_errors=True)


class NetworkTests(unittest.TestCase):
    def test_mbps(self):
        self.assertAlmostEqual(network.mbps(1250000, 1.0), 10.0)
        self.assertEqual(network.mbps(1000, 0), 0.0)

    def test_link_warnings(self):
        nics = [
            {"Speed": "100 Mbps", "Desc": "Intel Gigabit Network Connection"},
            {"Speed": "1000 Mbps", "Desc": "Realtek 2.5G Gaming Controller"},
            {"Speed": "100 Mbps", "Desc": "Fast Ethernet 10/100 Adapter"}
        ]
        warns = network.link_warnings(nics)
        self.assertEqual(len(warns), 1)
        self.assertIn("Intel Gigabit", warns[0])

    def test_static_dns(self):
        reg = FakeRegistry({
            ("HKLM", r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces\{GUID-1}", "NameServer"): (1, "1.1.1.1")
        })
        self.assertTrue(network.static_dns(reg, "{GUID-1}"))
        self.assertFalse(network.static_dns(reg, "{GUID-UNKNOWN}"))

    @patch("socket.socket")
    def test_dns_time(self, mock_socket_cls):
        mock_sock = MagicMock()
        mock_socket_cls.return_value.__enter__.return_value = mock_sock
        qid = 0x1234
        # build valid dns answer packet
        header = struct.pack(">HH", qid, 0x8180) + b"\x00" * 8
        mock_sock.recvfrom.return_value = (header + b"\x00" * 4, ("1.1.1.1", 53))

        with patch("random.randint", return_value=qid):
            t = network.dns_time("1.1.1.1", "google.com")
            self.assertIsNotNone(t)

        mock_sock.recvfrom.side_effect = OSError("Timeout")
        self.assertIsNone(network.dns_time("1.1.1.1", "google.com"))

    @patch("opti.network.dns_time")
    def test_benchmark(self, mock_dns):
        mock_dns.return_value = 15.5
        progress_calls = []
        res = network.benchmark({"Cloudflare": ["1.1.1.1"]}, rounds=1,
                                progress=lambda cur, tot, name, ms: progress_calls.append((cur, tot, name, ms)))
        self.assertEqual(res["Cloudflare"], 15.5)
        self.assertEqual(len(progress_calls), 1)

    @patch("opti.network.run_ps")
    def test_adapters(self, mock_ps):
        mock_ps.return_value = (0, json.dumps([
            {"Index": 1, "Alias": "Ethernet", "Desc": "Intel Nic", "IPv4": "192.168.1.10",
             "Gateway": "192.168.1.1", "DNS": ["192.168.1.1"], "Guid": "{GUID}", "Speed": "1 Gbps"}
        ]))
        nics = network.adapters()
        self.assertEqual(len(nics), 1)
        self.assertEqual(nics[0]["Alias"], "Ethernet")

        mock_ps.return_value = (0, "invalid json output")
        self.assertEqual(network.adapters(), [])

    @patch("opti.network.run_ps_elevated")
    def test_apply_and_revert_dns(self, mock_elevated):
        mock_elevated.return_value = 0
        reg = FakeRegistry({
            ("HKLM", r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces\{GUID-1}", "NameServer"): (1, "8.8.8.8")
        })
        backup = Backup(path="")
        nics = [{"Index": 1, "Guid": "{GUID-1}", "DNS": ["8.8.8.8"]}]

        code = network.apply_dns(reg, backup, nics, ["1.1.1.1", "1.0.0.1"])
        self.assertEqual(code, 0)
        self.assertTrue(backup.has(network.BACKUP_KEY))

        code_rev = network.revert_dns(backup)
        self.assertEqual(code_rev, 0)
        self.assertFalse(backup.has(network.BACKUP_KEY))

        # Reverting when nothing is saved
        self.assertEqual(network.revert_dns(backup), 0)

    @patch("opti.network._measure")
    def test_speed_test(self, mock_measure):
        mock_measure.side_effect = [(85.0, 10000000), (35.0, 5000000)]
        res = network.speed_test()
        self.assertEqual(res["down"], 85.0)
        self.assertEqual(res["up"], 35.0)
        self.assertEqual(res["traffic"], 15000000)

    def test_measure_worker_execution(self):
        def dummy_worker(add, deadline):
            add(1000000)

        mbps_rate, total_bytes = network._measure(dummy_worker, seconds=0.2, streams=1, warmup=0.05,
                                                  progress=None, phase="down")
        self.assertEqual(total_bytes, 1000000)
        self.assertGreater(mbps_rate, 0)


class GpuTests(unittest.TestCase):
    @patch("ctypes.windll.user32.keybd_event")
    def test_quick_restart(self, mock_keybd):
        gpu.quick_restart()
        self.assertTrue(mock_keybd.called)
        self.assertGreater(mock_keybd.call_count, 4)

    def test_script_params(self):
        params = gpu.script_params("Enable", delay=30)
        self.assertIn("-Action Enable", params)
        self.assertIn("-Delay 30", params)

    @patch("opti.gpu.run_script")
    def test_full_restart(self, mock_run):
        mock_run.return_value = 0
        ok, msg = gpu.full_restart()
        self.assertTrue(ok)
        self.assertIn("перезапущено", msg)

        mock_run.return_value = None
        ok, msg = gpu.full_restart()
        self.assertFalse(ok)
        self.assertEqual(msg, "Скасовано")

        mock_run.return_value = 5
        ok, msg = gpu.full_restart()
        self.assertFalse(ok)
        self.assertIn("код 5", msg)

    @patch("opti.gpu.run_script")
    def test_set_and_remove_autorestart(self, mock_run):
        mock_run.return_value = 0
        ok, _ = gpu.set_autorestart(True, delay=10)
        self.assertTrue(ok)

        mock_run.return_value = 0
        ok, _ = gpu.set_autorestart(False)
        self.assertTrue(ok)

        mock_run.return_value = None
        ok, msg = gpu.set_autorestart(True)
        self.assertFalse(ok)
        self.assertEqual(msg, "Скасовано")

        mock_run.return_value = 0
        ok, msg = gpu.remove_autorestart()
        self.assertTrue(ok)
        self.assertIn("видалено", msg)

    def test_read_state_and_log(self):
        temp_dir = tempfile.mkdtemp()
        try:
            state_file = os.path.join(temp_dir, "gpu.json")
            log_file = os.path.join(temp_dir, "gpu.log")

            self.assertIsNone(gpu.read_state(state_file))
            with open(state_file, "w", encoding="utf-8") as f:
                json.dump({"enabled": True, "delay": 20}, f)

            state = gpu.read_state(state_file)
            self.assertEqual(state, {"enabled": True, "delay": 20})

            with open(log_file, "w", encoding="utf-8") as f:
                f.write("line 1\nline 2\nline 3\nline 4\n")
            lines = gpu.last_log_lines(n=2, path=log_file)
            self.assertEqual(lines, ["line 3", "line 4"])
        finally:
            shutil.rmtree(temp_dir, ignore_errors=True)


class ToolsTests(unittest.TestCase):
    @patch("opti.tools.open_admin_console")
    def test_console_action(self, mock_open):
        mock_open.return_value = True
        act = tools._console("Test", "dir")
        self.assertIn("Відкрито", act())

        mock_open.return_value = False
        self.assertIn("скасовано", act())

    @patch("opti.tools.run")
    def test_flush_dns(self, mock_run):
        mock_run.return_value = (0, "Successfully flushed the DNS Resolver Cache.")
        self.assertIn("очищено", tools.flush_dns())

        mock_run.return_value = (1, "Failed to flush DNS.")
        self.assertIn("Помилка", tools.flush_dns())

    @patch("subprocess.Popen")
    @patch("opti.tools.run")
    def test_restart_explorer(self, mock_run, mock_popen):
        res = tools.restart_explorer()
        self.assertEqual(res, "Провідник перезапущено")
        self.assertTrue(mock_run.called)
        self.assertTrue(mock_popen.called)

    @patch("opti.tools.shell_open")
    def test_open_action(self, mock_open):
        act = tools._open("taskmgr.exe")
        self.assertIsNone(act())
        mock_open.assert_called_with("taskmgr.exe", None)

    def test_tool_definitions(self):
        self.assertGreater(len(tools.MAINTENANCE), 4)
        self.assertGreater(len(tools.SHORTCUTS), 4)
        for t in tools.MAINTENANCE:
            self.assertTrue(t.id)
            self.assertTrue(callable(t.action))
        for t in tools.SHORTCUTS:
            self.assertTrue(t.id)
            self.assertTrue(callable(t.action))


class CommonTests(unittest.TestCase):
    @patch("ctypes.windll.shell32.IsUserAnAdmin")
    def test_is_admin(self, mock_admin):
        mock_admin.return_value = 1
        self.assertTrue(common.is_admin())
        mock_admin.return_value = 0
        self.assertFalse(common.is_admin())

    def test_formatting(self):
        self.assertEqual(common.human(1024), "1.0 КБ")
        self.assertEqual(common.human(1048576), "1.0 МБ")
        self.assertEqual(common.human(1073741824), "1.0 ГБ")
        self.assertEqual(common.duration(45), "0 хв")
        self.assertEqual(common.duration(125), "2 хв")
        self.assertEqual(common.duration(7200), "2 год 0 хв")
        self.assertEqual(common.duration(172800), "2 дні 0 год")
        self.assertEqual(common.files_word(1), "файл")
        self.assertEqual(common.files_word(2), "файли")
        self.assertEqual(common.files_word(5), "файлів")
        self.assertIn("днів тому", common.ago(10))
        self.assertIn("місяці тому", common.ago(90))
        self.assertIn("роки тому", common.ago(800))

    @patch("subprocess.run")
    def test_run_and_run_ps(self, mock_sub):
        mock_res = MagicMock(returncode=0, stdout=b"output", stderr=b"")
        mock_sub.return_value = mock_res
        code, out = common.run(["cmd", "/c", "echo", "test"])
        self.assertEqual(code, 0)
        self.assertIn("output", out)

        code_ps, out_ps = common.run_ps("Write-Output 'hello'")
        self.assertEqual(code_ps, 0)
        self.assertIn("output", out_ps)

    @patch("ctypes.windll.shell32.ShellExecuteW")
    def test_relaunch_as_admin(self, mock_exec):
        mock_exec.return_value = 42
        self.assertTrue(common.relaunch_as_admin(["--test"]))
        mock_exec.return_value = 5
        self.assertFalse(common.relaunch_as_admin())

    @patch("ctypes.windll.kernel32.GetDiskFreeSpaceExW")
    def test_free_space(self, mock_free):
        mock_free.return_value = True
        # free_space should return non-negative int
        self.assertIsInstance(common.free_space(), int)


class SchtasksTests(unittest.TestCase):
    def test_parse_and_triggers(self):
        out = json.dumps([
            {"Name": "DiscordUpdate", "Path": "\\Discord\\", "State": "Ready",
             "Author": "Discord", "Desc": "Updates", "Exec": "update.exe",
             "Triggers": ["MSFT_TaskLogonTrigger", "MSFT_TaskDailyTrigger", "UnknownTrigger"]},
            {"Name": "ManualTask", "Path": "\\", "State": "Disabled",
             "Author": "", "Desc": "", "Exec": "", "Triggers": []}
        ])
        tasks = schtasks.parse(out)
        self.assertEqual(len(tasks), 2)
        t1, t2 = tasks[0], tasks[1]
        self.assertTrue(t1.at_startup)
        self.assertIn("при вході", t1.trigger_text)
        self.assertIn("щодня", t1.trigger_text)
        self.assertIn("інше", t1.trigger_text)
        self.assertFalse(t2.at_startup)
        self.assertEqual(t2.trigger_text, "вручну")

    def test_parse_empty_or_string_trigger(self):
        self.assertEqual(schtasks.parse(""), [])
        self.assertEqual(schtasks.parse("invalid"), [])
        single = json.dumps({"Name": "Single", "Triggers": "MSFT_TaskLogonTrigger"})
        tasks = schtasks.parse(single)
        self.assertEqual(len(tasks), 1)
        self.assertEqual(tasks[0].triggers, ["MSFT_TaskLogonTrigger"])

    @patch("opti.schtasks.run_ps")
    def test_list_tasks(self, mock_ps):
        mock_ps.return_value = (0, json.dumps([{"Name": "T1", "Path": "\\", "State": "Ready"}]))
        tasks = schtasks.list_tasks()
        self.assertEqual(len(tasks), 1)

    @patch("opti.schtasks.run_ps")
    @patch("opti.schtasks.run_ps_elevated")
    def test_set_enabled(self, mock_elevated, mock_ps):
        task = schtasks.Task("TestTask", "\\", False, "", "", "", [])
        mock_ps.return_value = (0, "")
        self.assertTrue(schtasks.set_enabled(task, True, elevated=False))
        self.assertTrue(task.enabled)

        mock_ps.return_value = (5, "")
        self.assertFalse(schtasks.set_enabled(task, False, elevated=False))

        mock_elevated.return_value = 0
        self.assertTrue(schtasks.set_enabled(task, False, elevated=True))
        self.assertFalse(task.enabled)

        mock_elevated.return_value = None
        self.assertIsNone(schtasks.set_enabled(task, True, elevated=True))


class AppxTests(unittest.TestCase):
    def test_is_protected(self):
        self.assertTrue(appx.is_protected("Microsoft.WindowsStore"))
        self.assertTrue(appx.is_protected("Microsoft.WindowsCalculator"))
        self.assertFalse(appx.is_protected("Clipchamp.Clipchamp"))

    def test_match_and_parse(self):
        raw = json.dumps([
            {"Name": "Clipchamp.Clipchamp", "Full": "Clipchamp.Clipchamp_1.0_x64"},
            {"Name": "Microsoft.WindowsCalculator", "Full": "Calc_1.0_x64"}
        ])
        packages = appx.parse_list(raw)
        matched = appx.match(packages)
        self.assertEqual(len(matched), 1)
        self.assertEqual(matched[0].package, "Clipchamp.Clipchamp")
        self.assertEqual(matched[0].title, "Clipchamp")

    def test_remove_script_validation(self):
        with self.assertRaises(ValueError):
            appx.remove_script(["bad'name"])
        with self.assertRaises(ValueError):
            appx.remove_script([""])
        script = appx.remove_script(["ValidPackage1", "ValidPackage2"])
        self.assertIn("Remove-AppxPackage", script)

    @patch("opti.appx.run_ps")
    def test_installed_and_remove(self, mock_ps):
        mock_ps.return_value = (0, json.dumps([{"Name": "Clipchamp.Clipchamp", "Full": "Clipchamp_1.0"}]))
        apps = appx.installed()
        self.assertEqual(len(apps), 1)

        mock_ps.return_value = (1, "")
        self.assertIsNone(appx.installed())

        # Test remove
        mock_ps.return_value = (0, "OK Clipchamp_1.0\n")
        results = appx.remove(apps)
        self.assertEqual(len(results), 1)
        self.assertTrue(results[0][1])

        # Test remove empty
        self.assertEqual(appx.remove([]), [])


class AudioTests(unittest.TestCase):
    def setUp(self):
        self.temp_dir = tempfile.mkdtemp()

    def tearDown(self):
        shutil.rmtree(self.temp_dir, ignore_errors=True)

    def test_config_dir(self):
        reg = FakeRegistry({
            ("HKLM", r"SOFTWARE\EqualizerAPO", "ConfigPath"): (1, self.temp_dir)
        })
        self.assertEqual(audio.config_dir(reg), self.temp_dir)

    def test_preset_text_and_config(self):
        self.assertIn("Preamp: 0 dB", audio.preset_text("flat"))
        self.assertIn("Include: opti-preset.txt", audio.config_text())

    def test_current_preset(self):
        self.assertIsNone(audio.current(self.temp_dir))
        with open(os.path.join(self.temp_dir, audio.CONFIG_FILE), "w", encoding="utf-8") as f:
            f.write("Include: opti-preset.txt\n")
        with open(os.path.join(self.temp_dir, audio.PRESET_FILE), "w", encoding="utf-8") as f:
            f.write("# Opti: steps\n")
        self.assertEqual(audio.current(self.temp_dir), "steps")

    def test_apply_and_disable(self):
        staging = os.path.join(self.temp_dir, "staging")
        config_path = os.path.join(self.temp_dir, audio.CONFIG_FILE)
        with open(config_path, "w", encoding="utf-8") as f:
            f.write("Original User Config\n")

        ok = audio.apply(self.temp_dir, "steps", admin=True, staging=staging)
        self.assertTrue(ok)
        self.assertEqual(audio.current(self.temp_dir), "steps")
        self.assertTrue(os.path.isfile(os.path.join(self.temp_dir, audio.BACKUP_FILE)))

        ok_dis = audio.disable(self.temp_dir, admin=True, staging=staging)
        self.assertTrue(ok_dis)
        with open(config_path, "r", encoding="utf-8") as f:
            self.assertEqual(f.read(), "Original User Config\n")


class ProcessesTests(unittest.TestCase):
    def test_group_properties(self):
        g_sys = processes.Group("csrss.exe", pids=[100])
        self.assertTrue(g_sys.protected)
        self.assertEqual(g_sys.title, "csrss")

        g_self = processes.Group("mytool.exe", pids=[os.getpid()])
        self.assertTrue(g_self.protected)

        g_user = processes.Group("notepad.exe", pids=[999999])
        self.assertFalse(g_user.protected)
        self.assertEqual(g_user.title, "notepad")

    @patch("psutil.process_iter")
    def test_process_table_snapshot(self, mock_iter):
        p1 = MagicMock(pid=101, info={"name": "test.exe", "exe": "C:\\test.exe", "memory_info": MagicMock(rss=50000)})
        p1.cpu_percent.return_value = 10.0
        mock_iter.return_value = [p1]

        pt = processes.ProcessTable()
        snap1 = pt.snapshot()
        self.assertEqual(len(snap1), 1)
        self.assertEqual(snap1[0].name, "test.exe")

        snap2 = pt.snapshot()
        self.assertEqual(len(snap2), 1)

    def test_terminate_protected(self):
        g = processes.Group("explorer.exe", pids=[123])
        self.assertEqual(processes.terminate(g), 0)


class HistoryTests(unittest.TestCase):
    def setUp(self):
        self.temp_dir = tempfile.mkdtemp()
        self.history_path = os.path.join(self.temp_dir, "history.json")

    def tearDown(self):
        shutil.rmtree(self.temp_dir, ignore_errors=True)

    def test_add_and_entries(self):
        h = history.History(self.history_path)
        e1 = h.add("clean", "Очищення кешу", "500 МБ", bytes=500 * 1024**2)
        e2 = h.add("tweak_on", "Твік", "Увімкнено")
        self.assertEqual(len(h.entries()), 2)
        self.assertEqual(h.entries()[0]["title"], "Твік")
        self.assertEqual(h.entries(newest_first=False)[0]["title"], "Очищення кешу")
        self.assertEqual(h.total_freed(), 500 * 1024**2)

        h2 = history.History(self.history_path)
        self.assertEqual(len(h2.entries()), 2)

    def test_freed_by_day(self):
        h = history.History(self.history_path)
        now = time.time()
        h.add("clean", "Очищення сьогодні", bytes=1000)
        by_day = h.freed_by_day(days=7, now=now)
        self.assertEqual(len(by_day), 7)
        today_key = time.strftime("%d.%m", time.localtime(now))
        self.assertGreaterEqual(by_day.get(today_key, 0), 1000)


class CleanerExtraTests(unittest.TestCase):
    def setUp(self):
        self.temp_dir = tempfile.mkdtemp()

    def tearDown(self):
        shutil.rmtree(self.temp_dir, ignore_errors=True)

    def test_remove_file(self):
        fpath = os.path.join(self.temp_dir, "test.tmp")
        with open(fpath, "w") as f:
            f.write("test")
        self.assertTrue(cleaner.remove_file(fpath))
        self.assertFalse(os.path.exists(fpath))
        # Nonexistent file returns True
        self.assertTrue(cleaner.remove_file(fpath))

    @patch("ctypes.windll.shell32.SHEmptyRecycleBinW")
    @patch("opti.cleaner.recycle_bin_info")
    def test_empty_recycle_bin(self, mock_info, mock_empty):
        mock_info.return_value = (1000, 5)
        mock_empty.return_value = 0
        freed, count, skipped = cleaner.empty_recycle_bin()
        self.assertEqual((freed, count, skipped), (1000, 5, 0))

        mock_empty.return_value = 1
        freed, count, skipped = cleaner.empty_recycle_bin()
        self.assertEqual((freed, count, skipped), (0, 0, 5))

        mock_info.return_value = (0, 0)
        self.assertEqual(cleaner.empty_recycle_bin(), (0, 0, 0))

    def test_clean_category(self):
        sub = os.path.join(self.temp_dir, "cache")
        os.makedirs(sub, exist_ok=True)
        fpath = os.path.join(sub, "data.tmp")
        with open(fpath, "w") as f:
            f.write("sample cache data")
        cat = cleaner.Category("test", "Test Category", "Desc", lambda: [self.temp_dir], min_age_hours=0)
        freed, deleted, skipped = cleaner.clean(cat)
        self.assertGreater(freed, 0)
        self.assertEqual(deleted, 1)
        self.assertEqual(skipped, 0)


class DiskScanExtraTests(unittest.TestCase):
    def test_node_items_and_overflow(self):
        n = diskscan.Node("root", "C:\\root")
        n.other_files = 500
        for i in range(50):
            n.files.append((100, f"file_{i}.txt"))
        items = n.items(limit=10)
        self.assertEqual(len(items), 11)
        self.assertEqual(items[-1][0], "Інші файли")

    @patch("ctypes.windll.shell32.SHFileOperationW")
    def test_to_recycle_bin(self, mock_sh):
        self.assertTrue(diskscan.to_recycle_bin([]))
        mock_sh.return_value = 0
        self.assertTrue(diskscan.to_recycle_bin([r"C:\test.txt"]))
        mock_sh.return_value = 1
        self.assertFalse(diskscan.to_recycle_bin([r"C:\test.txt"]))


class SettingsExtraTests(unittest.TestCase):
    def test_settings_set_autostart_registry(self):
        reg = FakeRegistry()
        ok = settings_module.set_autostart(reg, enabled=True, elevated=False)
        self.assertTrue(ok)
        self.assertTrue(settings_module.autostart_enabled(reg))

        ok_off = settings_module.set_autostart(reg, enabled=False)
        self.assertTrue(ok_off)
        self.assertFalse(settings_module.autostart_enabled(reg))

    @patch("opti.settings._run_admin_ps")
    def test_settings_set_autostart_elevated(self, mock_ps):
        reg = FakeRegistry()
        mock_ps.return_value = 0
        self.assertTrue(settings_module.set_autostart(reg, enabled=True, elevated=True))
        self.assertTrue(settings_module.set_autostart(reg, enabled=False, had_task=True))


if __name__ == "__main__":
    unittest.main()
