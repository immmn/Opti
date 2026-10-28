"""Тести головного класу App, Sidebar, взаємодії з процесами, гарячих клавіш і системних утиліт common.py."""

import subprocess
import time
import tkinter as tk
import unittest
from types import SimpleNamespace
from unittest.mock import MagicMock, patch

from opti import common, topmost
from opti.ui import app as app_module, widgets as w
from opti.ui.app import SECTIONS, App, Sidebar
from opti.ui.page_apps import AppsPage
from tests import tkshare
from tests.test_ui import pump


def setUpModule():
    tkshare.shared_root()  # одне вікно на весь модуль


# допоміжний контекст: для анімаційних тестів потрібно, щоб winfo_ismapped() == True
# (App створено з hidden=True, а перевірка в App.show() дивиться на old_page.winfo_ismapped())
class _MappedFrames:
    def __enter__(self):
        self._orig = tk.Frame.winfo_ismapped
        tk.Frame.winfo_ismapped = lambda self: True
        return self
    def __exit__(self, *args):
        tk.Frame.winfo_ismapped = self._orig


def tearDownModule():
    tkshare.destroy_shared()


class AppIntegrationTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        from tests.isolation import redirect_user_data
        redirect_user_data()  # не писати в справжні налаштування та історію користувача
        w.apply_theme(w.DARK)
        orig_settings, orig_history = app_module.Settings, app_module.History
        orig_heal = app_module.settings_module.heal_autostart
        app_module.Settings = lambda: {
            "theme": "dark", "accent": "brand", "animations": False,
            "tray": False, "minimize_to_tray": True, "tray_hint_shown": False,
            "autostart": False, "autostart_cmd": "", "run_as_admin": False,
            "auto_clean": "daily", "last_auto_clean": 0, "low_disk_alert": True,
            "last_disk_alert": 0, "game_mode": True, "game_priority": True,
            "game_background": True, "game_power": True, "game_extra": ["mygame.exe"],
            "always_on_top": False, "always_on_top_combo": "win+ctrl+t",
            "first_run_done": True,
        }
        app_module.History = lambda: orig_history(path="")
        app_module.settings_module.heal_autostart = lambda reg, s: None

        # App сам створює tk.Tk(); підміняємо його вікном модуля, щоб не множити інтерпретатори
        with patch("tkinter.Tk", return_value=tkshare.shared_root()):
            cls.app = App("overview", hidden=True)
        cls.app.stop_tray()
        app_module.Settings, app_module.History = orig_settings, orig_history
        app_module.settings_module.heal_autostart = orig_heal

    @classmethod
    def tearDownClass(cls):
        tkshare.clear_dialogs(cls.app.root)  # вікно закриває tearDownModule

    def setUp(self):
        tkshare.clear_dialogs(self.app.root)  # діалог міг лишитися від попереднього тесту

    def test_sidebar_interactions(self):
        sb = self.app.sidebar
        # 1. Hover & row_at
        first_key = sb.rows[0][0]
        self.assertEqual(sb._row_at(sb.rows[0][1] + 2), first_key)
        self.assertIsNone(sb._row_at(99999))

        fake_event = MagicMock(y=sb.rows[0][1] + 2)
        sb._motion(fake_event)
        self.assertEqual(sb.hover, first_key)
        sb._set_hover(None)
        self.assertIsNone(sb.hover)

        # 2. Click & switch page
        sb._click(fake_event)
        self.assertEqual(self.app.current, first_key)

        # 3. Bottom chip
        sb._draw_bottom()

    def test_app_shortcuts_and_window(self):
        # 1. Ctrl+K opens palette (mocked)
        with patch.object(self.app, "open_palette") as mock_pal:
            event_k = MagicMock(keycode=75)
            self.app._on_ctrl_key(event_k)
            mock_pal.assert_called_once()

        # 2. Ctrl+1..9 switches section
        event_1 = MagicMock(keycode=49)
        self.app._on_ctrl_key(event_1)
        self.assertEqual(self.app.current, "overview")

        # 3. Window states & show_window
        self.app.show_window(fade=False)
        self.assertEqual(self.app.root.state(), "normal")

        # 4. Notify in different states
        self.app.notify("Тестове сповіщення", "ok")

        with patch.object(self.app, "tray", MagicMock()) as mock_tray:
            self.app.root.withdraw()
            self.app.notify("Фонове сповіщення", "ok")
            mock_tray.notify.assert_called_once()
            self.app.root.deiconify()

    def test_bg_calls_on_error_when_work_raises(self):
        # work() кинув -> on_error зобов'язаний викликатись, done — ні:
        # саме on_error скидає прапорці «йде робота», без нього сторінка лишається заблокована.
        app = self.app
        calls = []

        def boom():
            raise RuntimeError("фонова задача впала")

        def drain(predicate, timeout=3):
            deadline = time.time() + timeout
            while time.time() < deadline and not predicate():
                app._poll()  # у тестах mainloop немає — розбираємо чергу вручну
                time.sleep(0.02)

        with patch.object(app, "info"):
            app.bg(boom, lambda result: calls.append("done"), on_error=lambda: calls.append("on_error"))
            drain(lambda: calls)

        self.assertIn("on_error", calls)
        self.assertNotIn("done", calls)

        # без on_error поведінка не змінюється: done не викликається
        calls.clear()
        with patch.object(app, "info"):
            app.bg(boom, lambda result: calls.append("done"))
            drain(lambda: not app.events.empty())
            app._poll()
        self.assertEqual(calls, [])

    def test_page_unblocks_after_background_error(self):
        # Реальна сторінка: фонова задача падає -> кнопки мають знову стати активними.
        from opti.ui.page_cleaner import CleanerPage

        page = CleanerPage(self.app.host, self.app)
        try:
            with patch.object(self.app, "info"), \
                 patch("opti.ui.page_cleaner.cleaner.scan", side_effect=RuntimeError("диск недоступний")):
                page.scan()
                deadline = time.time() + 3
                while time.time() < deadline and page.busy:
                    self.app._poll()
                    time.sleep(0.02)
            self.assertFalse(page.busy)
            self.assertTrue(page.scan_btn.enabled)
            self.assertTrue(page.clean_btn.enabled)
        finally:
            page.destroy()

    def test_app_lifecycle_ticks(self):
        # 1. _monitor_tick
        with patch.object(self.app.monitor, "sample"):
            self.app._monitor_tick()

        # 2. _background_tick
        with patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(1024 * 1024) if done else None), \
             patch("opti.common.free_space", return_value=5 * 1024**3):
            self.app._background_tick()

        # 3. _game_tick and _game_event
        with patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(("start", "Cyberpunk 2077")) if done else None):
            self.app._game_tick()
            self.app._game_event(("stop", "Cyberpunk 2077"))

        # 4. _heal_autostart
        with patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done("Знайдено помилку") if done else None):
            self.app._heal_autostart()

        # 5. auto_clean
        with patch("opti.cleaner.clean", return_value=(5000000, 10)):
            freed = self.app.auto_clean()
            self.assertGreater(freed, 0)

    def test_app_admin_and_uninstall(self):
        # 1. require_admin
        self.app.admin = True
        self.assertTrue(self.app.require_admin("Твік"))

        self.app.admin = False
        with patch.object(self.app, "ask", return_value=False):
            self.assertFalse(self.app.require_admin("Твік"))

        # 2. elevate
        with patch("opti.ui.app.relaunch_as_admin", return_value=False):
            self.app.elevate()
            if self.app.server:
                self.app.server.close()
                self.app.server = None

        # 3. start_uninstall & launch_installed
        with patch.object(self.app, "show"), \
             patch.object(self.app, "show_window"):
            self.app.pages["settings"] = MagicMock()
            self.app.start_uninstall()
            self.app.pages["settings"].uninstall.assert_called_once()

    def test_app_events_and_errors(self):
        # 1. post and _poll
        called = []
        self.app.post(lambda x: called.append(x), 42)
        self.app._poll()
        self.assertEqual(called, [42])

        # 2. _on_tk_error
        self.app._on_tk_error(ValueError, ValueError("Помилка значення"), None)

        # 3. on_close (minimize_to_tray vs quit)
        self.app.tray = MagicMock()
        self.app.settings["minimize_to_tray"] = True
        self.app.on_close()
        self.assertEqual(self.app.root.state(), "withdrawn")
        self.app.root.deiconify()
        self.app.tray = None

    def test_close_overlays(self):
        # Хрестик не має лишати «висячих» вікон і grab: інакше вікна без рамки (палітра)
        # і повноекранні лишаються на екрані, а кліки перехоплює невидимий діалог.
        root = self.app.root

        def toplevels():
            return [c for c in root.winfo_children() if isinstance(c, tk.Toplevel)]

        dlg = tk.Toplevel(root)
        dlg.transient(root)
        palette = tk.Toplevel(root)
        palette.overrideredirect(True)
        root.update()
        dlg.grab_set()
        self.assertEqual(len(toplevels()), 2)
        self.assertIsNotNone(root.grab_current())

        self.app.tray = MagicMock()
        self.app.settings["minimize_to_tray"] = True
        self.app.on_close()

        self.assertEqual(toplevels(), [])
        self.assertIsNone(root.grab_current())
        self.assertEqual(root.state(), "withdrawn")

        # після повторного показу вікно знову клікабельне
        root.deiconify()
        root.update()
        self.assertIsNone(root.grab_current())
        self.app.tray = None

    def test_root_destroyed_releases_tray_and_server(self):
        # Знищене вікно не має залишати значок у трей і «замок» однієї копії:
        # інакше наступний запуск Opti лише сигналить мертвому процесу.
        app, root = self.app, self.app.root
        saved = (app._closing, app.tray, app.server)
        try:
            app._closing = False
            tray, server = MagicMock(), MagicMock()
            app.tray, app.server = tray, server
            app._on_root_destroyed(MagicMock(widget=root))
            self.assertTrue(app._closing)
            tray.stop.assert_called_once()
            self.assertIsNone(app.tray)
            server.close.assert_called_once()
            self.assertIsNone(app.server)

            # подія від іншого віджета (нащадка) нічого не має чінити
            app._closing = False
            app.tray = MagicMock()
            app._on_root_destroyed(MagicMock(widget=app.sidebar))
            self.assertFalse(app._closing)
        finally:
            app._closing, app.tray, app.server = saved

    def test_page_apps_install_and_bloat(self):
        page = AppsPage(self.app.host, self.app)
        try:
            # 1. Install apps
            page.app_vars["7zip.7zip"] = tk.BooleanVar(value=True)
            self.assertIn("7zip.7zip", page.selected())

            with patch.object(self.app, "ask", return_value=True), \
                 patch.object(self.app, "info"), \
                 patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done([("7zip.7zip", True, "OK")]) if done else None), \
                 patch.object(page, "refresh"):
                page.install()

            # Install failure
            page.app_vars["7zip.7zip"] = tk.BooleanVar(value=True)
            with patch.object(self.app, "ask", return_value=True), \
                 patch.object(self.app, "info"), \
                 patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done([("7zip.7zip", False, "Error")]) if done else None), \
                 patch.object(page, "refresh"):
                page.install()

            # 2. No winget warning
            box = tk.Frame(page)
            page._no_winget(box)
            self.assertTrue(box.winfo_children())
        finally:
            page.destroy()

    # ---------------------------------------------------------------- діалог комбінації клавіш

    def _hotkey_capture(self):
        """Відкриває діалог без реального очікування вікна; повертає (capture, mock ComboListener)."""
        from opti.ui.hotkey_dialog import HotkeyCapture
        cap = HotkeyCapture(self.app)
        with patch("opti.ui.hotkey_dialog.ComboListener") as listener_cls, \
             patch.object(self.app.root, "wait_window"):
            cap.run()
        return cap, listener_cls

    def test_hotkey_dialog_accepts_known_combo(self):
        cap, _ = self._hotkey_capture()
        cap._caught(topmost.MOD_WIN | topmost.MOD_CONTROL, 0x54)
        self.app._poll()
        self.assertEqual(cap.combo, "Win+Ctrl+T")

    def test_hotkey_dialog_ignores_unknown_key(self):
        cap, _ = self._hotkey_capture()
        cap._caught(topmost.MOD_WIN, 0x9999)  # format_combo не знає таку клавішу
        self.app._poll()
        self.assertIsNone(cap.combo, "невідома клавіша не має закривати діалог")

    def test_hotkey_dialog_distinguishes_hint_reasons(self):
        from opti.ui.hotkey_dialog import BARE, NO_HOOK
        cap, _ = self._hotkey_capture()
        cap._bare()
        self.app._poll()
        self.assertEqual(cap.status.cget("text"), BARE)
        cap._bare("no_hook")
        self.app._poll()
        self.assertEqual(cap.status.cget("text"), NO_HOOK)

    def test_hotkey_hint_survives_closed_window(self):
        cap, _ = self._hotkey_capture()
        cap.status.destroy()
        cap._hint("після закриття")  # TclError має бути проковтнуто, а не викинуто

    def test_hotkey_cancel_stops_listener(self):
        cap, listener_cls = self._hotkey_capture()
        cap.cancel()
        self.assertIsNone(cap.combo)
        self.assertTrue(listener_cls.return_value.stop.called)

    @staticmethod
    def _sync_bg(work, done, on_error=None):
        """bg без циклу подій: виконує роботу одразу (у тестах немає mainloop)."""
        done(work())

    def test_animated_transition_runs_and_lands(self):
        # шлях з анімацією (плавний перехід) інакше не виконується жодного разу.
        # Умова в App.show() — саме прапорець w.ANIMATIONS, а не налаштування сторінки
        self.app.show("overview")
        with patch.object(w, "ANIMATIONS", True), _MappedFrames():
            self.app.show("tools")
            new_page = self.app.pages["tools"]
            pump(self.app, 2.0, until=lambda: new_page.winfo_y() == 0)
            self.assertEqual(self.app.current, "tools")
        self.app.show("overview")

    def test_rapid_transition_cancels_previous_animation(self):
        # другий перехід має скасувати перший через _transition_token, а не доганяти його
        self.app.show("overview")
        with patch.object(w, "ANIMATIONS", True), _MappedFrames():
            self.app.show("tools")
            self.app.show("system")
            new_page = self.app.pages["system"]
            pump(self.app, 2.0, until=lambda: new_page.winfo_y() == 0)
            self.assertEqual(self.app.current, "system")
        self.app.show("overview")

    def test_transition_without_previous_page(self):
        self.app.current = None  # перший показ — немає сторінки, яку треба ховати
        with patch.object(w, "ANIMATIONS", True), _MappedFrames():
            self.app.show("tools")
            new_page = self.app.pages["tools"]
            pump(self.app, 2.0, until=lambda: new_page.winfo_y() == 0)
            self.assertEqual(self.app.current, "tools")
        self.app.show("overview")

    def test_refresh_current_calls_page_refresh(self):
        saved, page = self.app.pages["overview"], MagicMock()
        self.app.pages["overview"] = page
        try:
            self.app.refresh_current()
        finally:
            self.app.pages["overview"] = saved
        page.refresh.assert_called_once()

    def test_refresh_current_ignores_missing_page(self):
        self.app.current = "такої сторінки немає"
        self.app.refresh_current()  # не має винятка

    def test_ctrl_key_opens_palette(self):
        with patch.object(self.app, "open_palette") as opened:
            self.app._on_ctrl_key(MagicMock(keycode=75))
        opened.assert_called_once()

    def test_ctrl_key_digits_switch_pages(self):
        order = [k for _, keys in SECTIONS for k in keys]
        with patch.object(self.app, "show") as show:
            self.app._on_ctrl_key(MagicMock(keycode=50))
        show.assert_called_once_with(order[1])

    def test_ctrl_key_out_of_range_switches_nothing(self):
        with patch.object(self.app, "show") as show:
            self.app._on_ctrl_key(MagicMock(keycode=99))
        show.assert_not_called()

    def test_open_palette_creates_and_closes_window(self):
        self.app.open_palette()
        tops = [c for c in self.app.root.winfo_children() if isinstance(c, tk.Toplevel)]
        self.assertTrue(tops, "палітра має відкритися")
        for top in tops:
            top.destroy()

    def test_first_run_marks_done_and_offers_wizard(self):
        self.app.settings["first_run_done"] = False
        with patch.object(self.app, "ask", return_value=True), \
             patch.object(self.app, "quick_optimize") as quick:
            self.app.first_run()
        self.assertTrue(self.app.settings["first_run_done"])
        quick.assert_called_once()

    def test_first_run_can_be_declined(self):
        self.app.settings["first_run_done"] = False
        with patch.object(self.app, "ask", return_value=False), \
             patch.object(self.app, "quick_optimize") as quick:
            self.app.first_run()
        self.assertTrue(self.app.settings["first_run_done"])
        quick.assert_not_called()

    def test_quick_optimize_shows_window_and_opens_wizard(self):
        with patch("opti.ui.wizard.QuickOptimize") as wizard:
            self.app.quick_optimize()
        wizard.assert_called_once_with(self.app)

    def test_topmost_toggled_reports_state(self):
        for state, kind in ((True, "ok"), (False, "info"), (None, "error")):
            with self.subTest(state=state), patch.object(self.app, "post") as post:
                self.app._topmost_toggled(state)
            self.assertEqual(post.call_args[0][2], kind)

    def test_always_on_top_enabled(self):
        with patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch.object(self.app, "_switch_always_on_top", return_value=None), \
             patch.object(self.app, "notify") as notify, \
             patch.object(self.app, "refresh_current"):
            self.app.set_always_on_top(True)
        self.assertTrue(self.app.settings["always_on_top"])
        notify.assert_called_once()

    def test_always_on_top_failure_rolls_back_setting(self):
        with patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch.object(self.app, "_switch_always_on_top", return_value="комбінація зайнята"), \
             patch.object(self.app, "info") as info, \
             patch.object(self.app, "refresh_current"):
            self.app.set_always_on_top(True)
        self.assertFalse(self.app.settings["always_on_top"], "невдача не має лишатись у налаштуваннях")
        info.assert_called_once()

    def test_always_on_top_failure_silent_when_notice_off(self):
        with patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch.object(self.app, "_switch_always_on_top", return_value=" зайнята"), \
             patch.object(self.app, "info") as info, \
             patch.object(self.app, "refresh_current"):
            self.app.set_always_on_top(True, notice=False)
        info.assert_not_called()

    def _topmost_mock(self, active=True, restart=(True, "Win+Ctrl+X")):
        mock = MagicMock()
        mock.active = active
        mock.restart.return_value = restart
        return mock

    def test_change_combo_success_saves_lowercase(self):
        with patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch.object(self.app, "topmost", self._topmost_mock()), \
             patch.object(self.app, "notify") as notify, \
             patch.object(self.app, "refresh_current"):
            self.app.change_always_on_top_combo("win+ctrl+x")
        self.assertEqual(self.app.settings["always_on_top_combo"], "win+ctrl+x")
        notify.assert_called_once()

    def test_change_combo_busy_keeps_previous(self):
        topmost_mock = self._topmost_mock(restart=(False, "WIN+CTRL+X"))
        with patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch.object(self.app, "topmost", topmost_mock), \
             patch.object(self.app, "info") as info:
            self.app.change_always_on_top_combo("win+ctrl+x")
        info.assert_called_once()

    def test_change_combo_while_off_only_verifies(self):
        # вимкнено -> перевіряємо, що комбінація вільна, і не залишаємо функцію увімкненою
        topmost_mock = self._topmost_mock(active=False)
        with patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch.object(self.app, "topmost", topmost_mock), \
             patch.object(self.app, "toast") as toast, \
             patch.object(self.app, "refresh_current"):
            self.app.change_always_on_top_combo("win+ctrl+x")
        topmost_mock.stop.assert_called_once()
        toast.assert_called_once()
        self.assertEqual(self.app.settings["always_on_top_combo"], "win+ctrl+x")

    def test_apps_page_survives_missing_winget(self):
        # Звіт №4: коли winget недоступний, clear(box) знищує кнопки й status,
        # але стан лишався старим -> наступний виклик _update_catalog падав на знищеному віджеті.
        page = AppsPage(self.app.host, self.app)
        try:
            page._render_catalog({"7zip.7zip"})  # каталог доступний
            page._render_catalog(None)            # winget зник
            self.assertEqual(page.installed_ids, set())
            page._update_catalog()                 # не має впасти
            page.save_list()                       # і не має впасти (діалогів не торкаємось)
        finally:
            page.destroy()

    def test_common_utilities(self):
        # 1. Formatting
        self.assertEqual(common.human(500), "500 Б")
        self.assertEqual(common.human(1024), "1.0 КБ")
        self.assertEqual(common.human(1024**2), "1.0 МБ")
        self.assertEqual(common.human(1024**3), "1.0 ГБ")
        self.assertEqual(common.human(1024**4), "1.0 ТБ")

        self.assertEqual(common.plural(1, "файл", "файли", "файлів"), "файл")
        self.assertEqual(common.plural(3, "файл", "файли", "файлів"), "файли")
        self.assertEqual(common.plural(5, "файл", "файли", "файлів"), "файлів")
        self.assertEqual(common.files_word(2), "файли")

        self.assertEqual(common.ago(5), "5 днів тому")
        self.assertEqual(common.ago(90), "3 місяці тому")
        self.assertEqual(common.ago(730), "2 роки тому")

        self.assertIn("год", common.duration(3600))
        self.assertIn("хв", common.duration(120))
        self.assertIn("дн", common.duration(86400 * 2))

        # 2. Paths and resources
        self.assertTrue(common.resource_path("icons"))
        self.assertGreaterEqual(common.free_space(), 0)

        # 3. Log
        common.log("Тестовий запис у журнал")

        # 4. Run commands (with mocks)
        proc_ok = subprocess.CompletedProcess(args=["cmd"], returncode=0, stdout=b"OK", stderr=b"")
        with patch("subprocess.run", return_value=proc_ok):
            code, out = common.run(["cmd", "/c", "echo OK"])
            self.assertEqual(code, 0)
            code_ps, out_ps = common.run_ps("Get-Date")
            self.assertEqual(code_ps, 0)

        with patch("subprocess.run", side_effect=OSError("Command not found")):
            code_err, out_err = common.run(["invalid_cmd"])
            self.assertEqual(code_err, -1)
            code_ps_err, out_ps_err = common.run_ps("invalid_ps")
            self.assertEqual(code_ps_err, -1)

        # 5. Admin functions
        with patch("ctypes.windll.shell32.IsUserAnAdmin", return_value=1):
            self.assertTrue(common.is_admin())

        with patch("ctypes.windll.shell32.ShellExecuteW", return_value=42):
            self.assertTrue(common.relaunch_as_admin())
            self.assertTrue(common.open_admin_console("Тест", "echo 1"))
            self.assertTrue(common.shell_open("https://example.com"))

        with patch("opti.common.run_elevated", return_value=0):
            self.assertEqual(common.run_ps_elevated("Write-Host 1"), 0)

        # 6. close_splash
        common.close_splash()


