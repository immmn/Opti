"""Тести інтерактивних сторінок інтерфейсу: disk, settings, history, display, apps, system."""

import os
import shutil
import tempfile
import time
import tkinter as tk
import unittest
from unittest.mock import MagicMock, patch

from opti import diskscan, installer, network, schtasks, startup, sysinfo
from opti.score import Part
from opti.sysinfo import Drive, SystemInfo
from opti.ui import app as app_module, widgets as w
from opti.ui.app import App
from opti.ui.page_apps import AppsPage
from opti.ui.page_disk import DiskPage
from opti.ui.page_display import DisplayPage, ScreenTest, gpu_tips
from opti.ui.page_history import HistoryPage
from opti.ui.page_settings import SettingsPage
from opti.ui.page_startup import StartupPage
from opti.ui.page_system import SystemPage


class PagesTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        from tests.isolation import redirect_user_data
        redirect_user_data()  # не писати в справжні налаштування та історію користувача
        w.apply_theme(w.DARK)
        orig_settings, orig_history = app_module.Settings, app_module.History
        orig_heal = app_module.settings_module.heal_autostart
        app_module.Settings = lambda: {
            "theme": "dark", "accent": "brand", "animations": True,
            "tray": False, "minimize_to_tray": False, "autostart": False,
            "autostart_cmd": "", "run_as_admin": False, "auto_clean": "off",
            "last_auto_clean": 0, "low_disk_alert": True,
            "always_on_top": False, "always_on_top_combo": "win+ctrl+t",
        }
        app_module.History = lambda: orig_history(path="")
        app_module.settings_module.heal_autostart = lambda reg, s: None

        cls.app = App("overview", hidden=True)
        cls.app.stop_tray()
        app_module.Settings, app_module.History = orig_settings, orig_history
        app_module.settings_module.heal_autostart = orig_heal

    @classmethod
    def tearDownClass(cls):
        cls.app.root.destroy()

    def test_disk_page_interactive(self):
        page = DiskPage(self.app.host, self.app)
        try:
            # 1. Map scanning and drill-down
            root = diskscan.Node("C:", "C:\\")
            root.size = 100 * 1024**3
            sub = diskscan.Node("Games", "C:\\Games", parent=root)
            sub.size = 60 * 1024**3
            sub.files = [(60 * 1024**3, "game.exe")]
            root.dirs = [sub]
            root.files = [(40 * 1024**3, "pagefile.sys")]
            stats = diskscan.ScanStats()
            stats.files = 5000
            stats.top = [(40 * 1024**3, "C:\\pagefile.sys")]

            page._scanned((root, stats))
            self.assertEqual(page.node, root)
            self.assertTrue(page.side_list.winfo_children())

            # Drill down into subnode and go up
            page.open_node(sub, from_rect=(10, 10, 50, 50))
            self.assertEqual(page.node, sub)
            page.go_up()
            self.assertEqual(page.node, root)

            # Test mouse events on canvas
            page.rects = [((0, 0, 100, 100), ("Games", sub.size, sub, sub.path), "teal")]
            fake_event = MagicMock(x=50, y=50)
            page._on_motion(fake_event)
            self.assertIsNotNone(page.hover)
            page._on_click(fake_event)
            self.assertEqual(page.node, sub)

            # Stop scan flag
            page.stop_scan()
            self.assertTrue(page.cancel)

            # 2. Big files tab
            page.select_tab("big")
            self.assertEqual(page.current_tab, "big")
            page._render_big()
            self.assertTrue(page.big_card.content.winfo_children())

            # 3. Old files tab
            page.select_tab("old")
            self.assertEqual(page.current_tab, "old")
            with patch("opti.diskscan.find_old_files", return_value=[(5000000, "C:\\old.zip", 90)]), \
                 patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(work()) if done else work()):
                page.find_old()
                self.assertTrue(page.old_vars)

            # 4. Duplicates tab
            page.select_tab("dups")
            self.assertEqual(page.current_tab, "dups")
            dup_group = [(1000, ["C:\\dup1.txt", "C:\\dup2.txt"])]
            with patch("opti.diskscan.find_duplicates", return_value=dup_group), \
                 patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(work()) if done else work()):
                page.find_dups()
            # Recycle and delete actions
            with patch.object(self.app, "ask", return_value=True), \
                 patch("opti.diskscan.to_recycle_bin", return_value=True), \
                 patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(work()) if done else work()):
                page._recycle(["C:\\Games\\game.exe"], 100, sub)
                page._delete_old()
                page._delete_dups()

            # Right click & folder picking
            with patch("tkinter.Menu.tk_popup"):
                fake_event.x_root, fake_event.y_root = 100, 100
                page._on_right_click(fake_event)

            with patch("tkinter.filedialog.askdirectory", return_value="C:\\Folder"), \
                 patch.object(page, "scan"):
                page._pick_folder()
                page._pick_old_folder()
                page._pick_dup_folder()
                page._set_drive("D")
        finally:
            page.destroy()

    def test_startup_page_interactive(self):
        page = StartupPage(self.app.host, self.app)
        try:
            # 1. Render startup items
            item1 = startup.StartupItem(
                name="Telegram", command="C:\\Telegram.exe", source="Реєстр — поточний користувач",
                approved_hive="HKCU", approved_key="Run", enabled=True,
                path="C:\\Telegram.exe", exists=True, company="Telegram FZ-LLC", description="Telegram Desktop"
            )
            item2 = startup.StartupItem(
                name="Steam", command="C:\\Steam.exe", source="Реєстр — усі користувачі",
                approved_hive="HKLM", approved_key="Run", enabled=False,
                path="C:\\Steam.exe", exists=True, company="Valve", description="Steam"
            )
            page._render([item1, item2])
            self.assertEqual(len(page.items), 2)

            # 2. Filtering
            page._set_filter("on")
            self.assertEqual(page.filter, "on")
            page._set_filter("off")
            self.assertEqual(page.filter, "off")
            page._set_filter("all")
            self.assertEqual(page.filter, "all")

            # 3. Toggle startup program
            with patch("opti.startup.set_enabled") as mock_set:
                page._toggle(f"{item1.source}|{item1.name}", False)
                mock_set.assert_called_once()

            # 4. Open location
            with patch("opti.ui.page_startup.shell_open") as mock_shell:
                page.open_location(item1)
                mock_shell.assert_called_once()

            # 5. Switch to tasks tab
            page._set_tab("tasks")
            self.assertEqual(page.tab, "tasks")

            t = schtasks.Task("MyTask", "\\MyTask", True, "Author", "Desc", "powershell.exe", ["MSFT_TaskLogonTrigger"])
            page._render_tasks([t])
            self.assertEqual(len(page.tasks), 1)

            # Toggle scheduled task
            with patch("opti.schtasks.set_enabled", return_value=True), \
                 patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(work()) if done else work()):
                var = tk.BooleanVar(value=True)
                page._toggle_task(t, False, var)

            # Switch back to apps
            page._set_tab("apps")
            self.assertEqual(page.tab, "apps")
        finally:
            page.destroy()

    def test_settings_page_interactive(self):
        page = SettingsPage(self.app.host, self.app)
        try:
            # Change themes & accents (mock apply_appearance to avoid destroying test host)
            with patch.object(self.app, "apply_appearance") as mock_apply:
                page._set_theme("light")
                self.assertEqual(self.app.settings["theme"], "light")
                page._set_theme("dark")
                self.assertEqual(self.app.settings["theme"], "dark")

                page._set_accent("ocean")
                self.assertEqual(self.app.settings["accent"], "ocean")
                mock_apply.assert_called()

            page._set_animations(False)
            self.assertFalse(self.app.settings["animations"])

            # Tray toggle with mocked tray lifecycle
            with patch.object(self.app, "start_tray") as mock_start, \
                 patch.object(self.app, "stop_tray") as mock_stop:
                page._set_tray(True)
                self.assertTrue(self.app.settings["tray"])
                mock_start.assert_called_once()
                page._set_tray(False)
                self.assertFalse(self.app.settings["tray"])
                mock_stop.assert_called_once()

            # Autostart toggle (mock app.ask so modal elevate dialog does not block)
            with patch("opti.settings.set_autostart", return_value=True), \
                 patch.object(self.app, "start_tray"), \
                 patch.object(self.app, "stop_tray"), \
                 patch.object(self.app, "ask", return_value=False), \
                 patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(work()) if done else work()):
                page._set_autostart(True)
                page._set_run_as_admin(True)

            # Install card states
            box = tk.Frame(page)
            with patch("opti.installer.can_install", return_value=True), \
                 patch("opti.installer.running_installed", return_value=False), \
                 patch("opti.installer.is_installed", return_value=False):
                page._build_install(box)
                self.assertTrue(box.winfo_children())

            with patch("opti.installer.can_install", return_value=True), \
                 patch("opti.installer.running_installed", return_value=True):
                box2 = tk.Frame(page)
                page._build_install(box2)
                self.assertTrue(box2.winfo_children())

            # Uninstall modal choices
            with patch("opti.ui.widgets.dialog", return_value=None):
                page._confirm_uninstall(([], False))

            with patch("opti.ui.widgets.dialog", return_value="keep"), \
                 patch.object(page, "_run_uninstall") as mock_run_un:
                page._confirm_uninstall(([], False))
                mock_run_un.assert_called_once_with([], False)

            # Report generation
            with patch.object(self.app, "bg") as mock_bg:
                page.make_report()
                mock_bg.assert_called_once()
        finally:
            page.destroy()

    # ---------------------------------------------------------------- історія: відкат зміни

    def _history_page(self):
        page = HistoryPage(self.app.host, self.app)
        self.addCleanup(page.destroy)
        return page

    def _history_tweak(self, available=True, applied=True):
        t = MagicMock(name="tweak")
        t.name = "Вимкнути телеметрію"
        t.id = "diagtrack"
        t.available.return_value = (available, "")
        t.is_applied.return_value = applied
        return t

    def test_revert_unavailable_tweak_asks_admin_instead(self):
        # твік вимагає прав адміністратора — відкат має просити їх, а не мовчки йти
        page = self._history_page()
        t = self._history_tweak(available=False)
        with patch.object(self.app, "require_admin") as require_admin, \
             patch.object(self.app, "ask") as ask:
            page.revert(t)
        require_admin.assert_called_once()
        ask.assert_not_called()

    def test_revert_declined_by_user_does_nothing(self):
        page = self._history_page()
        t = self._history_tweak()
        with patch.object(self.app, "ask", return_value=False), patch.object(self.app, "bg") as bg:
            page.revert(t)
        bg.assert_not_called()

    def test_revert_when_change_no_longer_applied(self):
        # користувач уже відкочив змісло вручну — Opti має сказати про це, а не мовчати
        page = self._history_page()
        t = self._history_tweak(applied=False)
        with patch.object(self.app, "ask", return_value=True), \
             patch.object(self.app, "toast") as toast, \
             patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(work())), \
             patch.object(page, "refresh"):
            page.revert(t)
        t.revert.assert_not_called()
        self.assertEqual(toast.call_args[0][1], "info")

    def test_revert_refreshes_loaded_tweaks_page(self):
        page = self._history_page()
        t = self._history_tweak()
        tweaks_page = MagicMock(loaded=True)
        self.app.pages["tweaks"] = tweaks_page
        try:
            with patch.object(self.app, "ask", return_value=True), \
                 patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(work())), \
                 patch.object(page, "refresh"):
                page.revert(t)
            tweaks_page.refresh.assert_called_once()
        finally:
            self.app.pages.pop("tweaks", None)

    def test_revert_skips_unloaded_tweaks_page(self):
        # не завантажена сторінка не має отримувати refresh — вона створиться при відкритті
        page = self._history_page()
        t = self._history_tweak()
        tweaks_page = MagicMock(loaded=False)
        self.app.pages["tweaks"] = tweaks_page
        try:
            with patch.object(self.app, "ask", return_value=True), \
                 patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(work())), \
                 patch.object(page, "refresh"):
                page.revert(t)
            tweaks_page.refresh.assert_not_called()
        finally:
            self.app.pages.pop("tweaks", None)

    def test_empty_timeline_explains_itself(self):
        page = self._history_page()
        page._render_timeline([])
        self.assertTrue(page.timeline.content.winfo_children(),
                        "порожня історія має пояснюватись, а не бути порожньою")

    def test_timeline_appends_new_entries(self):
        page = self._history_page()
        entry = {"t": 0, "kind": "clean", "title": "Очищено", "detail": "1 ГБ"}
        page._render_timeline([entry])
        before = len(page.timeline.content.winfo_children())
        page._render_timeline([entry, dict(entry, t=1)])
        self.assertEqual(len(page.timeline.content.winfo_children()) - before, 1,
                         "другий запис того ж дня додає рівно один рядок — заголовок дня спільний")

    def test_history_page_interactive(self):
        page = HistoryPage(self.app.host, self.app)
        try:
            # Add history entries
            h = self.app.history
            h.add("clean", "Очищення кешу", "500 МБ", bytes=500 * 1024**2)
            h.add("tweak_on", "Вимкнено телеметрію", tweak="diagtrack")
            h.add("dns", "Cloudflare DNS")

            page.on_show()
            self.assertTrue(page.timeline.content.winfo_children())

            # Revert action
            tweak_mock = MagicMock(name="Тестовий твік")
            tweak_mock.name = "Тестовий твік"
            tweak_mock.id = "diagtrack"
            tweak_mock.available.return_value = (True, "")
            tweak_mock.is_applied.return_value = True

            with patch.object(self.app, "ask", return_value=True):
                page.revert(tweak_mock)
                tweak_mock.revert.assert_called_once()
        finally:
            page.destroy()

    def test_display_page_and_screen_test(self):
        page = DisplayPage(self.app.host, self.app)
        try:
            # Test GPU tips
            gpu1 = MagicMock(name="NVIDIA GeForce RTX 4070", vendor_id="10de")
            gpu1.name = "NVIDIA GeForce RTX 4070"
            gpu2 = MagicMock(name="AMD Radeon RX 7900 XTX", vendor_id="1002")
            gpu2.name = "AMD Radeon RX 7900 XTX"
            mon = MagicMock(connection="HDMI")

            tips_nv = gpu_tips([gpu1], [mon])
            self.assertTrue(tips_nv)
            self.assertTrue(any("NVIDIA" in t[0] or "HDMI" in t[0] for t in tips_nv))

            tips_amd = gpu_tips([gpu2], [mon])
            self.assertTrue(tips_amd)
            self.assertTrue(any("AMD" in t[0] for t in tips_amd))

            # Test ScreenTest window
            st = ScreenTest(self.app.root)
            st.next(1)
            self.assertEqual(st.index, 1)
            st.next(-1)
            self.assertEqual(st.index, 0)
            st.top.destroy()
        finally:
            page.destroy()

    def test_apps_page_interactive(self):
        page = AppsPage(self.app.host, self.app)
        try:
            # Render catalog
            installed = {"7zip.7zip", "Mozilla.Firefox"}
            page._render_catalog(installed)
            self.assertTrue(page.catalog_box.winfo_children())

            # Render extra bloatware
            appx_item = MagicMock(package="Clipchamp", title="Clipchamp", desc="Video Editor", recommended=True)
            page._render_extra([appx_item])
            self.assertTrue(page.extra_box.winfo_children())

            # Select set & clear
            page.select_set("gamer")
            self.assertTrue(page.app_vars)
            page.clear_selection()

            # Save & open list
            with patch("tkinter.filedialog.asksaveasfilename", return_value=""), \
                 patch("tkinter.filedialog.askopenfilename", return_value=""):
                page.save_list()
                page.open_list()
        finally:
            page.destroy()

    def test_system_page_interactive(self):
        page = SystemPage(self.app.host, self.app)
        try:
            # 1. License card
            win = MagicMock(name="Windows 11 Pro", status_text="Activated", channel="Retail", partial_key="3V66T", activated=True)
            win.name = "Windows 11 Pro"
            off = MagicMock(name="Office 2021", status_text="Activated", channel="Retail", partial_key="11111", activated=True, volume=False)
            off.name = "Office 2021"
            lic = MagicMock(windows=win, bios_key="XXXXX", bios_key_desc="", office=[off], m365=False, office_c2r=None)
            page._render_license(lic)

            # 2. Security card
            c1 = MagicMock(ok=True, title="Defender", text="Працює", button=None)
            c2 = MagicMock(ok=False, title="UAC", text="Вимкнено", button="Увімкнути", target="ms-settings:")
            page._render_security([c1, c2])

            # 3. Disks card
            disks = [{"Name": "Samsung 980", "Media": "SSD", "Bus": "NVMe", "Health": "Healthy",
                      "Size": 1000000000, "Wear": 2, "Temp": 39, "Hours": 500}]
            page._render_disks(disks)

            # 4. Boot times card
            boot = [{"time": "2026-10-10T10:00:00", "boot": 14500, "main": 10000, "post": 4500}]
            page._render_boot(boot)

            # 5. Restore points card
            points = [{"Time": "2026-10-01T12:00:00", "Description": "Перед оновленням", "Sequence": 1}]
            page._render_points(points)

            # 6. GPU tick update
            self.app.monitor.gpu = {
                "name": "NVIDIA GeForce RTX 4070",
                "driver": "555.85",
                "temp": 42.0,
                "util": 15.0,
                "mem_used": 2000,
                "mem_total": 12000,
                "fan": 30.0,
            }
            page.on_tick()
            self.assertEqual(page.gpu_stats["driver"].cget("text"), "555.85")
            self.assertEqual(page.gpu_stats["temp"].cget("text"), "42°C")

            # 7. Actions with sync bg
            with patch("opti.systools.create_restore_point", return_value=0), \
                 patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(work()) if done else work()):
                page.create_point()

            with patch("opti.systools.pending_updates", return_value=["KB5031455"]), \
                 patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(work()) if done else work()):
                page.check_updates()
        finally:
            page.destroy()


if __name__ == "__main__":
    unittest.main()
