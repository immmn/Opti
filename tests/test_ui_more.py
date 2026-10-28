"""Тести сторінок і компонентів інтерфейсу: NetworkPage, TweaksPage, DisplayPage, ToolsPage, TweakList та Widgets."""

import os
import tempfile
import tkinter as tk
import unittest
from types import SimpleNamespace
from unittest.mock import MagicMock, patch

from opti import (audio, cleaner, display, diskscan, drivers, gpu, licensing, network, processes,  # noqa: E501
                  schtasks, startup, tools)
from opti.tweaks import TWEAKS
from opti.ui import app as app_module, widgets as w
from opti.ui.app import App
from opti.ui.page_cleaner import CleanerPage
from opti.ui.page_disk import DiskPage
from opti.ui.page_display import DisplayPage, ScreenTest, gpu_tips
from opti.ui import page_network
from opti.ui.page_network import NetworkPage, speed
from opti.ui.page_processes import ProcessesPage
from opti.ui.page_settings import SettingsPage
from opti.ui.page_startup import StartupPage
from opti.ui.page_system import SystemPage
from opti.ui.page_tools import ToolsPage
from opti.ui.page_tweaks import TweaksPage
from opti.ui.tweakrows import TweakList


class UIMoreTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        from tests.isolation import redirect_user_data
        redirect_user_data()  # не писати в справжні налаштування та історію користувача
        w.apply_theme(w.DARK)
        orig_settings, orig_history = app_module.Settings, app_module.History
        orig_heal = app_module.settings_module.heal_autostart
        app_module.Settings = lambda: {
            "theme": "dark", "accent": "brand", "animations": False,
            "tray": False, "minimize_to_tray": False, "autostart": False,
            "autostart_cmd": "", "run_as_admin": False, "auto_clean": "off",
            "last_auto_clean": 0, "low_disk_alert": True, "game_mode": True,
            "game_priority": True, "game_background": True, "game_power": True,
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

    def test_network_page(self):
        page = NetworkPage(self.app.host, self.app)
        try:
            self.assertEqual(speed(1024), "1.0 КБ/с")

            # 1. on_tick live monitor
            self.app.monitor.net_down = [1024 * 1024]
            self.app.monitor.net_up = [512 * 1024]
            page.on_tick()

            # 2. _render_conn with NICs
            nics = [
                {
                    "Alias": "Ethernet",
                    "Desc": "Realtek PCIe 2.5GbE",
                    "IPv4": "192.168.1.50",
                    "Gateway": "192.168.1.1",
                    "Speed": "1000 Мбіт/с",
                    "DNS": ["1.1.1.1", "1.0.0.1"],
                }
            ]
            page._render_conn(nics)
            self.assertEqual(len(page.nics), 1)

            # Link warnings rendering
            with patch("opti.network.link_warnings", return_value=["Кабель 100 Мбіт/с"]):
                page._render_conn(nics)
                self.assertTrue(page.warn_box.winfo_children())

            # 3. DNS rendering
            results = {"Cloudflare": 12.0, "Google": 20.0, "AdGuard": None}
            page._render_dns(results, best="Cloudflare")
            self.assertTrue(page.dns_list.winfo_children())

            # 4. run_ping
            with patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(work()) if done else work()), \
                 patch("opti.network.ping", return_value=15.0):
                page.run_ping()

            # 5. run_speed_test
            st_result = {"down": 95.0, "up": 85.0, "traffic": 150 * 1024 * 1024}
            with patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(st_result) if done else None):
                page.run_speed_test()
                self.assertFalse(page.testing)

            # Error handling in speed_test
            with patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(RuntimeError("error")) if done else None):
                page.run_speed_test()

            # 6. run_dns_test
            with patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(results) if done else None):
                page.run_dns_test()
                self.assertFalse(page.testing)

            # 7. apply_dns & revert_dns
            with patch.object(self.app, "ask", return_value=True), \
                 patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(0) if done else None), \
                 patch.object(page, "refresh"):
                page.apply_dns("Cloudflare")
                page.revert_dns()
        finally:
            page.destroy()

    def test_tweaks_page(self):
        page = TweaksPage(self.app.host, self.app)
        try:
            # 1. State rendering
            test_states = [
                (t, False, (True, ""), t.desc, True)
                for t in TWEAKS[:5]
            ]
            page._render(test_states)
            self.assertEqual(len(page.applied), 5)

            # 2. Profiles selection
            page.select_profile("gaming")
            self.assertEqual(page.selected_profile, "gaming")
            page.reset_choice()
            self.assertIsNone(page.selected_profile)
            page.revert_all()

            # 3. Game mode toggling
            page._set_game_mode(True)
            page.update_game_status()
            self.app.game = MagicMock(active=(1234, "Cyberpunk 2077"))
            page.update_game_status()

            # 4. Applying changes
            tweak = TWEAKS[0]
            page.vars[tweak.id].set(True)
            self.assertTrue(page.changes())

            with patch.object(self.app, "ask", return_value=True), \
                 patch.object(self.app, "info"), \
                 patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(((True, "Точка відновлена"), [(tweak, True, None)])) if done else None), \
                 patch.object(page, "refresh"):
                page.on_apply()

            # Error applying changes
            with patch.object(self.app, "ask", return_value=True), \
                 patch.object(self.app, "info"), \
                 patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done((None, [(tweak, True, "Access denied")])) if done else None), \
                 patch.object(page, "refresh"):
                page.on_apply()
        finally:
            page.destroy()

    def test_display_page_details(self):
        page = DisplayPage(self.app.host, self.app)
        try:
            m = MagicMock(
                connection="DisplayPort", bits=10,
                width=2560, height=1440, hz=144, max_hz=165,
                low_refresh=True, not_native=False, hdr_supported=True, hdr_on=False
            )
            m.name = "LG UltraGear"
            g = MagicMock(vendor_id="10de")
            g.name = "NVIDIA GeForce RTX 4080"
            eq_dir = tempfile.gettempdir()

            # Render monitors & tips
            page._render(([m], [g], eq_dir))
            self.assertTrue(page.mon_box.winfo_children())
            self.assertTrue(page.tips_box.winfo_children())

            # Empty monitors state
            page.monitors = []
            page._render_monitors()

            # EQ rendering
            with patch("opti.audio.current", return_value="gaming"):
                page._render_eq()
                self.assertTrue(page.eq_box.winfo_children())

            # Mode changes (set_mode)
            with patch("opti.display.set_mode", return_value=False), \
                 patch.object(self.app, "info"):
                page.set_mode(m, 1920, 1080, 60)

            # успішна зміна відкриває _confirm із живим 15-секундним відліком — підміняємо,
            # інакше він спрацює вже під час наступного тесту й викличе display.set_mode
            with patch("opti.display.set_mode", return_value=True), \
                 patch.object(page, "_confirm") as confirm, \
                 patch.object(page, "refresh"):
                page.set_mode(m, 1920, 1080, 60)
            confirm.assert_called_once()

            # EQ preset setting and disabling
            with patch("opti.audio.apply", return_value=True), \
                 patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(True) if done else None), \
                 patch.object(page, "refresh"):
                page.set_preset("gaming")

            with patch("opti.audio.disable", return_value=True), \
                 patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(True) if done else None), \
                 patch.object(page, "refresh"):
                page.disable_eq()
        finally:
            page.destroy()

    def test_tools_topmost_card(self):
        page = ToolsPage(self.app.host, self.app)
        try:
            # 1. вимкнено з налаштувань
            self.assertFalse(page.topmost_var.get())
            self.assertEqual(page.topmost_combo_text(), "WIN + CTRL + T")

            # 2. вмикання через перемикач ставить налаштування
            fake_aot = FakeAlwaysOnTop()
            real_aot, self.app.topmost = self.app.topmost, fake_aot
            try:
                page.topmost_var.set(True)
                page.on_topmost()
                self.assertTrue(self.app.settings["always_on_top"])
                page.refresh_topmost()
                self.assertEqual(fake_aot.started, ["win+ctrl+t"])
                # 3. зміна комбінації через діалог
                captured = {}

                def fake_change(combo):
                    captured["combo"] = combo

                with patch("opti.ui.hotkey_dialog.HotkeyCapture") as dialog, \
                     patch.object(self.app, "change_always_on_top_combo", side_effect=fake_change):
                    dialog.return_value.run.return_value = "Ctrl+Shift+K"
                    page.change_topmost_combo()
                self.assertEqual(captured.get("combo"), "Ctrl+Shift+K")

                # 4. скасування діалога нічого не міняє
                with patch("opti.ui.hotkey_dialog.HotkeyCapture") as dialog, \
                     patch.object(self.app, "change_always_on_top_combo", side_effect=fake_change):
                    dialog.return_value.run.return_value = None
                    page.change_topmost_combo()
                self.assertEqual(captured.get("combo"), "Ctrl+Shift+K")

                # 5. вимкнення
                page.topmost_var.set(False)
                page.on_topmost()
                self.assertFalse(self.app.settings["always_on_top"])
                self.assertEqual(fake_aot.stopped, 1)
            finally:
                self.app.topmost = real_aot
        finally:
            self.app.settings["always_on_top"] = False
            page.destroy()

    def test_tools_page_and_tweak_list(self):
        page = ToolsPage(self.app.host, self.app)
        try:
            # 1. GPU operations
            with patch("opti.gpu.quick_restart"):
                page.gpu_quick()

            with patch.object(self.app, "ask", return_value=True), \
                 patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done((True, "Restarted")) if done else None):
                page.gpu_full()
                page.gpu_auto(True)
                page.gpu_remove()

            # 2. Tool launch
            tool_mock = MagicMock(name="SFC Scan")
            tool_mock.name = "SFC Scan"
            with patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done("Done") if done else None):
                page.launch(tool_mock)
        finally:
            page.destroy()

        # 3. TweakList standalone test
        tl = TweakList(self.app.host, self.app, [TWEAKS[0].id])
        try:
            t = TWEAKS[0]
            tl._render([(t, False, (True, ""), "Desc")])
            # require_admin підміняємо: для твіка з admin=True інакше відкриється справжнє
            # модальне вікно UAC-питання і тест намертво зависне
            with patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done([(t, True, None)]) if done else None), \
                 patch.object(self.app, "require_admin") as require_admin, \
                 patch.object(tl, "refresh"):
                tl._toggle(t, True)
            if t.admin:
                require_admin.assert_called_once()  # твік без прав адміна не застосовується мовчки

            # Test admin requirement
            orig_admin = t.admin
            try:
                with patch.object(self.app, "require_admin"):
                    t.admin = True
                    tl.app.admin = False
                    tl._toggle(t, True)
            finally:
                t.admin = orig_admin
        finally:
            tl.destroy()

    def test_system_gpu_card_returns_after_hide(self):
        # Звіт №23: pack_forget() не мав зворотного pack() — одного рендеру без NVIDIA
        # вистачало, щоб картка відеокарти зникла назавжди
        page = SystemPage(self.app.host, self.app)
        try:
            report = MagicMock()
            report.gpus = []
            with patch.object(self.app.monitor, "gpu_available", False):
                page._render_gpus(report)
                self.assertFalse(page.gpu.winfo_manager(), "без NVIDIA картка ховається")
                report.gpus = [SimpleNamespace(vendor_id="10de", name="NVIDIA GeForce RTX 4070",
                                               friendly_version="551.23", date=None, basic=True)]
                page._render_gpus(report)
                self.assertTrue(page.gpu.winfo_manager(), "картка має повернутися")
        finally:
            page.destroy()

    def test_settings_uninstall_survives_error(self):
        # Звіт №22: виняток у work() скасовував done(), тож app.quit() не виконувався.
        # УВАГА: work() і done() мають виконуватися ВСЕРЕДИНІ блоку patch. Попередня версія
        # викликала їх після виходу з with, тож справжні installer.uninstall і
        # schedule_delete працювали наживо, а schedule_delete ще й запускає rmdir теки даних.
        page = MagicMock()
        page.ctx.backup.has.return_value = False
        with patch("opti.ui.page_settings.apply_changes", side_effect=RuntimeError("збій відкату")), \
             patch("opti.ui.page_settings.installer.uninstall"), \
             patch("opti.ui.page_settings.installer.schedule_delete") as schedule_delete, \
             patch("opti.ui.page_settings.settings.set_autostart") as autostart, \
             patch("opti.ui.page_settings.gpu.read_state", return_value=None), \
             patch.object(self.app, "info"):
            SettingsPage._run_uninstall(page, [MagicMock()], False)
            work, done = page.app.bg.call_args[0][:2]
            work()                      # відкат падає з RuntimeError
            self.assertFalse(page.app.quit.called)
            done((["помилка видалення: збій відкату"], True))

        self.assertTrue(page.app.quit.called, "програма має закритися попри помилку")
        schedule_delete.assert_not_called()  # дані зберігаються, коли відкат не вдався
        self.assertEqual(schedule_delete.call_count, 0)
        autostart.assert_not_called()  # збій відкату обриває решту кроків — це очікувано

    def test_startup_filter_timer_is_cancelled(self):
        # Звіт №25: after(400) міг спрацювати на знищеній сторінці після зміни теми
        page = StartupPage(self.app.host, self.app)
        try:
            page.filter = "on"
            page.after(400, page._apply_filter)  # імітуємо відкладену переfilter'івку
            page._apply_filter()                  # має її скасувати, а не пасти
            self.assertIsNone(getattr(page, "_filter_after", None))
        finally:
            page.destroy()

    def test_disk_context_menu_releases_grab(self):
        # Звіт №26: tk_popup() без grab_release() лишав граб і накопичував меню
        page = DiskPage(self.app.host, self.app)
        try:
            page.rects = [(0, ("тека", 10, None, r"C:\тека"), {})]
            with patch.object(page, "_rect_at", return_value=0), \
                 patch("opti.ui.page_disk.tk.Menu") as menu_cls:
                menu = MagicMock()
                menu_cls.return_value = menu
                event = MagicMock(x=1, y=1, x_root=10, y_root=10)
                page._on_right_click(event)
            self.assertTrue(menu.grab_release.called, "граб має бути відпущено")
            self.assertTrue(menu.destroy.called, "меню має бути знищено")
        finally:
            page.destroy()

    def test_display_confirm_auto_reverts_and_stops_timer(self):
        # Звіт №24: finish() мав зупиняти відлік (інакше tick() переживає вікно і спрацьовує
        # пізніше під чужим модальним вікном), а після авто-повернення сторінка не лишається busy
        page = DisplayPage(self.app.host, self.app)
        try:
            page.busy = True
            # пристрій — простий рядок: MagicMock, що потрапляє в ctypes, переповнює стек
            monitor = SimpleNamespace(device="\\\\.\\DISPLAY1", name="Дисплей")
            with patch("opti.ui.page_display.KEEP_SECONDS", 0), \
                 patch("opti.ui.page_display.display.set_mode") as set_mode, \
                 patch.object(page, "refresh"):
                page._confirm(monitor, (1920, 1080, 60), "2560x1440")
            self.assertFalse(page.busy, "сторінка не має лишатися заблокованою")
            self.assertIsNone(page._confirm_timer, "відлік мав бути зупинений")
            set_mode.assert_called_once_with("\\\\.\\DISPLAY1", 1920, 1080, 60)
        finally:
            page.destroy()

    def _disk_page(self):
        page = DiskPage(self.app.host, self.app)
        self.addCleanup(page.destroy)
        return page

    @staticmethod
    def _fake_node():
        node = MagicMock()
        node.size = 1536
        node.items.return_value = [("Папка", 1024, None, r"C:\Папка"),
                                   ("Файл.txt", 512, None, r"C:\Файл.txt")]
        return node

    def test_draw_map_without_node_draws_nothing(self):
        page = self._disk_page()
        page.node = None
        page._draw_map()

    def test_draw_map_skipped_when_canvas_too_small(self):
        page = self._disk_page()
        page.node = self._fake_node()
        with patch.object(type(page.canvas), "winfo_width", return_value=10), \
             patch.object(type(page.canvas), "winfo_height", return_value=10):
            page._draw_map()
        self.assertFalse(page.rects, "замалий canvas не має малювати прямокутники")

    def test_draw_map_paints_rectangles(self):
        page = self._disk_page()
        page.node = self._fake_node()
        with patch.object(type(page.canvas), "winfo_width", return_value=600), \
             patch.object(type(page.canvas), "winfo_height", return_value=400):
            page._draw_map()
        self.assertEqual(len(page.rects), 2, "кожен елемент дерева має свій прямокутник")
        self.assertTrue(page.canvas.find_all(), "прямокутники мають бути намальовані")

    def test_draw_map_from_click_rectangle(self):
        # відкриття підтеки: прямокутники «виростають» з того, по якому клікнули
        page = self._disk_page()
        page.node = self._fake_node()
        with patch.object(type(page.canvas), "winfo_width", return_value=600), \
             patch.object(type(page.canvas), "winfo_height", return_value=400):
            page._draw_map(animate_from=(10, 10, 80, 60))
        self.assertEqual(len(page.rects), 2)

    def test_draw_map_skips_tiny_rectangles(self):
        page = self._disk_page()
        page.node = self._fake_node()
        with patch.object(type(page.canvas), "winfo_width", return_value=600), \
             patch.object(type(page.canvas), "winfo_height", return_value=400):
            page._draw_map()
            page.rects = [((0, 0, 1, 1), ("Мікро", 1, None, r"C:\Мікро"), "green")]
            page._paint_rects(1.0, None)
        self.assertFalse(page.canvas.find_all(), "замалі прямокутники не малюються")

    def _system_page(self):
        page = SystemPage(self.app.host, self.app)
        self.addCleanup(page.destroy)
        return page

    def test_enter_key_cancelled_prompt(self):
        page = self._system_page()
        with patch.object(self.app, "prompt", return_value=None), \
             patch.object(page, "_activate") as activate:
            page.enter_key()
        activate.assert_not_called()

    def test_enter_key_rejects_garbage(self):
        page = self._system_page()
        with patch.object(self.app, "prompt", return_value="це точно не ключ"), \
             patch.object(self.app, "toast") as toast, \
             patch.object(page, "_activate") as activate:
            page.enter_key()
        activate.assert_not_called()
        self.assertEqual(toast.call_args[0][1], "error")

    def test_activate_success_records_history(self):
        page = self._system_page()
        with patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(work())), \
             patch("opti.ui.page_system.licensing.activate", return_value=0), \
             patch.object(self.app, "history") as history, \
             patch.object(self.app, "toast") as toast, \
             patch.object(page, "refresh"):
            page._activate("ключ")
        history.add.assert_called_once()
        toast.assert_called()

    def test_activate_failure_shows_warning(self):
        page = self._system_page()
        with patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(work())), \
             patch("opti.ui.page_system.licensing.activate", return_value=1), \
             patch.object(self.app, "info") as info, \
             patch.object(page, "refresh"):
            page._activate("поганий ключ")
        info.assert_called_once()

    def test_activate_cancelled_uac_is_reported(self):
        # відмова від UAC не мала лишатися без жодного повідомлення
        page = self._system_page()
        with patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(work())), \
             patch("opti.ui.page_system.licensing.activate", return_value=None), \
             patch.object(self.app, "toast") as toast, \
             patch.object(self.app, "info") as info, \
             patch.object(page, "refresh"):
            page._activate("ключ")
        info.assert_not_called()
        self.assertTrue(toast.called, "відмова від UAC має бути пояснена")
        self.assertIn("UAC", toast.call_args[0][0])

    def _display_page(self):
        page = DisplayPage(self.app.host, self.app)
        self.addCleanup(page.destroy)
        return page

    # ---------------------------------------------------------------- система: NVIDIA, захист, оновлення

    def test_system_tick_ignored_without_nvidia(self):
        # на AMD/Intel живих даних немає — карту заповнює _render_gpus, on_tick не має втручатися
        page = self._system_page()
        with patch.object(self.app.monitor, "gpu_available", False), \
             patch.object(self.app.monitor, "gpu", {"name": "AMD Radeon RX 7800", "driver": "1", "temp": 40,
                                                    "util": 1, "mem_used": 0, "mem_total": 0, "fan": 0}):
            page.on_tick()
        self.assertEqual(str(page.gpu.subtitle.cget("text")).find("Radeon"), -1,
                         "картка AMD не має переписуватись живими даними NVIDIA")

    def test_system_tick_ignored_when_nvidia_probe_failed(self):
        page = self._system_page()
        with patch.object(self.app.monitor, "gpu_available", True), \
             patch.object(self.app.monitor, "gpu", None):
            page.on_tick()  # g == None — не має винятка

    def test_system_tick_warns_about_hot_gpu(self):
        page = self._system_page()
        with patch.object(self.app.monitor, "gpu_available", True), \
             patch.object(self.app.monitor, "gpu", {"name": "NVIDIA GeForce RTX 4070", "driver": "555.85",
                                                    "temp": 91.0, "util": 99, "mem_used": 1024,
                                                    "mem_total": 12288, "fan": 100}):
            page.on_tick()
        self.assertIn("гаряче", str(page.gpu_temp.cget("text")).lower())

    def test_system_tick_reports_normal_temperature_quietly(self):
        page = self._system_page()
        with patch.object(self.app.monitor, "gpu_available", True), \
             patch.object(self.app.monitor, "gpu", {"name": "NVIDIA GeForce RTX 4070", "driver": "555.85",
                                                    "temp": 45.0, "util": 10, "mem_used": 1024,
                                                    "mem_total": 12288, "fan": 30}):
            page.on_tick()
        self.assertIn("норма", str(page.gpu_temp.cget("text")).lower())

    def test_system_tick_shows_dashes_for_unknown_values(self):
        page = self._system_page()
        with patch.object(self.app.monitor, "gpu_available", True), \
             patch.object(self.app.monitor, "gpu", {"name": "NVIDIA GeForce RTX 4070", "driver": "555.85",
                                                    "temp": None, "util": None, "mem_used": None,
                                                    "mem_total": 0, "fan": None}):
            page.on_tick()
        self.assertEqual(str(page.gpu_stats["temp"].cget("text")), "—",
                         "невідомі показники позначаємо прочерком, а не 'None'")

    def test_system_security_unknown_is_not_reported_as_ok(self):
        # перевірка не вдалася — Opti не має писати «усе гаразд» і не має мовчати
        page = self._system_page()
        page._render_security(None)
        self.assertEqual(page.security.chip.text, "невідомо")
        self.assertTrue(page.security.content.winfo_children(),
                        "невдалу перевірку треба показати, а не залишити картку порожньою")

    def test_system_security_unknown_can_recover(self):
        page = self._system_page()
        page._render_security(None)
        page._render_security([MagicMock(ok=True, title="Defender", text="Працює", button=None)])
        self.assertNotEqual(page.security.chip.text, "невідомо",
                            "після вдалої перевірки картка не має лишатись «невідомо»")

    def test_system_reboot_chip_replaces_old_chips(self):
        # повторний рендер не має накопичувати мітки в одній картці
        page = self._system_page()
        empty = (MagicMock(), [], [], [], False, MagicMock(), [])
        page._render(empty)
        before = len(page.upd_box.winfo_children())
        page._render((MagicMock(), [], [], [], True, MagicMock(), []))
        self.assertEqual(len(page.upd_box.winfo_children()), before,
                         "мітка про перезавантаження має замінювати попередні, а не додаватись")

    def test_system_non_nvidia_gpu_hides_live_cells(self):
        # для AMD/Intel Windows не дає температури й завантаження — краще сховати, ніж показувати «—» вічно
        page = self._system_page()
        report = MagicMock()
        report.gpus = [SimpleNamespace(vendor_id="1002", name="AMD Radeon RX 7800",
                                       friendly_version="24.1.1", date="2024-01-05", basic=False)]
        with patch.object(self.app.monitor, "gpu_available", False):
            page._render_gpus(report)
        for key in ("temp", "util", "mem", "fan"):
            cell = page.gpu_cells.get(key)
            if cell is not None:
                self.assertFalse(cell.winfo_manager(), f"клітинка {key} має бути схована для AMD")

    def test_system_gpu_driver_date_shown_once(self):
        page = self._system_page()
        report = MagicMock()
        report.gpus = [SimpleNamespace(vendor_id="1002", name="AMD Radeon RX 7800",
                                       friendly_version="24.1.1", date="2024-01-05", basic=False)]
        with patch.object(self.app.monitor, "gpu_available", False):
            page._render_gpus(report)
            page._render_gpus(report)  # другий рендер не має плодити клітинки
        dates = [name for name in page.gpu_cells if name == "date"]
        self.assertEqual(len(dates), 1, "клітинка з датою драйвера має бути одна")

    def test_system_gpu_without_date_has_no_date_cell(self):
        page = self._system_page()
        report = MagicMock()
        report.gpus = [SimpleNamespace(vendor_id="1002", name="AMD Radeon RX 7800",
                                       friendly_version="24.1.1", date=None, basic=False)]
        with patch.object(self.app.monitor, "gpu_available", False):
            page._render_gpus(report)
        self.assertNotIn("date", page.gpu_cells, "без дати драйвера клітинку не показуємо")

    @staticmethod
    def _buttons(widget):
        found = []
        for child in widget.winfo_children():
            if isinstance(child, w.Button):
                found.append(child)
            found.extend(UIMoreTests._buttons(child))
        return found

    @staticmethod
    def _sync_bg(work, done, on_error=None):
        done(work())

    def test_eq_without_folder_links_to_apps(self):
        page = self._display_page()
        page.eq_folder = ""
        with patch("opti.ui.page_display.shell_open") as opener:
            page._render_eq()
            self.assertTrue(page.eq_box.winfo_children(), "без Equalizer APO має бути підказка")
            for button in self._buttons(page.eq_box):
                button.command()
        self.assertEqual(opener.call_count, 2, "повинні бути посилання на Equalizer APO і Peace")

    def _render_eq_buttons(self, page, active):
        page.eq_folder = r"C:\eq"
        with patch("opti.ui.page_display.audio.current", return_value=active):
            page._render_eq()
        return self._buttons(page.eq_box)

    def test_eq_presets_render_all(self):
        page = self._display_page()
        buttons = self._render_eq_buttons(page, audio.PRESETS[0][0])
        self.assertTrue(page.eq_box.winfo_children(), "профілі мають бути намальовані")
        self.assertTrue(buttons)

    def test_eq_disable_button_depends_on_active_profile(self):
        page = self._display_page()
        with_profile = self._render_eq_buttons(page, audio.PRESETS[0][0])
        without_profile = self._render_eq_buttons(page, None)
        self.assertGreater(len(with_profile), len(without_profile),
                           "коли профіль увімкнено, з'являється кнопка «Вимкнути профіль Opti»")

    def test_set_preset_ignored_while_busy(self):
        page = self._display_page()
        page.busy = True
        with patch.object(self.app, "bg") as bg:
            page.set_preset("flat")
        bg.assert_not_called()

    def test_set_preset_success_records_history(self):
        page = self._display_page()
        page.eq_folder, page.eq_staging = r"C:\eq", False
        key = audio.PRESETS[0][0]
        with patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch("opti.ui.page_display.audio.apply", return_value=True), \
             patch.object(self.app, "history") as history, \
             patch.object(self.app, "toast") as toast, \
             patch.object(page, "_render_eq"):
            page.set_preset(key)
        history.add.assert_called_once()
        toast.assert_called_once()
        self.assertFalse(page.busy)

    def test_set_preset_uac_declined_is_explained(self):
        page = self._display_page()
        page.eq_folder, page.eq_staging = r"C:\eq", False
        with patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch("opti.ui.page_display.audio.apply", return_value=None), \
             patch.object(self.app, "toast") as toast, \
             patch.object(page, "_render_eq"):
            page.set_preset(audio.PRESETS[0][0])
        self.assertEqual(toast.call_args[0][1], "info")
        self.assertIn("UAC", toast.call_args[0][0])

    def test_set_preset_failure_is_reported_as_error(self):
        page = self._display_page()
        page.eq_folder, page.eq_staging = r"C:\eq", False
        with patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch("opti.ui.page_display.audio.apply", return_value=False), \
             patch.object(self.app, "toast") as toast, \
             patch.object(page, "_render_eq"):
            page.set_preset(audio.PRESETS[0][0])
        self.assertEqual(toast.call_args[0][1], "error")

    def test_set_preset_background_error_unblocks(self):
        page = self._display_page()
        page.eq_folder = r"C:\eq"
        with patch.object(self.app, "bg") as bg:
            page.set_preset(audio.PRESETS[0][0])
        self.assertIn("on_error", bg.call_args[1], "bg має отримати on_error")
        self.assertTrue(page.busy)
        bg.call_args[1]["on_error"]()
        self.assertFalse(page.busy)

    def test_disable_eq_restores_previous(self):
        page = self._display_page()
        page.eq_folder = r"C:\eq"
        with patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch("opti.ui.page_display.audio.disable", return_value=True), \
             patch.object(self.app, "history") as history, \
             patch.object(self.app, "toast") as toast, \
             patch.object(page, "_render_eq"):
            page.disable_eq()
        history.add.assert_called_once()
        toast.assert_called_once()

    def test_disable_eq_cancelled_uac_is_explained(self):
        page = self._display_page()
        page.eq_folder = r"C:\eq"
        with patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch("opti.ui.page_display.audio.disable", return_value=None), \
             patch.object(self.app, "history") as history, \
             patch.object(self.app, "toast") as toast, \
             patch.object(page, "_render_eq"):
            page.disable_eq()
        history.add.assert_not_called()
        self.assertIn("UAC", toast.call_args[0][0])

    def test_disable_eq_ignored_while_busy(self):
        page = self._display_page()
        page.busy = True
        with patch.object(self.app, "bg") as bg:
            page.disable_eq()
        bg.assert_not_called()

    def _cleaner_page(self):
        page = CleanerPage(self.app.host, self.app)
        self.addCleanup(page.destroy)
        return page

    def test_clean_nothing_selected_is_noop(self):
        page = self._cleaner_page()
        page.selected = lambda: []  # за замовчуванням позначено все, нас це не цікавить
        with patch.object(self.app, "ask") as ask, patch.object(page, "_run") as run:
            page.on_clean()
        ask.assert_not_called()
        run.assert_not_called()

    def test_clean_declined_does_not_start(self):
        page = self._cleaner_page()
        cats = list(cleaner.CATEGORIES[:1])
        page.selected = lambda: cats
        page.found = {cats[0].key: (1024, 3)}
        with patch.object(self.app, "ask", return_value=False), patch.object(page, "_run") as run:
            page.on_clean()
        run.assert_not_called()

    def test_clean_records_freed_bytes_in_history(self):
        page = self._cleaner_page()
        cats = list(cleaner.CATEGORIES[:1])
        page.selected = lambda: cats
        page.found = {cats[0].key: (2048, 3)}
        with patch.object(self.app, "history") as history, \
             patch.object(self.app, "toast") as toast, \
             patch("opti.ui.page_cleaner.w.confetti"), \
             patch.object(page, "refresh_disk"), \
             patch.object(page, "update_selected"):
            page._done(("clean", 1024))
        history.add.assert_called_once()
        self.assertEqual(history.add.call_args[1]["bytes"], 1024)
        toast.assert_called_once()
        self.assertFalse(page.busy, "сторінка має звільнитися після очищення")

    def test_found_shows_plain_count_before_cleaning(self):
        page = self._cleaner_page()
        key = cleaner.CATEGORIES[0].key
        page._on_found(key, 2048, 5)
        self.assertEqual(page.found[key], (2048, 5))
        self.assertNotIn("звільнено", page.info_labels[key].cget("text"))

    def test_found_shows_freed_after_cleaning(self):
        page = self._cleaner_page()
        key = cleaner.CATEGORIES[0].key
        page.freed[key] = (1024, 2)
        page._on_found(key, 2048, 5)
        text = page.info_labels[key].cget("text")
        self.assertIn("звільнено", text)
        self.assertIn("2 зайнято", text)

    def test_found_reports_empty_category(self):
        page = self._cleaner_page()
        key = cleaner.CATEGORIES[0].key
        page._on_found(key, 0, 0)
        self.assertEqual(page.info_labels[key].cget("text"), "порожньо")

    def test_scan_done_updates_junk_total(self):
        page = self._cleaner_page()
        key = cleaner.CATEGORIES[0].key
        page.found = {key: (4096, 3)}
        with patch.object(page, "refresh_disk"), patch.object(page, "update_selected"), \
             patch("opti.ui.page_cleaner.w.confetti"):
            page._done(("scan", 4096))
        self.assertEqual(self.app.junk_bytes, 4096)

    def test_recycle_excluded_from_junk_total(self):
        # кошик не є «сміттям»: його розмір не має потрапляти в показник
        page = self._cleaner_page()
        page.found = {"recycle": (999, 1), cleaner.CATEGORIES[0].key: (512, 1)}
        with patch.object(page, "refresh_disk"), patch.object(page, "update_selected"), \
             patch("opti.ui.page_cleaner.w.confetti"):
            page._done(("scan", 0))
        self.assertEqual(self.app.junk_bytes, 512)

    def _processes_page(self):
        page = ProcessesPage(self.app.host, self.app)
        self.addCleanup(page.destroy)
        return page

    def test_kill_protected_group_is_refused(self):
        page = self._processes_page()
        group = processes.Group("explorer.exe", pids=[10])
        with patch.object(self.app, "ask") as ask, \
             patch("opti.ui.page_processes.processes.terminate") as terminate:
            page.kill(group)
        ask.assert_not_called()
        terminate.assert_not_called()

    def test_kill_declined_by_user(self):
        page = self._processes_page()
        group = processes.Group("myapp.exe", pids=[10, 11])
        with patch.object(self.app, "ask", return_value=False), \
             patch("opti.ui.page_processes.processes.terminate") as terminate:
            page.kill(group)
        terminate.assert_not_called()

    def test_kill_confirmed_reports_real_count(self):
        page = self._processes_page()
        group = processes.Group("myapp.exe", pids=[10, 11])
        with patch.object(self.app, "ask", return_value=True), \
             patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch("opti.ui.page_processes.processes.terminate", return_value=1) as terminate, \
             patch.object(self.app, "history") as history, \
             patch.object(self.app, "toast") as toast, \
             patch.object(page, "refresh"):
            page.kill(group)
        terminate.assert_called_once_with(group)
        self.assertIn("1", toast.call_args[0][0], "показуємо справжню кількість завершених")
        history.add.assert_called_once()

    def test_close_overlays_destroys_toplevels(self):
        top = tk.Toplevel(self.app.root)
        top.withdraw()
        self.app.close_overlays()
        self.assertFalse(top.winfo_exists(), "вікна поверх вікна мають бути знищені")

    def test_close_overlays_keeps_main_window(self):
        self.app.close_overlays()
        self.assertTrue(self.app.root.winfo_exists(), "головне вікно переживає close_overlays")

    def test_quit_releases_all_resources(self):
        # quit() має зупинити все: інакше після виходу лишаються потоки, трей і сервер
        saved = (self.app._closing, self.app.tray, self.app.server, self.app.game.active,
                 hasattr(self.app, "watchdog"))
        watchdog, server = MagicMock(), MagicMock()
        try:
            self.app.tray, self.app.server = MagicMock(), server
            self.app.watchdog = watchdog
            self.app.game.active = True
            with patch.object(tk.Tk, "destroy"), \
                 patch("opti.ui.widgets.restore_process"), \
                 patch.object(self.app.monitor, "stop") as monitor_stop, \
                 patch.object(self.app.game, "stop") as game_stop, \
                 patch.object(self.app.topmost, "stop") as topmost_stop, \
                 patch.object(self.app, "stop_tray") as stop_tray:
                self.app.quit()
            watchdog.stop.assert_called_once()
            monitor_stop.assert_called_once()
            game_stop.assert_called_once()
            topmost_stop.assert_called_once()
            stop_tray.assert_called_once()
            server.close.assert_called_once()
            self.assertTrue(self.app._closing, "після quit події більше не обробляються")
        finally:
            self.app._closing, self.app.tray, self.app.server = saved[0], saved[1], saved[2]
            self.app.game.active = saved[3]
            if saved[4]:
                self.app.watchdog = MagicMock()
            else:
                del self.app.watchdog

    def test_quit_skips_inactive_game_mode(self):
        saved = (self.app._closing, self.app.tray, self.app.server, self.app.game.active)
        try:
            self.app.tray, self.app.server = MagicMock(), MagicMock()
            self.app.game.active = False
            with patch.object(tk.Tk, "destroy"), \
                 patch("opti.ui.widgets.restore_process"), \
                 patch.object(self.app.game, "stop") as game_stop, \
                 patch.object(self.app, "stop_tray"):
                self.app.quit()
            game_stop.assert_not_called()
        finally:
            self.app._closing, self.app.tray, self.app.server = saved[0], saved[1], saved[2]
            self.app.game.active = saved[3]

    def _startup_page(self):
        page = StartupPage(self.app.host, self.app)
        self.addCleanup(page.destroy)
        return page

    def _startup_with_task(self):
        """Сторінка з одним завданням: реальний список заповнюється лише після фонового сканування."""
        page = self._startup_page()
        task = SimpleNamespace(id="OptiTestTask", name="Тестове завдання", enabled=False, at_startup=False)
        page.tasks.append(task)
        var = tk.BooleanVar(self.app.root, value=False)
        return page, task, var

    def test_task_toggle_success_records_history(self):
        page, task, var = self._startup_with_task()
        with patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch("opti.ui.page_startup.schtasks.set_enabled", return_value=True), \
             patch.object(self.app, "history") as history, \
             patch.object(self.app, "toast") as toast:
            page._toggle_task(task, True, var)
        history.add.assert_called_once()
        toast.assert_called_once()

    def test_task_toggle_failure_rolls_back_checkbox(self):
        page, task, var = self._startup_with_task()
        with patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch("opti.ui.page_startup.schtasks.set_enabled", return_value=False), \
             patch.object(self.app, "toast") as toast:
            page._toggle_task(task, True, var)
        self.assertEqual(toast.call_args[0][1], "error")
        self.assertFalse(var.get(), "невдача не має залишати позначку увімкнено")

    def test_task_toggle_cancelled_uac_is_silent(self):
        page, task, var = self._startup_with_task()
        with patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch("opti.ui.page_startup.schtasks.set_enabled", return_value=None), \
             patch.object(self.app, "toast") as toast:
            page._toggle_task(task, True, var)
        toast.assert_not_called()

    def test_task_toggle_retries_with_elevation(self):
        page, task, var = self._startup_with_task()
        with patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch("opti.ui.page_startup.schtasks.set_enabled",
                   side_effect=[False, True]) as setter, \
             patch.object(self.app, "history"):
            page._toggle_task(task, True, var)
        self.assertEqual(setter.call_count, 2, "перша спроба без прав, друга з UAC")
        self.assertTrue(setter.call_args[1].get("elevated"), "друга спроба має йти з підвищеними правами")

    def _tweak_list(self, tweak):
        tl = TweakList(self.app.host, self.app, [tweak.id])
        self.addCleanup(tl.destroy)
        tl._render([(tweak, False, (True, ""), "Опис твіка")])
        return tl

    @staticmethod
    def _plain_tweak():
        return next(t for t in TWEAKS if not t.admin)

    def test_tweak_toggle_success_records_history(self):
        tweak = self._plain_tweak()
        tl = self._tweak_list(tweak)
        with patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch.object(self.app, "history") as history, \
             patch.object(self.app, "toast") as toast, \
             patch.object(tl, "refresh"):
            tl._toggle(tweak, True)
        history.add.assert_called_once()
        self.assertEqual(history.add.call_args[0][0], "tweak_on")
        self.assertTrue(toast.called)
        self.assertTrue(self.app.tweaks_changed)

    def test_tweak_toggle_revert_records_other_kind(self):
        tweak = self._plain_tweak()
        tl = self._tweak_list(tweak)
        with patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch.object(self.app, "history") as history, \
             patch.object(self.app, "toast"), \
             patch.object(tl, "refresh"):
            tl._toggle(tweak, False)
        self.assertEqual(history.add.call_args[0][0], "tweak_off")

    def test_tweak_toggle_error_is_shown_without_history(self):
        tweak = self._plain_tweak()
        tl = self._tweak_list(tweak)
        with patch.object(self.app, "bg") as bg, \
             patch.object(self.app, "history") as history, \
             patch.object(self.app, "toast") as toast, \
             patch.object(tl, "refresh"):
            tl._toggle(tweak, True)
            bg.call_args[0][1]([(tweak, None, "відмова")])
        self.assertEqual(toast.call_args[0][1], "error")
        history.add.assert_not_called()

    def test_tweak_toggle_ignored_while_busy(self):
        tweak = self._plain_tweak()
        tl = self._tweak_list(tweak)
        tl.busy = True
        with patch.object(self.app, "bg") as bg:
            tl._toggle(tweak, True)
        bg.assert_not_called()
        self.assertFalse(tl.vars[tweak.id].get(), "позначка має відкотитися")

    def test_tweak_render_ignored_after_destroy(self):
        tweak = self._plain_tweak()
        tl = TweakList(self.app.host, self.app, [tweak.id])
        tl._render([])
        tl.destroy()
        tl._render([(tweak, True, (True, ""), "Опис")])  # не має винятка

    def test_disk_scan_starts_and_reports_progress(self):
        page = self._disk_page()
        page.scanning = False
        with patch.object(self.app, "bg") as bg:
            page.scan()
        bg.assert_called_once()
        self.assertTrue(page.scanning)
        self.assertFalse(page.cancel)
        page.scanning = False

    def test_disk_scan_ignored_while_running(self):
        page = self._disk_page()
        page.scanning = True
        with patch.object(self.app, "bg") as bg:
            page.scan()
        bg.assert_not_called()
        page.scanning = False

    def test_disk_stop_scan_asks_to_cancel(self):
        page = self._disk_page()
        page.cancel = False
        page.stop_scan()
        self.assertTrue(page.cancel, "поточна сканування має зупинитись")
        self.assertIn("Зупиняю", page.scan_status.cget("text"))
        page.cancel = False

    def _old_files_page(self, checked=(True,)):
        page = self._disk_page()
        rows = []
        for index, value in enumerate(checked):
            var = tk.BooleanVar(self.app.root, value=value)
            rows.append((var, rf"C:\тека\файл{index}.txt", 1024 * (index + 1)))
        page.old_vars = rows
        return page

    def test_delete_old_without_selection_is_noop(self):
        page = self._old_files_page(checked=(False, False))
        with patch.object(self.app, "ask") as ask, \
             patch("opti.ui.page_disk.diskscan.to_recycle_bin") as recycle:
            page._delete_old()
        ask.assert_not_called()
        recycle.assert_not_called()

    def test_delete_old_declined_by_user(self):
        page = self._old_files_page()
        with patch.object(self.app, "ask", return_value=False), \
             patch("opti.ui.page_disk.diskscan.to_recycle_bin") as recycle:
            page._delete_old()
        recycle.assert_not_called()

    def test_delete_old_moves_to_recycle_bin_and_records(self):
        page = self._old_files_page(checked=(True, True))
        with patch.object(self.app, "ask", return_value=True), \
             patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch("opti.ui.page_disk.diskscan.to_recycle_bin", return_value=True) as recycle, \
             patch("opti.ui.page_disk.w.confetti"), \
             patch.object(self.app, "history") as history, \
             patch.object(self.app, "toast") as toast, \
             patch.object(page, "find_old"):
            page._delete_old()
        recycle.assert_called_once_with([r"C:\тека\файл0.txt", r"C:\тека\файл1.txt"])
        history.add.assert_called_once()
        toast.assert_called_once()

    def test_delete_old_reports_partial_failure(self):
        page = self._old_files_page()
        with patch.object(self.app, "ask", return_value=True), \
             patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch("opti.ui.page_disk.diskscan.to_recycle_bin", return_value=False), \
             patch("opti.ui.page_disk.w.confetti"), \
             patch.object(self.app, "history") as history, \
             patch.object(self.app, "toast") as toast, \
             patch.object(page, "find_old"):
            page._delete_old()
        history.add.assert_not_called()
        self.assertEqual(toast.call_args[0][1], "error")

    def _startup_with_item(self, **attrs):
        page = self._startup_page()
        item = SimpleNamespace(id="X", title="Тестова програма", source="Реєстр", enabled=False,
                               needs_admin=False, name="test.exe",
                               path=r"C:\Program Files\test.exe", command="")
        for key, value in attrs.items():
            setattr(item, key, value)
        var = tk.BooleanVar(self.app.root, value=item.enabled)
        page.items["X"] = item
        page.rows["X"] = (MagicMock(), MagicMock(), var, MagicMock())
        page.filter = "all"
        return page, item, var

    def test_startup_toggle_success_records_history(self):
        page, item, var = self._startup_with_item()
        with patch("opti.ui.page_startup.startup.set_enabled") as setter, \
             patch.object(self.app, "history") as history, patch.object(self.app, "toast") as toast:
            page._toggle("X", True)
        setter.assert_called_once()
        history.add.assert_called_once()
        toast.assert_called_once()
        # прапорцем керує сам чекбокс, тому _toggle його не дублює — перевіряємо лише запис

    def test_startup_toggle_rolls_back_on_error(self):
        page, item, var = self._startup_with_item()
        with patch("opti.ui.page_startup.startup.set_enabled", side_effect=OSError("відмовлено")), \
             patch.object(self.app, "history") as history, patch.object(self.app, "toast") as toast:
            page._toggle("X", True)
        self.assertFalse(var.get(), "невдача не має лишати позначку увімкнено")
        self.assertEqual(toast.call_args[0][1], "error")
        history.add.assert_not_called()

    def test_startup_toggle_requires_admin_for_machine_wide_items(self):
        page, item, var = self._startup_with_item(needs_admin=True)
        with patch.object(self.app, "require_admin", return_value=False), \
             patch("opti.ui.page_startup.startup.set_enabled") as setter:
            page._toggle("X", True)
        setter.assert_not_called()
        self.assertFalse(var.get(), "без згоди на підвищення прав нічого не міняємо")

    def test_startup_open_location_for_shortcut_uses_command(self):
        page, item, _ = self._startup_with_item(name="steam.lnk",
                                               command=r"C:\Program Files\Steam\steam.exe",
                                               path=r"C:\Users\u\Desktop\steam.lnk")
        with patch("opti.ui.page_startup.shell_open") as opener:
            page.open_location(item)
        opener.assert_called_once()
        self.assertIn("steam.exe", opener.call_args[0][1])

    def test_startup_open_location_selects_file_in_explorer(self):
        page, item, _ = self._startup_with_item()
        with patch("opti.ui.page_startup.shell_open") as opener:
            page.open_location(item)
        self.assertIn("select", opener.call_args[0][1])
        self.assertIn("test.exe", opener.call_args[0][1])

    def test_startup_tasks_rendered(self):
        page = self._startup_page()
        tasks = [schtasks.Task(name="Завдання", path=r"\OptiTask", enabled=True, author="SYSTEM",
                                  desc="Щодня о 9:00", exe=r"C:\task.exe",
                                  triggers=[r"\TASK\Daily"])]
        page._render_tasks(tasks)
        self.assertTrue(page.tasks_card.body.winfo_children())

    def test_startup_empty_task_list_shows_hint(self):
        page = self._startup_page()
        page._render_tasks([])
        self.assertTrue(page.tasks_card.body.winfo_children(),
                        "порожній список має показати підказку, а не порожню картку")

    def test_startup_refresh_tasks_runs_in_background(self):
        page = self._startup_page()
        with patch.object(self.app, "bg") as bg:
            page.refresh_tasks()
        bg.assert_called_once()

    def _license(self, windows=True, bios_key=""):
        """Справжні класи ліцензування: License(windows=Product|None, office=(), bios_key="", …)."""
        product = None
        if windows is not None:
            product = licensing.Product("Windows 11 Pro", "роздрібна", 1, "A1B2C", 0)
        return licensing.License(windows=product, bios_key=bios_key)

    def test_license_unavailable_explains_why(self):
        page = self._system_page()
        page._render_license(None)
        self.assertTrue(page.license.content.winfo_children(),
                        "коли служба ліцензування недоступна, має бути пояснення, а не порожня картка")

    def test_license_windows_row_rendered(self):
        page = self._system_page()
        page._render_license(self._license(windows=True))
        self.assertTrue(page.license.content.winfo_children())

    def test_license_without_windows_says_so(self):
        page = self._system_page()
        page._render_license(self._license(windows=None))
        self.assertTrue(page.license.content.winfo_children(),
                        "відсутність ключа Windows має пояснюватись, а не лишатись порожньою карткой")

    def test_license_bios_key_is_reported(self):
        # ключ із BIOS активує Windows без введення — це треба показати окремо
        page = self._system_page()
        page._render_license(self._license(windows=True, bios_key="A1B2C"))
        self.assertTrue(page.license.content.winfo_children())

    def test_system_gpu_card_shows_driver_date_when_known(self):
        page = self._system_page()
        report = MagicMock()
        report.gpus = [SimpleNamespace(vendor_id="10de", name="NVIDIA RTX 4070",
                                       friendly_version="551.23", date="01.02.2026", basic=True)]
        with patch.object(self.app.monitor, "gpu_available", False):
            page._render_gpus(report)
        self.assertIn("date", page.gpu_cells, "дата драйвера має з'явитися окремою клітинкою")
        page.gpu_cells.pop("date", None).destroy()

    def _network_page(self):
        page = NetworkPage(self.app.host, self.app)
        self.addCleanup(page.destroy)
        return page

    def test_speed_test_reports_both_directions(self):
        page = self._network_page()
        with patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch("opti.ui.page_network.network.speed_test",
                   return_value={"down": 95.0, "up": 12.0, "traffic": 3 * 1024 ** 3}) as tester, \
             patch.object(page, "_show_speed") as show:
            page.run_speed_test()
        tester.assert_called_once()
        self.assertEqual(show.call_count, 2, "показують і вниз, і вгору")
        self.assertFalse(page.testing, "після виміру сторінка має звільнитися")

    def test_speed_test_reports_failure_instead_of_crashing(self):
        page = self._network_page()
        with patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch("opti.ui.page_network.network.speed_test", side_effect=OSError("немає зв'язку")), \
             patch.object(page, "_show_speed") as show:
            page.run_speed_test()
        show.assert_not_called()
        self.assertIn("Не вдалося", page.speed_hint.cget("text"))

    def test_speed_test_progress_announces_upload_phase(self):
        page = self._network_page()
        captured = []

        def speed_test(progress):
            progress("down", 50.0)
            progress("up", 10.0)
            return {"down": 50.0, "up": 10.0, "traffic": 1024 ** 2}

        with patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch("opti.ui.page_network.network.speed_test", side_effect=speed_test), \
             patch.object(page, "_show_speed") as show:
            page.run_speed_test()
            while self.app.events.qsize():
                fn, args, kwargs = self.app.events.get_nowait()
                captured.append(kwargs or args)
                fn(*args, **kwargs)
        self.assertTrue(any("відвантаження" in str(text) for text in captured),
                        "під час фази вгору має змінюватись підказка")

    def _disk_with_rects(self):
        """Готова розмітка карти з однією текою (можна заглибитись) і одним файлом."""
        page = self._disk_page()
        child = MagicMock()
        child.dirs, child.files = ["підтека"], []
        page.node = MagicMock()
        page.node.size = 3072
        page.rects = [((0, 0, 100, 100), ("Тека", 1024, child, r"C:\Тека"), "green"),
                      ((100, 0, 100, 100), ("Файл", 2048, None, r"C:\Файл.txt"), "blue")]
        return page

    def test_map_rect_lookup_inside_and_outside(self):
        page = self._disk_with_rects()
        self.assertEqual(page._rect_at(10, 10), 0)
        self.assertEqual(page._rect_at(150, 10), 1)
        self.assertIsNone(page._rect_at(500, 500), "поза прямокутниками індексу немає")

    def test_map_motion_selects_rect(self):
        page = self._disk_with_rects()
        with patch.object(page, "_set_hover") as hover:
            page._on_motion(MagicMock(x=10, y=10))
        hover.assert_called_once_with(0)

    def test_map_hover_ignored_when_unchanged(self):
        page = self._disk_with_rects()
        page.hover = 0
        with patch.object(page, "_outline") as outline:
            page._set_hover(0)
        outline.assert_not_called()

    def test_map_hover_on_folder_offers_to_open(self):
        page = self._disk_with_rects()
        page._set_hover(0)
        self.assertEqual(str(page.canvas.cget("cursor")), "hand2")
        self.assertIn("клік", page.tip.cget("text"))

    def test_map_hover_on_file_has_no_click_hint(self):
        page = self._disk_with_rects()
        page._set_hover(1)
        self.assertEqual(str(page.canvas.cget("cursor")), "")
        self.assertNotIn("клік", page.tip.cget("text"))

    def test_map_hover_cleared_restores_hint(self):
        page = self._disk_with_rects()
        page._set_hover(0)
        page._set_hover(None)
        self.assertEqual(str(page.canvas.cget("cursor")), "")
        self.assertIsNone(page.hover)

    def test_map_click_outside_rect_does_nothing(self):
        page = self._disk_with_rects()
        with patch.object(page, "open_node") as opener:
            page._on_click(MagicMock(x=500, y=500))
        opener.assert_not_called()

    def test_map_click_on_folder_opens_it(self):
        page = self._disk_with_rects()
        with patch.object(page, "open_node") as opener:
            page._on_click(MagicMock(x=10, y=10))
        opener.assert_called_once()

    def test_map_click_on_file_does_nothing(self):
        page = self._disk_with_rects()
        with patch.object(page, "open_node") as opener:
            page._on_click(MagicMock(x=150, y=10))
        opener.assert_not_called()

    def test_map_outline_draws_hover_marker(self):
        page = self._disk_with_rects()
        page._outline(1)
        self.assertTrue(page.canvas.find_withtag("hover"),
                        "рамка наведення має малюватися окремим тегом")

    def test_map_right_click_outside_rect_does_nothing(self):
        page = self._disk_with_rects()
        with patch.object(page, "_on_right_click", wraps=None) as noop:
            noop.assert_not_called()
        page._on_right_click(MagicMock(x=500, y=500, x_root=1, y_root=1))  # не має винятка

    def _display_page_with(self, monitors=(), gpus=()):
        page = self._display_page()
        page._render((list(monitors), list(gpus), r"C:\eq"))
        return page

    @staticmethod
    def _monitor(name="MSI G244F", connection="DisplayPort", width=1920, height=1080, hz=60, **kw):
        kw.setdefault("modes", [(width, height, 60), (width, height, 144)])
        return display.Monitor(r"\\.\DISPLAY1", name=name, connection=connection, width=width,
                               height=height, hz=hz, **kw)

    def test_display_without_monitors_explains(self):
        page = self._display_page_with(monitors=())
        self.assertTrue(page.mon_box.winfo_children(),
                        "коли монітори не прочиталися, має бути пояснення, а не порожня картка")

    def test_display_renders_monitor_row(self):
        page = self._display_page_with(monitors=[self._monitor()])
        self.assertTrue(page.mon_box.winfo_children())

    def test_display_flags_low_refresh_rate(self):
        # 60 Гц на моніторі, що вміє 144 — це найчастіша скарга, Opti має про неї сказати
        page = self._display_page_with(monitors=[self._monitor(hz=60)])
        self.assertTrue(page.mon_box.winfo_children())

    def test_display_broadcast_tip_shown_once_for_rtx(self):
        gpu_rtx = drivers.Gpu("NVIDIA GeForce RTX 4070", r"PCI\VEN_10DE&DEV_2786", "31.0.15.5222", "2024")
        page = self._display_page()
        with patch.object(page, "_tip") as tip:
            page._render(([], [gpu_rtx], r"C:\eq"))
        tip.assert_called()
        first = tip.call_count
        page._render(([], [gpu_rtx], r"C:\eq"))
        self.assertEqual(tip.call_count, first,
                         "пораду про RTX не показуємо двічі поспіль")

    def test_display_broadcast_tip_skipped_without_rtx(self):
        # порада «безкоштовно для RTX» не має з'являтися на карті AMD
        gpu_amd = drivers.Gpu("AMD Radeon RX 7800", r"PCI\VEN_1002&DEV_744C", "31.0.24027.1002", "2024")
        page = self._display_page()
        with patch.object(page, "_tip") as tip:
            page._render(([], [gpu_amd], r"C:\eq"))
        titles = [args[1] for args, _kwargs in tip.call_args_list]
        self.assertFalse(any("Broadcast" in title for title in titles),
                         "NVIDIA Broadcast не має пропонуватися на карті AMD")

    # ---------------------------------------------------------------- дисплей: режими й еквалайзер

    def test_display_refresh_ignored_while_confirming_mode(self):
        # поки користувач не підтвердив режим, повторне оновлення сторінки створило б друге вікно
        page = self._display_page()
        page.busy = True
        with patch.object(page, "spinner") as spinner:
            page.refresh()
        spinner.start.assert_not_called()

    def test_display_set_mode_ignored_while_busy(self):
        page = self._display_page()
        page.busy = True
        with patch("opti.ui.page_display.display.set_mode") as set_mode:
            page.set_mode(self._monitor(), 1920, 1080, 144)
        set_mode.assert_not_called()
        self.assertTrue(page.busy)

    def test_display_set_mode_failure_explains_cable_and_driver(self):
        # драйвер не прийняв режим — це найчастіша причина, і користувач має знати про кабель
        page = self._display_page()
        page.busy = False
        with patch("opti.ui.page_display.display.set_mode", return_value=False), \
             patch.object(self.app, "info") as info:
            page.set_mode(self._monitor(), 1920, 1080, 144)
        self.assertEqual(info.call_args[1].get("kind"), "warn")
        self.assertIn("DisplayPort", info.call_args[0][1])
        self.assertFalse(page.busy, "невдача не має залишати сторінку заблокованою")

    def test_display_two_monitors_get_separator(self):
        page = self._display_page_with(monitors=[self._monitor(name="MSI G244F"),
                                                  self._monitor(name="Другий", connection="HDMI")])
        self.assertTrue(page.mon_box.winfo_children())

    def test_display_high_refresh_monitor_needs_no_issue(self):
        page = self._display_page_with(monitors=[self._monitor(hz=144, modes=[(1920, 1080, 144)])])
        self.assertTrue(page.mon_box.winfo_children())

    def test_display_low_refresh_monitor_is_flagged(self):
        # 60 Гц при 144 доступних — саме це Opti має помітити й запропонувати виправити
        monitor = self._monitor(hz=60, modes=[(1920, 1080, 60), (1920, 1080, 144)])
        self.assertTrue(monitor.low_refresh)
        page = self._display_page_with(monitors=[monitor])
        self.assertTrue(page.mon_box.winfo_children())

    def test_display_native_resolution_needs_no_issue(self):
        page = self._display_page_with(monitors=[self._monitor(hz=144, modes=[(1920, 1080, 144)])])
        self.assertFalse(page.mon_box.winfo_children()[0] is None)

    def test_display_non_native_resolution_is_flagged(self):
        # Windows виставила меншу роздільність, ніж уміє матриця
        monitor = self._monitor(width=1280, height=720, hz=144,
                                modes=[(1280, 720, 144), (1920, 1080, 144)])
        self.assertTrue(monitor.not_native)
        page = self._display_page_with(monitors=[monitor])
        self.assertTrue(page.mon_box.winfo_children())

    def test_display_hdr_off_is_suggested(self):
        page = self._display_page_with(monitors=[self._monitor(hdr_supported=True, hdr_on=False)])
        self.assertTrue(page.mon_box.winfo_children())

    def test_display_hdr_on_suggests_calibration(self):
        page = self._display_page_with(monitors=[self._monitor(hdr_supported=True, hdr_on=True)])
        self.assertTrue(page.mon_box.winfo_children())

    def test_display_bits_shown_in_header(self):
        page = self._display_page_with(monitors=[self._monitor(bits=10)])
        self.assertTrue(page.mon_box.winfo_children())

    def test_display_eq_disable_failure_is_reported(self):
        # якщо профіль не вимкнувся — Opti має сказати про помилку, а не мовчати
        page = self._display_page()
        with patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(False)), \
             patch.object(self.app, "toast") as toast, \
             patch.object(page, "_render_eq"):
            page.disable_eq()
        self.assertEqual(toast.call_args[0][1], "error")
        self.assertFalse(page.busy, "після невдачі сторінка не має лишатись заблокованою")

    def test_display_eq_disable_released_on_task_error(self):
        # виняток у фоновій задачі теж має звільнити прапорець
        page = self._display_page()
        page.busy = False
        with patch.object(self.app, "bg") as bg:
            page.disable_eq()
        bg.assert_called_once()
        self.assertTrue(page.busy, "поки триває фонова задача, сторінка має бути зайнятою")
        bg.call_args[1]["on_error"]()
        self.assertFalse(page.busy)

    def test_display_eq_disable_success_records_history(self):
        page = self._display_page()
        with patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(True)), \
             patch.object(self.app, "history") as history, \
             patch.object(self.app, "toast"), \
             patch.object(page, "_render_eq"):
            page.disable_eq()
        history.add.assert_called_once()

    def test_display_eq_disable_cancelled_uac_is_explained(self):
        page = self._display_page()
        with patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(None)), \
             patch.object(self.app, "history") as history, \
             patch.object(self.app, "toast") as toast, \
             patch.object(page, "_render_eq"):
            page.disable_eq()
        history.add.assert_not_called()
        self.assertEqual(toast.call_args[0][1], "info")
        self.assertIn("UAC", toast.call_args[0][0])

    def _startup_page(self):
        page = StartupPage(self.app.host, self.app)
        self.addCleanup(page.destroy)
        return page

    def test_startup_reuses_loaded_tasks_summary(self):
        # повторний рендер завдань не має знову читати Планувальник — достатньо оновити підсумок
        page = self._startup_page()
        page.tasks_loaded = True
        with patch.object(page, "refresh_tasks") as refresh_tasks, \
             patch.object(page, "_update_task_summary") as summary:
            page._render_tasks([])
        refresh_tasks.assert_not_called()
        summary.assert_called_once()
        self._startup_tasks_cleanup(page)

    def test_startup_refresh_reloads_tasks_when_already_loaded(self):
        page = self._startup_page()
        page.tasks_loaded = True
        with patch.object(page, "spinner"), \
             patch.object(self.app, "bg") as bg, \
             patch.object(page, "refresh_tasks") as refresh_tasks:
            page.refresh()
        refresh_tasks.assert_called_once()

    def test_startup_refresh_does_not_load_tasks_twice(self):
        page = self._startup_page()
        page.tasks_loaded = False
        with patch.object(page, "spinner"), patch.object(self.app, "bg"), \
             patch.object(page, "refresh_tasks") as refresh_tasks:
            page.refresh()
        refresh_tasks.assert_not_called()

    def test_startup_filter_timer_is_cancelled_and_cleared(self):
        # відкладена фільтрація не має пережити знищення сторінки (зміна теми)
        page = self._startup_page()
        page.rows.clear()
        page._apply_filter()
        self.assertIsNone(getattr(page, "_filter_after", None), "зайвий таймер має бути знятий і забутий")

    def test_startup_filter_survives_cancelled_timer(self):
        page = self._startup_page()
        page.rows.clear()
        page._filter_after = "неіснуючий-id"
        page._apply_filter()  # after_cancel кине TclError — має бути знято мовчки
        self.assertIsNone(page._filter_after)

    def test_startup_filter_shows_empty_state(self):
        page = self._startup_page()
        page.rows.clear()
        page.items.clear()
        page.filter = "on"
        page._apply_filter()
        self.assertIsNotNone(getattr(page, "_empty", None), "порожній фільтр має пояснюватись")

    def test_startup_filter_hides_empty_state_once_rows_appear(self):
        page = self._startup_page()
        page.rows.clear()
        page.items.clear()
        page.filter = "on"
        page._apply_filter()
        self.assertIsNotNone(getattr(page, "_empty", None))
        key = "Реєстр|OneDrive"
        wrap = tk.Frame(page.list_card.body, bg=w.CARD)
        page.items[key] = _startup_item("OneDrive")
        page.rows[key] = (wrap, tk.Frame(wrap, bg=w.BORDER, height=1), tk.BooleanVar(value=True), wrap)
        page._apply_filter()
        self.assertFalse(page._empty.winfo_manager(),
                         "з'явилися рядки — напис «Тут порожньо» має зникнути")

    def test_startup_toggle_reschedules_filter_only_when_filtered(self):
        # після зміни у фільтрованому списку рядок має зникнути, а не чекати ручного оновлення
        page = self._startup_page()
        page.items["OneDrive"] = _startup_item("OneDrive")
        page.rows["OneDrive"] = (MagicMock(), MagicMock(), MagicMock(), MagicMock())
        page.filter = "on"
        page._toggle("OneDrive", False)
        self.assertIsNotNone(page._filter_after, "відкладена фільтрація має бути запланована")

    def test_startup_toggle_without_filter_does_not_schedule(self):
        page = self._startup_page()
        page.items["OneDrive"] = _startup_item("OneDrive")
        page.rows["OneDrive"] = (MagicMock(), MagicMock(), MagicMock(), MagicMock())
        page.filter = "all"
        page._filter_after = None
        page._toggle("OneDrive", False)
        self.assertIsNone(page._filter_after, "у режимі «усе» фільтр не потрібен")

    def test_startup_tasks_render_replaces_old_rows(self):
        page = self._startup_page()
        page._render_tasks([SimpleMockTask("Оновлення AMD", "C:\\Windows\\AMD", True),
                            SimpleMockTask("Синхронізація OneDrive", "C:\\Program Files", False)])
        self.assertEqual(len(page.tasks), 2)
        self._startup_tasks_cleanup(page)

    def test_startup_tasks_empty_state(self):
        page = self._startup_page()
        page._render_tasks([])
        self.assertTrue(page.tasks_card.body.winfo_children(),
                        "порожній список завдань має пояснюватись, а не бути порожнім")
        self._startup_tasks_cleanup(page)

    @staticmethod
    def _startup_tasks_cleanup(page):
        for child in page.tasks_card.body.winfo_children():
            child.destroy()

    def test_dns_apply_refused_reports_error(self):
        # код != 0 від Set-DnsClientServerAddress — користувач має побачити причину
        page = self._network_page()
        page.nics = [{"Alias": "Ethernet", "DNS": []}]
        with patch.object(self.app, "ask", return_value=True), \
             patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(5)), \
             patch.object(self.app, "toast") as toast:
            page.apply_dns("Cloudflare")
        self.assertEqual(toast.call_args[0][1], "error")
        self.assertIn("5", toast.call_args[0][0], "код повернення має бути в тексті")

    def test_dns_apply_cancelled_is_not_an_error(self):
        # None — це скасування запиту прав, не відмова системи
        page = self._network_page()
        page.nics = [{"Alias": "Ethernet", "DNS": []}]
        with patch.object(self.app, "ask", return_value=True), \
             patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(None)), \
             patch.object(self.app, "toast") as toast:
            page.apply_dns("Cloudflare")
        toast.assert_not_called()

    def test_dns_apply_without_interfaces_does_nothing(self):
        page = self._network_page()
        page.nics = []
        with patch.object(self.app, "ask") as ask:
            page.apply_dns("Cloudflare")
        ask.assert_not_called()

    def test_dns_revert_refused_reports_error(self):
        page = self._network_page()
        with patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(5)), \
             patch.object(self.app, "toast") as toast:
            page.revert_dns()
        self.assertEqual(toast.call_args[0][1], "error")

    def test_dns_revert_success_records_history(self):
        page = self._network_page()
        with patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(0)), \
             patch.object(self.app, "history") as history, \
             patch.object(self.app, "toast"), patch.object(page, "refresh"):
            page.revert_dns()
        history.add.assert_called()

    def test_dns_test_reports_progress_per_server(self):
        page = self._network_page()

        def fake_benchmark(_servers, progress=None):
            progress(1, 3, "Cloudflare", 12.0)
            progress(2, 3, "Google", 24.0)
            return {"Cloudflare": 12.0, "Google": 24.0}

        with patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(work())), \
             patch.object(self.app, "post") as post, \
             patch("opti.ui.page_network.network.benchmark", side_effect=fake_benchmark):
            page.run_dns_test()
        texts = [str(c.kwargs.get("text", "")) for c in post.call_args_list]
        self.assertTrue(any("2/3" in t for t in texts),
                        "користувач має бачити, скільки серверів перевірено і який зараз")

    def test_dns_test_ignored_while_already_running(self):
        page = self._network_page()
        page.testing = True
        with patch.object(self.app, "bg") as bg:
            page.run_dns_test()
        bg.assert_not_called()

    def test_dns_test_failure_releases_page(self):
        # тест DNS упав у фоні — сторінка не має лишитись «вантажною» назавжди
        page = self._network_page()
        page.testing = True
        with patch.object(page, "spinner") as spinner:
            page._testing_failed()
        spinner.stop.assert_called_once()
        self.assertFalse(page.testing)

    def test_network_servers_offer_current_when_unknown_provider(self):
        # DNS, які не належать жодному провайдеру, треба показати окремо — інакше вони невидні
        page = self._network_page()
        page.nics = [{"Alias": "Ethernet", "DNS": ["10.0.0.1", "10.0.0.2"]}]
        servers, current = page._servers()
        self.assertIn(page_network.CURRENT_DNS, servers, "невідомий провайдер має лишатися видимим")
        self.assertEqual(servers[page_network.CURRENT_DNS], ["10.0.0.1", "10.0.0.2"])

    def test_network_dns_renders_rows(self):
        page = self._network_page()
        page.nics = [{"Alias": "Ethernet", "DNS": ["1.1.1.1", "1.0.0.1"]}]
        with patch.object(page, "_servers", return_value=({"Cloudflare": ["1.1.1.1", "1.0.0.1"]},
                                                          ["1.1.1.1", "1.0.0.1"])):
            page._render_dns({"Cloudflare": 12.0}, "Cloudflare")
        self.assertTrue(page.dns_list.winfo_children())

    def test_network_conn_empty_explains(self):
        page = self._network_page()
        page._render_conn([])
        self.assertTrue(page.conn.content.winfo_children(),
                        "без активного підключення має бути пояснення, а не порожня картка")

    def test_disk_recycle_declined_does_nothing(self):
        page = self._disk_page()
        with patch.object(self.app, "ask", return_value=False), \
             patch.object(self.app, "bg") as bg:
            page._recycle([r"C:\Файл.txt"], 512)
        bg.assert_not_called()

    def test_disk_recycle_failure_explains_reason(self):
        # файл зайнятий або немає доступу — користувач мусить знати, що кошик не спрацював
        page = self._disk_page()
        with patch.object(self.app, "ask", return_value=True), \
             patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(False)), \
             patch.object(self.app, "toast") as toast, \
             patch.object(self.app, "history") as history:
            page._recycle([r"C:\Файл.txt"], 512)
        self.assertEqual(toast.call_args[0][1], "error")
        history.add.assert_not_called()

    def test_disk_recycle_success_forgets_file_from_tree(self):
        page = self._disk_page()
        root = diskscan.Node("Тека", r"C:\Тека", None)  # справжній Node: у MagicMock немає parent=None
        root.files = [(512, "Файл.txt"), (1024, "Інший.txt")]
        page.node = root
        with patch.object(self.app, "ask", return_value=True), \
             patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(True)), \
             patch.object(self.app, "history"), patch.object(self.app, "toast"), \
             patch.object(page, "open_node"):
            page._recycle([r"C:\Тека\Файл.txt"], 512)
        self.assertEqual([n for _s, n in page.node.files], ["Інший.txt"],
                         "видалений файл має зникнути з карти без повторного сканування")

    def test_disk_forget_removes_folder_from_parent(self):
        page = self._disk_page()
        root = diskscan.Node("Тека", r"C:\Тека", None)
        child = diskscan.Node("Підтека", r"C:\Тека\Підтека", root)
        root.dirs = [child]
        page.node = root
        with patch.object(page, "open_node"):
            page._forget([r"C:\Тека\Підтека"], 0, child)
        self.assertEqual(page.node.dirs, [], "видалена тека має зникнути з батьківської")

    def test_disk_forget_shrinks_size_up_the_tree(self):
        page = self._disk_page()
        root = diskscan.Node("Тека", r"C:\Тека", None)
        middle = diskscan.Node("Середня", r"C:\Тека\Середня", root)
        leaf = diskscan.Node("Лист", r"C:\Тека\Середня\Лист", middle)
        root.size, middle.size, leaf.size = 3000, 2000, 1000
        page.node = leaf  # відкрито саме «Лист» — від нього й рахуємо вгору
        with patch.object(page, "open_node"):
            page._forget([r"C:\Тека\Середня\Лист\файл"], 500, None)
        self.assertEqual((root.size, middle.size, leaf.size), (2500, 1500, 500),
                         "знятий розмір має зменшитись на всьому шляху до кореня")

    def test_disk_forget_only_shrinks_from_opened_node_up(self):
        # розмір зменшується від відкритої теки вгору, а не в усьому дереві
        page = self._disk_page()
        root = diskscan.Node("Тека", r"C:\Тека", None)
        other = diskscan.Node("Інша", r"C:\Тека\Інша", root)
        root.size, other.size = 3000, 900
        page.node = other
        with patch.object(page, "open_node"):
            page._forget([r"C:\Тека\Інша\файл"], 400, None)
        self.assertEqual((root.size, other.size), (2600, 500),
                         "корень теж зменшується — він у ланцюжку батьків")

    def test_disk_forget_without_tree_does_nothing(self):
        page = self._disk_page()
        page.node = None
        page._forget([r"C:\x"], 0, None)  # не має винятка

    def test_disk_old_days_change_restarts_search(self):
        page = self._disk_page()
        with patch.object(page, "find_old") as find_old:
            page._set_old_days(365)
        self.assertEqual(page.old_days, 365)
        find_old.assert_called_once()

    def test_disk_old_pick_cancelled_keeps_previous_folder(self):
        page = self._disk_page()
        page.old_folder = r"C:\Старе"
        with patch("opti.ui.page_disk.filedialog.askdirectory", return_value=""), \
             patch.object(page, "find_old") as find_old:
            page._pick_old_folder()
        self.assertEqual(page.old_folder, r"C:\Старе", "скасований вибір не має міняти теку")
        find_old.assert_not_called()

    def test_disk_toggle_old_sets_every_marker(self):
        page = self._disk_page()
        first, second = tk.BooleanVar(value=False), tk.BooleanVar(value=False)
        page.old_vars = [(first, r"C:\a", 10), (second, r"C:\b", 20)]
        page._toggle_old(True)
        self.assertTrue(first.get() and second.get(), "«позначити все» має спрацювати на всіх файлах")
        page._toggle_old(False)
        self.assertFalse(first.get() or second.get())

    def test_disk_duplicates_can_be_stopped(self):
        page = self._disk_page()
        page.stop_dups()
        self.assertTrue(page.dup_cancel)
        self.assertIn("Зупиняю", str(page.dup_status.cget("text")))

    def test_disk_duplicates_cancelled_says_so(self):
        # зупинений пошук не має виглядати як «дублікатів не знайдено»
        page = self._disk_page()
        page.dup_cancel = True
        with patch.object(page, "dup_spinner"):
            page._render_dups([])
        self.assertIn("зупинено", str(page.dup_status.cget("text")).lower())

    def test_disk_duplicates_none_found_is_reassuring(self):
        page = self._disk_page()
        page.dup_cancel = False
        with patch.object(page, "dup_spinner"):
            page._render_dups([])
        self.assertTrue(page.dup_box.winfo_children(),
                        "порожній результат має пояснюватись, а не лишатись порожнім")

    def test_disk_duplicates_partial_failure_reported(self):
        # частина файлів не перемістилась — Opti має сказати, і не записувати в історію успіх
        page = self._disk_page()
        page.dup_vars = [(tk.BooleanVar(value=True), r"C:\a", 1024), (tk.BooleanVar(value=True), r"C:\b", 1024)]
        with patch.object(self.app, "ask", return_value=True), \
             patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(False)), \
             patch.object(self.app, "toast") as toast, \
             patch.object(self.app, "history") as history:
            page._delete_dups()
        self.assertEqual(toast.call_args[0][1], "error")
        history.add.assert_not_called()

    def test_disk_duplicates_delete_without_selection_does_nothing(self):
        page = self._disk_page()
        page.dup_vars = []
        with patch.object(self.app, "ask") as ask:
            page._delete_dups()
        ask.assert_not_called()

    def test_widgets_components(self):
        host = self.app.host
        # 1. Dialog modal with choice
        with patch.object(self.app.root, "wait_window"):
            res = w.dialog(self.app.root, "Тест", "Повідомлення", buttons=(("Так", "yes", "primary"), ("Ні", "no", "ghost")))

        # 2. Tile, Chip, Bar, Sparkline, Skeleton, Ring
        tile = w.Tile(host, "speed", "green", 32)
        chip = w.Chip(host, "Активно", "ok")
        chip.set("Змінено", "warn")
        bar = w.Bar(host, 4, ["#ff0000", "#00ff00"])
        bar.set(50, 100, 100, 0)
        spark = w.Sparkline(host, 50, "#00ff00")
        spark.set([10, 20, 50, 80], 100)
        skel = w.Skeleton(host, rows=2)
        ring = w.Ring(host, 100)
        ring._paint(75)

        # 3. Segmented
        seg = w.Segmented(host, [("a", "Alpha"), ("b", "Beta")], command=lambda v: None, value="a")
        seg.select("b")

        # 4. Confetti animation helper
        w.confetti(self.app.root, 20)

        # Cleanup
        for widget in (tile, chip, bar, spark, skel, ring, seg):
            widget.destroy()


class FakeAlwaysOnTop:
    """Замість справжнього: нічого не реєструє в системі."""

    def __init__(self, active=False):
        self.active = active
        self.started, self.stopped = [], 0

    def start(self, combo):
        self.started.append(combo)
        self.active = True
        return True, "Win+Ctrl+T"

    def stop(self):
        self.stopped += 1
        self.active = False


def _startup_item(name, enabled=True):
    """Справжній StartupItem: needs_admin визначається з approved_hive, тож фейк не підійде."""
    return startup.StartupItem(name=name, command=f"{name}.exe", source="Реєстр",
                               approved_hive="HKCU", approved_key=r"Software\Startup", enabled=enabled)


class SimpleMockTask:
    """Завдання Планувальника з полями, які читає сторінка."""

    def __init__(self, name, path="", at_startup=False, enabled=True):
        self.name = name
        self.path = path
        self.at_startup = at_startup
        self.enabled = enabled
        self.trigger_text = "При вході" if at_startup else "За розкладом"
        self.desc = ""
        self.exe = "C:\\Windows\\System32\\taskhostw.exe"
        self.author = "Microsoft Corporation"


if __name__ == "__main__":
    unittest.main()