# ---------------------------------------------------------------- сторінка «Програми»

    def _apps_page(self):
        page = AppsPage(self.app.host, self.app)
        self.addCleanup(page.destroy)
        return page

    @staticmethod
    def _appx(title="Тестова програма"):
        return SimpleNamespace(title=title, package="Test.Package")

    def _with_extras(self, page, titles=("Перша", "Друга"), chosen=(0,)):
        """Справжній _render_extra створює прапорці й кнопку «Прибрати»; лишаємо позначеними лише обрані."""
        items = [SimpleNamespace(recommended=False, title=t, package=f"Pkg.{i}", desc="")
                 for i, t in enumerate(titles)]
        page._render_extra(items)
        for i in range(len(items)):
            page.appx_vars[i][1].set(i in chosen)
        return [a for a, _ in page.appx_vars]

    def test_remove_extra_nothing_chosen_is_noop(self):
        page = self._apps_page()
        self._with_extras(page, chosen=())
        with patch("opti.ui.page_apps.appx.remove") as remove:
            page.remove_extra()
        remove.assert_not_called()

    def test_remove_extra_declined_by_user(self):
        page = self._apps_page()
        self._with_extras(page)
        with patch.object(self.app, "ask", return_value=False), \
             patch("opti.ui.page_apps.appx.remove") as remove:
            page.remove_extra()
        remove.assert_not_called()
        self.assertFalse(page.busy)

    def test_remove_extra_partial_failure_is_reported(self):
        page = self._apps_page()
        items = self._with_extras(page, titles=("Перша", "Друга"), chosen=(0,))

        def bg(work, done, on_error=None):
            done(work())

        with patch.object(self.app, "ask", return_value=True), \
             patch.object(self.app, "bg", side_effect=bg), \
             patch("opti.ui.page_apps.appx.remove",
                  return_value=[(items[0], True), (items[1], False)]) as remove, \
             patch("opti.ui.page_apps.appx.installed", return_value=[]), \
             patch.object(self.app, "history") as history, \
             patch.object(self.app, "info") as info:
            page.remove_extra()
        remove.assert_called_once_with([items[0]])  # прибираються лише позначені
        self.assertFalse(page.busy, "сторінка не має лишатися зайнятою")
        history.add.assert_called()
        info.assert_called_once()

    def test_remove_extra_full_success_toasts(self):
        page = self._apps_page()
        items = self._with_extras(page, titles=("Перша", "Друга"), chosen=(0,))

        def bg(work, done, on_error=None):
            done(work())

        with patch.object(self.app, "ask", return_value=True), \
             patch.object(self.app, "bg", side_effect=bg), \
             patch("opti.ui.page_apps.appx.remove",
                  return_value=[(items[0], True)]), \
             patch("opti.ui.page_apps.appx.installed", return_value=[]), \
             patch.object(self.app, "history"), \
             patch.object(self.app, "info") as info, \
             patch.object(self.app, "toast") as toast:
            page.remove_extra()
        info.assert_not_called()
        self.assertTrue(toast.called)

    def test_remove_extra_registers_on_error_hook(self):
        # помилка в remove() іде через bg: без on_error сторінка лишилася б зайнятою назавжди
        page = self._apps_page()
        self._with_extras(page)
        with patch.object(self.app, "ask", return_value=True), \
             patch.object(self.app, "bg") as bg:
            page.remove_extra()
        self.assertIn("on_error", bg.call_args[1], "bg має отримати on_error")
        self.assertTrue(page.busy)
        bg.call_args[1]["on_error"]()
        self.assertFalse(page.busy, "on_error має звільнити сторінку")

    def test_open_list_cancelled_dialog(self):
        page = self._apps_page()
        with patch("opti.ui.page_apps.filedialog.askopenfilename", return_value=""), \
             patch("opti.ui.page_apps.apps.import_list") as importer:
            page.open_list()
        importer.assert_not_called()

    def test_open_list_broken_file_shows_warning(self):
        page = self._apps_page()
        with patch("opti.ui.page_apps.filedialog.askopenfilename", return_value="list.json"), \
             patch("opti.ui.page_apps.apps.import_list", side_effect=ValueError("не JSON")), \
             patch.object(self.app, "info") as info:
            page.open_list()
        info.assert_called_once()

    def test_open_list_waits_for_catalog(self):
        page = self._apps_page()
        page.app_vars, page.installed_ids, page.loaded = {}, set(), False
        with patch("opti.ui.page_apps.filedialog.askopenfilename", return_value="list.json"), \
             patch("opti.ui.page_apps.apps.import_list", return_value=["7zip.7zip"]), \
             patch.object(self.app, "toast") as toast:
            page.open_list()
        self.assertIn("Зачекайте", toast.call_args[0][0])

    def test_open_list_marks_catalog_and_collects_extras(self):
        page = self._apps_page()
        page._render_catalog(set())  # порожній список встановлених -> у каталозі є всі
        page.loaded = True
        known = next(iter(page.app_vars), None)
        self.assertIsNotNone(known, "каталог має містити хоча б одну програму")
        with patch("opti.ui.page_apps.filedialog.askopenfilename", return_value="list.json"), \
             patch("opti.ui.page_apps.apps.import_list",
                   return_value=[known, "ПозаКаталогом"]), \
             patch.object(self.app, "toast") as toast:
            page.open_list()
        self.assertTrue(page.app_vars[known].get(), "програма з каталогу має бути позначена")
        self.assertEqual(page.extra_ids, ["ПозаКаталогом"], "поза каталогом йде в extras")
        self.assertIn("Позначено 2", toast.call_args[0][0])
        self.assertIn("позначено 1 програм", page.mine_hint.cget("text"))

    def test_open_list_skips_already_installed(self):
        page = self._apps_page()
        page._render_catalog(set())
        page.loaded = True
        known = next(iter(page.app_vars), None)
        with patch("opti.ui.page_apps.filedialog.askopenfilename", return_value="list.json"), \
             patch("opti.ui.page_apps.apps.import_list", return_value=[known]), \
             patch.object(self.app, "toast"):
            page.open_list()
        # програма з каталогу й позначена -> це не «поза каталогом»
        self.assertEqual(page.extra_ids, [])


# ---------------------------------------------------------------- таймери App

    def test_background_tick_runs_auto_clean_when_due(self):
        # раз на добу/тиждень — автоочищення має реально запускатись
        saved = (self.app.settings["auto_clean"], self.app.settings["last_auto_clean"])
        try:
            self.app.settings["auto_clean"] = "daily"
            self.app.settings["last_auto_clean"] = 0
            with patch.object(self.app, "bg") as bg, patch.object(self.app, "notify"), \
                 patch.object(self.app, "_is_alive", return_value=True):
                self.app._background_tick()
            bg.assert_called_once()
        finally:
            self.app.settings["auto_clean"], self.app.settings["last_auto_clean"] = saved

    def test_background_tick_skips_auto_clean_when_recent(self):
        saved = (self.app.settings["auto_clean"], self.app.settings["last_auto_clean"])
        try:
            self.app.settings["auto_clean"] = "daily"
            self.app.settings["last_auto_clean"] = time.time()
            with patch.object(self.app, "bg") as bg, patch.object(self.app, "_is_alive", return_value=True):
                self.app._background_tick()
            bg.assert_not_called()
        finally:
            self.app.settings["auto_clean"], self.app.settings["last_auto_clean"] = saved

    def test_background_tick_warns_on_low_disk(self):
        saved = self.app.settings["last_disk_alert"]
        try:
            self.app.settings["low_disk_alert"] = True
            self.app.settings["last_disk_alert"] = 0
            usage = type("U", (), {"total": 500 * 1024 ** 3})()
            with patch("opti.ui.app.free_space", return_value=2 * 1024 ** 3), \
                 patch("opti.ui.app.shutil.disk_usage", return_value=usage), \
                 patch.object(self.app, "notify") as notify, \
                 patch.object(self.app, "_is_alive", return_value=True):
                self.app._background_tick()
            notify.assert_called()
            self.assertEqual(notify.call_args[0][1], "warn")
            self.assertIn("Очищення", notify.call_args[0][0])
        finally:
            self.app.settings["last_disk_alert"] = saved

    def test_background_tick_quiet_with_free_space(self):
        saved = self.app.settings["last_disk_alert"]
        try:
            self.app.settings["low_disk_alert"] = True
            self.app.settings["last_disk_alert"] = 0
            usage = type("U", (), {"total": 500 * 1024 ** 3})()
            with patch("opti.ui.app.free_space", return_value=200 * 1024 ** 3), \
                 patch("opti.ui.app.shutil.disk_usage", return_value=usage), \
                 patch.object(self.app, "notify") as notify, \
                 patch.object(self.app, "_is_alive", return_value=True):
                self.app._background_tick()
            notify.assert_not_called()
        finally:
            self.app.settings["last_disk_alert"] = saved

    def test_background_tick_returns_when_app_is_closing(self):
        with patch.object(self.app, "_is_alive", return_value=False), \
             patch.object(self.app, "bg") as bg:
            self.app._background_tick()
        bg.assert_not_called()

    def test_heal_autostart_notifies_with_message(self):
        with patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch.object(app_module.settings_module, "heal_autostart", return_value="запис виправлено"), \
             patch.object(self.app, "notify") as notify:
            self.app._heal_autostart()
        notify.assert_called_once()

    def test_heal_autostart_silent_without_message(self):
        with patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch.object(app_module.settings_module, "heal_autostart", return_value=None), \
             patch.object(self.app, "notify") as notify:
            self.app._heal_autostart()
        notify.assert_not_called()

    def test_heal_autostart_survives_os_error(self):
        # помилка у робочому потоці не має зупиняти програму
        with patch.object(self.app, "bg", side_effect=self._sync_bg), \
             patch.object(app_module.settings_module, "heal_autostart", side_effect=OSError("немає доступу")), \
             patch.object(self.app, "notify") as notify:
            self.app._heal_autostart()
        notify.assert_not_called()

    def test_monitor_tick_updates_current_page(self):
        page = MagicMock()
        saved = self.app.pages.get(self.app.current)
        if saved is None:
            self.skipTest("немає поточної сторінки")
        self.app.pages[self.app.current] = page
        try:
            with patch.object(self.app, "_is_alive", return_value=True), \
                 patch.object(self.app.root, "state", return_value="normal"), \
                 patch.object(self.app.monitor, "sample"):
                self.app._monitor_tick()
        finally:
            self.app.pages[self.app.current] = saved
        page.on_tick.assert_called_once()

    def test_monitor_tick_survives_broken_page(self):
        # сторінка може кинути помилку в on_tick — моніторинг не має на цьому падати
        page = MagicMock()
        page.on_tick.side_effect = RuntimeError("сторінка зламалась")
        saved = self.app.pages.get(self.app.current)
        if saved is None:
            self.skipTest("немає поточної сторінки")
        self.app.pages[self.app.current] = page
        try:
            with patch.object(self.app, "_is_alive", return_value=True), \
                 patch.object(self.app.root, "state", return_value="normal"), \
                 patch.object(self.app.monitor, "sample"):
                self.app._monitor_tick()  # не має винятка
        finally:
            self.app.pages[self.app.current] = saved

    def test_monitor_tick_returns_when_closing(self):
        with patch.object(self.app, "_is_alive", return_value=False), \
             patch.object(self.app.monitor, "sample") as sample:
            self.app._monitor_tick()
        sample.assert_not_called()


# ---------------------------------------------------------------- сторінка «Огляд»

    def _overview_page(self):
        from opti.ui.page_overview import OverviewPage
        page = OverviewPage(self.app.host, self.app)
        self.addCleanup(page.destroy)
        return page

    def test_overview_restore_point_success_is_recorded(self):
        page = self._overview_page()
        with patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(0)), \
             patch.object(self.app, "history") as history, patch.object(self.app, "toast") as toast, \
             patch.object(page, "spinner"):
            page.create_point()
        history.add.assert_called_once()
        # успіх показується типом за замовчуванням, без другого аргументу
        self.assertIn("Точку відновлення створено", toast.call_args[0][0])
        self.assertEqual(len(toast.call_args[0]), 1)

    def test_overview_restore_point_refused_explains_reason(self):
        # код != 0 від WMI — треба сказати, що саме не так, інакше користувач шукатиме причину сам
        page = self._overview_page()
        with patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(5)), \
             patch.object(self.app, "history") as history, patch.object(self.app, "toast") as toast, \
             patch.object(page, "spinner"):
            page.create_point()
        history.add.assert_not_called()
        self.assertEqual(toast.call_args[0][1], "error")
        self.assertIn("захист системи", toast.call_args[0][0])

    def test_overview_restore_point_cancelled_is_not_recorded(self):
        # None — точка не створена (запит прав не було); записувати в історію не можна
        page = self._overview_page()
        with patch.object(self.app, "bg", side_effect=lambda work, done, on_error=None: done(None)), \
             patch.object(self.app, "history") as history, patch.object(self.app, "toast") as toast, \
             patch.object(page, "spinner"):
            page.create_point()
        history.add.assert_not_called()
        toast.assert_not_called()

    def test_overview_gpu_card_renders_live_data(self):
        page = self._overview_page()
        data = {"name": "NVIDIA RTX 4070", "driver": "551.23", "temp": 65.0, "util": 30.0,
                "mem_used": 2048.0, "mem_total": 12288.0, "clock": 2400.0, "fan": 40.0}
        self.app.monitor.gpu = data
        self.app.monitor.gpu_available = True
        try:
            page._update_gpu()
            self.assertTrue(page.gpu_card.winfo_manager(), "картка відеокарти має з'явитися")
            self.assertEqual(page.gpu_stats["temp"].cget("text"), "65°C")
            self.assertEqual(page.gpu_stats["util"].cget("text"), "30%")
            self.assertEqual(page.gpu_stats["clock"].cget("text"), "2400 МГц")
            self.assertIn("ГБ", page.gpu_stats["mem"].cget("text"))
        finally:
            self.app.monitor.gpu = None

    def test_overview_gpu_card_hidden_without_nvidia(self):
        page = self._overview_page()
        self.app.monitor.gpu = {"name": "x", "driver": "1", "temp": 1.0, "util": 1.0,
                                "mem_used": 1.0, "mem_total": 2.0, "clock": 1.0, "fan": 1.0}
        self.app.monitor.gpu_available = True
        page._update_gpu()
        self.app.monitor.gpu_available = False
        try:
            # картка ховається лише коли вона реально показана (winfo_ismapped),
            # а вікно в тестах приховане — підміняємо саме цю перевірку
            with patch.object(page.gpu_card, "winfo_ismapped", return_value=True):
                page._update_gpu()
            self.assertFalse(page.gpu_card.winfo_manager(), "без NVIDIA картка ховається")
        finally:
            self.app.monitor.gpu = None

    def test_overview_gpu_unknown_values_show_dash(self):
        page = self._overview_page()
        self.app.monitor.gpu = {"name": "AMD", "driver": "?", "temp": None, "util": None,
                                "mem_used": None, "mem_total": None, "clock": None, "fan": None}
        self.app.monitor.gpu_available = True
        try:
            page._update_gpu()
            self.assertEqual(page.gpu_stats["temp"].cget("text"), "—",
                             "невідоме значення показуємо прочерком, а не нулем")
        finally:
            self.app.monitor.gpu = None

    def test_overview_collect_reports_pending_reboot(self):
        page = self._overview_page()
        with patch("opti.ui.page_overview.sysinfo.collect", return_value=MagicMock()), \
             patch("opti.ui.page_overview.startup.list_items", return_value=[]), \
             patch("opti.ui.page_overview.network.adapters", return_value=[]), \
             patch("opti.ui.page_overview.network.link_warnings", return_value=[]), \
             patch("opti.ui.page_overview.systools.reboot_pending", return_value=True), \
             patch("opti.ui.page_overview.security.check", return_value=[]):
            page._extra_cache = None
            extras = page._collect()[-1]
        self.assertTrue(any("перезавантаження" in str(item[0] if isinstance(item, tuple) else item)
                            for item in extras),
                        "Windows, що чекає перезавантаження, має попередити користувача")

    def test_overview_collect_uses_cache_within_window(self):
        page = self._overview_page()
        page._extra_cache = [("застаріле попередження", None)]
        page._extra_time = time.time()
        with patch("opti.ui.page_overview.sysinfo.collect", return_value=MagicMock()), \
             patch("opti.ui.page_overview.startup.list_items", return_value=[]), \
             patch("opti.ui.page_overview.network.link_warnings") as warnings:
            extras = page._collect()[-1]
        warnings.assert_not_called()  # свіжий кеш — не смикаємо мережу зайво
        self.assertTrue(any((isinstance(x, tuple) and x[0] == "застаріле попередження") or x == "застаріле попередження"
                            for x in extras))


# ---------------------------------------------------------------- діалоги та підвищення прав

    def test_dialog_helpers_delegate_to_widgets(self):
        with patch("opti.ui.app.w.ask", return_value=True) as ask, \
             patch("opti.ui.app.w.info") as info, \
             patch("opti.ui.app.w.prompt", return_value="введений текст") as prompt, \
             patch.object(self.app, "toaster") as toaster:
            self.assertTrue(self.app.ask("Запитання", "Текст", ok="Так"))
            self.app.info("Відомість", "Текст")
            self.assertEqual(self.app.prompt("Ключ", "Введіть"), "введений текст")
            self.app.toast("готово")
        ask.assert_called_once()
        info.assert_called_once()
        prompt.assert_called_once()
        toaster.show.assert_called_once_with("готово", "ok")

    def test_elevate_releases_lock_then_relaunches(self):
        saved = self.app.server
        self.app.server = MagicMock()
        try:
            with patch("opti.ui.app.relaunch_as_admin", return_value=True) as relaunch, \
                 patch.object(self.app, "quit") as quit_:
                self.app.elevate()
            relaunch.assert_called_once()
            args = relaunch.call_args[0][0]
            self.assertIn("--no-elevate", args, "щоб нова копія не піднімала ще один запит")
            quit_.assert_called_once()
            self.assertIsNone(self.app.server, "замок звільнено перед перезапуском")
        finally:
            self.app.server = saved

    def test_elevate_restores_lock_when_uac_declined(self):
        saved = self.app.server
        self.app.server = MagicMock()
        try:
            with patch("opti.ui.app.relaunch_as_admin", return_value=False), \
                 patch("opti.ui.instance.Server") as server_cls:
                self.app.elevate()
            server_cls.assert_called_once()
            self.assertIsNotNone(self.app.server, "після відмови замок має повернутися")
        finally:
            self.app.server = saved

    def test_elevate_survives_lock_failure(self):
        saved = self.app.server
        self.app.server = None
        try:
            with patch("opti.ui.app.relaunch_as_admin", return_value=False), \
                 patch("opti.ui.instance.Server", side_effect=OSError("порт зайнятий")):
                self.app.elevate()  # не має винятка
            self.assertIsNone(self.app.server)
        finally:
            self.app.server = saved

    def test_launch_installed_starts_new_copy_and_quits(self):
        saved = self.app.server
        self.app.server = MagicMock()
        try:
            with patch("opti.ui.app.subprocess.Popen") as popen, \
                 patch.object(self.app, "quit") as quit_:
                self.app.launch_installed()
            popen.assert_called_once()
            quit_.assert_called_once()
            self.assertIsNone(self.app.server, "замок звільнено, інакше нова копія закриється")
        finally:
            self.app.server = saved


# ---------------------------------------------------------------- палітра команд (Ctrl+K)

    def _palette(self):
        from opti.ui.palette import CommandPalette
        palette = CommandPalette(self.app)
        self.addCleanup(palette.close)
        return palette

    def test_palette_lists_all_commands_when_query_empty(self):
        palette = self._palette()
        palette.query.set("")
        self.assertEqual(len(palette._filtered()), min(len(palette.items), palette.MAX))

    def test_palette_filters_by_title(self):
        palette = self._palette()
        palette.query.set("очищення")
        found = palette._filtered()
        self.assertTrue(found)
        for item in found:
            self.assertIn("очищення", (item[0] + " " + item[5]).lower())

    def test_palette_matches_keywords(self):
        # пошук має працювати й за ключовими словами, а не лише заголовком
        palette = self._palette()
        palette.query.set("dns")
        self.assertTrue(palette._filtered(), "пошук за ключовим словом має знаходити команду")

    def test_palette_shows_placeholder_when_nothing_found(self):
        palette = self._palette()
        palette.query.set("абракадабра")
        palette._render()
        self.assertEqual(palette.visible, [])

    def test_palette_moves_selection_and_wraps_around(self):
        palette = self._palette()
        palette.query.set("")
        palette._render()
        count = len(palette.visible)
        self.assertGreater(count, 1)
        palette.selected = 0
        palette._move(1)
        self.assertEqual(palette.selected, 1)
        palette._move(-2)  # з 1 назад на 0, далі на останній
        self.assertEqual(palette.selected, count - 1)

    def test_palette_move_ignored_without_results(self):
        palette = self._palette()
        palette.query.set("абракадабра")
        palette._render()
        palette._move(1)  # не має винятка й не рухає вибір
        self.assertEqual(palette.selected, 0)

    def test_palette_run_without_results_is_noop(self):
        palette = self._palette()
        palette.query.set("абракадабра")
        palette._render()
        palette._run()  # не має нічого запускати

    def test_palette_run_executes_selected_command(self):
        palette = self._palette()
        action = MagicMock()
        palette.visible = [("Команда", "підказка", "bolt", "blue", action, "ключ")]
        palette.selected = 0
        palette._run()
        # команда навмисно відкладена на 50 мс після закриття вікна — проганяємо цикл подій
        deadline = time.time() + 1.0
        while time.time() < deadline and not action.called:
            self.app.root.update()
            time.sleep(0.01)
        action.assert_called_once()

    def test_palette_run_closes_itself(self):
        palette = self._palette()
        palette.visible = [("Команда", "підказка", "bolt", "blue", lambda: None, "ключ")]
        palette._run()
        self.assertFalse(palette.top.winfo_exists(), "після виконання палітра закривається")


# ---------------------------------------------------------------- бічна панель навігації

    def _sidebar(self):
        sidebar = Sidebar(self.app)
        self.addCleanup(sidebar.destroy)
        return sidebar

    def test_sidebar_row_lookup(self):
        sidebar = self._sidebar()
        key, top = sidebar.rows[0]
        with patch.object(sidebar.menu, "canvasy", side_effect=lambda y: y):
            self.assertEqual(sidebar._row_at(top + 2), key, "координата рядка має давати його ключ")
            self.assertIsNone(sidebar._row_at(top - 500), "поза рядками ключа немає")

    def test_sidebar_wheel_scrolls_only_when_scrollable(self):
        sidebar = self._sidebar()
        with patch.object(type(sidebar), "scrollable", new=property(lambda self: True)), \
             patch.object(sidebar.menu, "yview_scroll") as scroll:
            sidebar._wheel(MagicMock(delta=-120))
        scroll.assert_called_once()

        with patch.object(type(sidebar), "scrollable", new=property(lambda self: False)), \
             patch.object(sidebar.menu, "yview_scroll") as scroll:
            sidebar._wheel(MagicMock(delta=-120))
        scroll.assert_not_called()

    def test_sidebar_motion_changes_cursor_over_row(self):
        sidebar = self._sidebar()
        key, top = sidebar.rows[0]
        with patch.object(sidebar, "_row_at", return_value=key), \
             patch.object(sidebar, "_set_hover"):
            sidebar._motion(MagicMock(y=top + 1))
        self.assertEqual(str(sidebar.menu.cget("cursor")), "hand2")

        with patch.object(sidebar, "_row_at", return_value=None), \
             patch.object(sidebar, "_set_hover"):
            sidebar._motion(MagicMock(y=9999))
        self.assertEqual(str(sidebar.menu.cget("cursor")), "")

    def test_sidebar_click_opens_page(self):
        sidebar = self._sidebar()
        key, _ = sidebar.rows[0]
        with patch.object(self.app, "show") as show:
            sidebar._click(MagicMock(y=1))
            self.assertFalse(show.called, "клік у порожне місце не має перемикати сторінку")
            with patch.object(sidebar, "_row_at", return_value=key):
                sidebar._click(MagicMock(y=1))
        show.assert_called_once_with(key)

    def test_sidebar_hover_ignored_when_unchanged(self):
        sidebar = self._sidebar()
        key, _ = sidebar.rows[0]
        sidebar.hover = key
        with patch.object(sidebar.menu, "itemconfigure") as configure:
            sidebar._set_hover(key)
        configure.assert_not_called()

    def test_sidebar_reveal_without_layout_does_nothing(self):
        sidebar = self._sidebar()
        with patch.object(sidebar.menu, "winfo_height", return_value=1), \
             patch.object(sidebar.menu, "yview_moveto") as move:
            sidebar._reveal(100)
        move.assert_not_called()

    def test_sidebar_reveal_scrolls_top_when_not_scrollable(self):
        sidebar = self._sidebar()
        with patch.object(type(sidebar), "scrollable", new=property(lambda self: False)), \
             patch.object(sidebar.menu, "winfo_height", return_value=600), \
             patch.object(sidebar.menu, "yview_moveto") as move:
            sidebar._reveal(100)
        move.assert_called_once_with(0)

    def test_sidebar_set_active_marks_row(self):
        sidebar = self._sidebar()
        key = next(k for k, _ in sidebar.rows if k != sidebar.active)
        previous = sidebar.active
        sidebar.set_active(key)
        self.assertEqual(sidebar.active, key)
        # текст попереднього активного пункту повертається до приглушеного
        sidebar._set_hover(previous)
        self.assertEqual(sidebar.active, key, "наведення не має змінювати активний пункт")


# ---------------------------------------------------------------- трей, закриття, цикл подій

    def test_start_and_stop_tray(self):
        saved = self.app.tray
        self.app.tray = None
        try:
            with patch("opti.ui.tray.Tray") as tray_cls:
                self.app.start_tray()
            tray_cls.assert_called_once_with(self.app)
            tray = self.app.tray
            self.app.start_tray()  # повторний виклик не створює другий трей
            self.app.stop_tray()
            self.assertIsNone(self.app.tray)
            self.assertTrue(tray.stop.called)
        finally:
            self.app.tray = saved

    def test_start_tray_survives_failure(self):
        saved = self.app.tray
        self.app.tray = None
        try:
            with patch("opti.ui.tray.Tray", side_effect=OSError("немає трея")), \
                 patch("opti.ui.app.log") as log_:
                self.app.start_tray()
            self.assertIsNone(self.app.tray, "недоступний трей не має ламати програму")
            log_.assert_called_once()
        finally:
            self.app.tray = saved

    def test_close_hides_to_tray_and_hints_once(self):
        saved = (self.app.tray, self.app.settings["minimize_to_tray"],
                 self.app.settings["tray_hint_shown"])
        try:
            self.app.tray = MagicMock()
            self.app.settings["minimize_to_tray"] = True
            self.app.settings["tray_hint_shown"] = False
            with patch.object(self.app, "notify") as notify, \
                 patch.object(self.app.root, "withdraw") as withdraw:
                self.app.on_close()
            withdraw.assert_called_once()
            notify.assert_called_once()  # підказка про трей — один раз
            self.app.settings["tray_hint_shown"] = True
            with patch.object(self.app, "notify") as notify, \
                 patch.object(self.app.root, "withdraw"):
                self.app.on_close()
            notify.assert_not_called()  # далі не нагадуємо
        finally:
            (self.app.tray, self.app.settings["minimize_to_tray"],
             self.app.settings["tray_hint_shown"]) = saved

    def test_close_without_tray_quits(self):
        saved = (self.app.tray, self.app.settings["minimize_to_tray"])
        self.app.tray = None
        try:
            self.app.settings["minimize_to_tray"] = True
            with patch.object(self.app, "quit") as quit_:
                self.app.on_close()
            quit_.assert_called_once()
        finally:
            self.app.tray, self.app.settings["minimize_to_tray"] = saved

    def test_show_window_fades_in(self):
        with patch.object(self.app.root, "deiconify"), patch.object(self.app.root, "state"), \
             patch.object(self.app.root, "lift"), patch.object(self.app.root, "focus_force"), \
             patch.object(self.app.root, "attributes") as attributes, \
             patch("opti.ui.app.w.dark_titlebar"):
            self.app.show_window(fade=True)
        attributes.assert_any_call("-alpha", 0.0)

    def test_poll_ignores_errors_of_destroyed_widgets(self):
        # сторінку вже перебудували (зміна теми) — це не помилка, про неї не сообщаємо
        def boom():
            raise tk.TclError("bad window path .!frame")

        self.app.events.put((boom, (), {}))
        with patch.object(self.app, "_on_tk_error") as handler:
            self.app._poll()
        handler.assert_not_called()

    def test_poll_reports_real_errors_and_keeps_going(self):
        seen = []

        def boom():
            raise RuntimeError("помилка дії")

        def fine():
            seen.append(1)

        self.app.events.put((boom, (), {}))
        self.app.events.put((fine, (), {}))
        with patch.object(self.app, "_on_tk_error") as handler:
            self.app._poll()
        handler.assert_called_once()
        self.assertEqual(seen, [1], "помилка однієї дії не має зупиняти цикл подій")

    def test_tk_error_is_logged_and_shown(self):
        with patch("opti.ui.app.log") as log_, patch.object(self.app, "toast") as toast:
            self.app._on_tk_error(RuntimeError, RuntimeError("щось пішло не так"), None)
        log_.assert_called_once()
        toast.assert_called_once_with("Помилка: щось пішло не так", "error")

    def test_tk_error_silent_when_closing(self):
        saved = self.app._closing
        self.app._closing = True
        try:
            with patch("opti.ui.app.log") as log_, patch.object(self.app, "toast") as toast:
                self.app._on_tk_error(RuntimeError, RuntimeError("пізно"), None)
            log_.assert_not_called()
            toast.assert_not_called()
        finally:
            self.app._closing = saved

    def test_tk_error_silent_for_destroyed_application(self):
        with patch("opti.ui.app.log") as log_, patch.object(self.app, "toast") as toast:
            for message in ("application has been destroyed", "bad window path .!x"):
                self.app._on_tk_error(RuntimeError, RuntimeError(message), None)
        log_.assert_not_called()
        toast.assert_not_called()

    def test_cancel_all_after_survives_broken_widgets(self):
        self.app.root.after(60000, lambda: None)  # «осиротіла» команда, яку треба прибрати
        self.app._cancel_all_after()  # не має винятка й не ламає наступний destroy()

    def test_root_destroyed_releases_resources(self):
        saved = (self.app._closing, self.app.tray, self.app.server)
        server = MagicMock()
        try:
            self.app._closing = False
            self.app.tray, self.app.server = MagicMock(), server
            with patch("opti.ui.app.w.restore_process"):
                self.app._on_root_destroyed(MagicMock(widget=self.app.root))
            self.assertTrue(self.app._closing)
            server.close.assert_called_once()
            self.assertIsNone(self.app.server)
        finally:
            self.app._closing, self.app.tray, self.app.server = saved

    def test_root_destroyed_ignores_other_widgets(self):
        # <Destroy> приходить і від дочірніх віджетів — тільки головне вікно має щось робити
        saved = self.app._closing
        try:
            self.app._closing = False
            self.app._on_root_destroyed(MagicMock(widget=tk.Frame(self.app.root)))
            self.assertFalse(self.app._closing, "подія чужого віджета не має змінювати стан програми")
        finally:
            self.app._closing = saved

    # ---------------------------------------------------------------- переходи між сторінками

    def _transition_capturing(self, old_key, new_key, then=None):
        """Показати сторінку з анімацією, перехопивши animate(); then виконується під тією ж підміною."""
        captured = {}

        def fake_animate(widget, name, ms, step, done=None, **_kw):
            captured[name] = (widget, step, done)

        self.app.show(old_key)
        old_page = self.app.pages[old_key]
        with patch.object(app_module.w, "ANIMATIONS", True), \
             patch.object(type(old_page), "winfo_ismapped", return_value=True), \
             patch("opti.ui.app.w.animate", side_effect=fake_animate):
            self.app.show(new_key)
            if then:
                then(captured)  # animate('enter') викликається з колбэку завершення виходу
            captured["old"] = old_page
            captured["new"] = self.app.pages[new_key]
        return captured

    def test_stale_exit_step_does_not_move_old_page(self):
        # після швидкого переходу стара анімація не має рухати сторінку, яку вже замінили
        captured = self._transition_capturing("overview", "system")
        self.assertIn("exit", captured)
        old_page = captured["old"]
        self.app._transition_token += 1  # перехід скасовано новим
        with patch.object(type(old_page), "place_configure") as place_configure:
            captured["exit"][1](0.5)
        place_configure.assert_not_called()

    def test_live_exit_step_moves_old_page(self):
        captured = self._transition_capturing("overview", "system")
        with patch.object(type(captured["old"]), "place_configure") as place_configure:
            captured["exit"][1](0.5)
        place_configure.assert_called_once()

    def test_stale_enter_step_does_not_move_new_page(self):
        captured = self._transition_capturing("overview", "system", then=lambda c: c["exit"][2]())
        self.assertIn("enter", captured, "поява нової сторінки теж має бути перехоплена")
        new_page = captured["new"]
        self.app._transition_token += 1
        with patch.object(type(new_page), "place_configure") as place_configure:
            captured["enter"][1](0.5)
        place_configure.assert_not_called()

    def test_stale_enter_done_does_not_snap_page(self):
        captured = self._transition_capturing("overview", "system", then=lambda c: c["exit"][2]())
        new_page = captured["new"]
        self.app._transition_token += 1
        with patch.object(type(new_page), "place_configure") as place_configure:
            captured["enter"][2]()
        place_configure.assert_not_called()

    def test_stale_exit_done_does_not_start_enter(self):
        captured = self._transition_capturing("overview", "system")
        self.app._transition_token += 1
        with patch.object(type(captured["old"]), "place_forget") as place_forget:
            captured["exit"][2]()  # start_enter не має запускатися
        place_forget.assert_not_called()

    def test_transition_hides_old_page_and_shows_new(self):
        self.app.show("overview")
        with patch("opti.ui.app.w.animate"):
            self.app.show("system")
        self.assertIs(self.app.current, "system")

    # ---------------------------------------------------------------- попередній рендеринг сторінок

    def test_prewarm_creates_every_page(self):
        self.app.pages.clear()
        self.app._prewarm_pages()
        for key in app_module.TITLES:
            self.assertIn(key, self.app.pages, f"сторінка {key} має бути створена заздалегідь")

    def test_prewarm_logs_broken_page_and_continues(self):
        # одна сторінка не створюється — решта все одно має бути готова до переходу
        real_class = app_module.page_class
        self.app.pages.clear()

        def flaky(key):
            if key == "system":
                raise RuntimeError("зламана сторінка")
            return real_class(key)

        with patch("opti.ui.app.page_class", side_effect=flaky), patch("opti.ui.app.log") as log_:
            self.app._prewarm_pages()
        self.assertNotIn("system", self.app.pages)
        self.assertIn("overview", self.app.pages, "збій однієї сторінки не має зупиняти інші")
        log_.assert_called()

    def test_prewarm_does_not_rebuild_existing_pages(self):
        self.app.pages.clear()
        self.app._prewarm_pages()
        built = self.app.pages["overview"]
        self.app._prewarm_pages()
        self.assertIs(self.app.pages["overview"], built, "наявну сторінку не перебудовуємо")

    # ---------------------------------------------------------------- закриття

    def test_close_overlays_releases_grab(self):
        # «заморожене» вікно після діалога — це відомий спосіб намертво підвісити Tk
        top = tk.Toplevel(self.app.root)
        self.addCleanup(top.destroy)
        top.grab_set()
        self.app.close_overlays()
        self.assertIsNone(self.app.root.grab_current(), "після закриття діалога захоплення має бути зняте")

    def test_close_overlays_survives_broken_grab(self):
        with patch.object(type(self.app.root), "grab_current", side_effect=tk.TclError("немає grab")):
            self.app.close_overlays()  # не має винятка

    def test_close_overlays_destroys_dialogs(self):
        top = tk.Toplevel(self.app.root)
        self.addCleanup(top.destroy)
        self.app.close_overlays()
        self.assertFalse(top.winfo_exists(), "відкриті діалоги мають закриватися разом із вікном")

    def test_close_overlays_survives_broken_dialog(self):
        top = tk.Toplevel(self.app.root)
        self.addCleanup(top.destroy)
        with patch.object(type(top), "destroy", side_effect=tk.TclError("вже зруйновано")):
            self.app.close_overlays()  # не має винятка

    def _quit_stub(self, **kw):
        """Викликати App.quit() на заглушці: спільний cls.app.root не можна знищувати посеред тестів."""
        stub = MagicMock()
        stub._closing = False
        stub.toaster = None
        stub.game.active = False
        for name, value in kw.items():
            setattr(stub, name, value)
        with patch("opti.ui.app.w.restore_process"):
            App.quit(stub)
        return stub

    def test_quit_releases_everything(self):
        # сервер IPC, трей, ігровий детектор — усе має вимкнутися, інакше процес лишиться живим
        server, tray = MagicMock(), MagicMock()
        stub = self._quit_stub(server=server, tray=tray)
        server.close.assert_called_once()
        stub.stop_tray.assert_called_once()
        self.assertTrue(stub._closing)

    def test_quit_stops_game_priority(self):
        stub = MagicMock()
        stub._closing = False
        stub.toaster = None
        stub.game.active = True  # гра запущена — пріоритети треба повернути
        with patch("opti.ui.app.w.restore_process"):
            App.quit(stub)
        stub.game.stop.assert_called_once()

    def test_quit_clears_visible_toast(self):
        # тост із таймером, який пережив би закриття, у PyInstaller лишає процес живим
        stub = MagicMock()
        stub._closing = False
        stub.game.active = False
        with patch("opti.ui.app.w.restore_process"):
            App.quit(stub)
        stub.toaster.clear.assert_called_once()

    def test_quit_cancels_all_timers_before_destroy(self):
        # таймер, що спрацює після destroy(), у Tcl ламає сам інтерпретатор
        order = []
        stub = MagicMock()
        stub._closing = False
        stub.toaster = None
        stub.game.active = False
        stub._cancel_all_after.side_effect = lambda: order.append("cancel")
        stub.root.destroy.side_effect = lambda: order.append("destroy")
        with patch("opti.ui.app.w.restore_process"):
            App.quit(stub)
        self.assertEqual(order, ["cancel", "destroy"], "спершу таймери, потім вікно")

    def test_quit_survives_double_quit(self):
        # Other Windows або помилка можуть викликати quit двічі — другий виклик не має падати
        stub = MagicMock()
        stub._closing = False
        stub.toaster = None
        stub.game.active = False
        stub.root.destroy.side_effect = tk.TclError("вже зруйновано")
        with patch("opti.ui.app.w.restore_process"):
            App.quit(stub)  # не має винятка
        self.assertTrue(stub._closing)

    def test_apps_loading_failure_stops_spinner(self):
        # winget/Store не відповіли — сторінка не має лишитись «вантажною» назавжди
        page = self._apps_page()
        page.loading = 2
        with patch.object(page, "spinner") as spinner:
            page._loading_failed()
        spinner.stop.assert_called_once()
        self.assertEqual(page.loading, 0)

    def test_apps_set_selection_waits_for_loading(self):
        page = self._apps_page()
        page.app_vars, page.installed_ids = {}, []
        with patch.object(self.app, "toast") as toast:
            page.select_set("games")
        self.assertEqual(toast.call_args[0][1], "info", "користувач має розуміти, що треба зачекати")

    def test_apps_export_saves_list_and_reports_count(self):
        page = self._apps_page()
        page.installed_ids, page.loaded = ["7zip.7zip"], True
        with patch("opti.ui.page_apps.filedialog.asksaveasfilename", return_value=r"D:\список.json"), \
             patch("opti.ui.page_apps.apps.export_list", return_value=3) as export_list:
            page.save_list()
        export_list.assert_called_once()
        self.assertEqual(self.app.__class__, App)
        self.assertIn("3", page.mine_hint.cget("text"), "скільки саме програм збережено — користувач має бачити")

    def test_apps_export_cancelled_saves_nothing(self):
        page = self._apps_page()
        page.installed_ids, page.loaded = ["7zip.7zip"], True
        with patch("opti.ui.page_apps.filedialog.asksaveasfilename", return_value=""), \
             patch("opti.ui.page_apps.apps.export_list") as export_list:
            page.save_list()
        export_list.assert_not_called()

    def test_apps_export_before_load_tells_user_to_wait(self):
        page = self._apps_page()
        page.installed_ids, page.loaded = [], False
        with patch("opti.ui.page_apps.filedialog.asksaveasfilename") as ask, \
             patch.object(self.app, "toast") as toast:
            page.save_list()
        ask.assert_not_called()
        self.assertEqual(toast.call_args[0][1], "info")

    def test_apps_extra_unknown_is_flagged_not_hidden(self):
        # список вбудованих не прочитався — Opti не має писати «чисто»
        page = self._apps_page()
        page._render_extra(None)
        self.assertEqual(page.extra.chip.text, "потребує уваги")

    def test_apps_extra_clean_says_so(self):
        page = self._apps_page()
        page._render_extra([])
        self.assertEqual(page.extra.chip.text, "✓ чисто")

    def test_apps_extra_lists_found_packages(self):
        page = self._apps_page()
        page._render_extra([SimpleNamespace(recommended=False, title="Clipchamp", desc="Відеоредактор"),
                            SimpleNamespace(recommended=True, title="Xbox", desc="Ігрова програма")])
        self.assertEqual(len(page.appx_vars), 2, "знайдені вбудовані програми мають потрапити в список")


if __name__ == "__main__":
    unittest.main()
