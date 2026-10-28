"""Тести сервісів інтерфейсу: захист від другого екземпляра, трей, командна палітра, майстер."""

import os
import socket
import time
import tkinter as tk
import unittest
from unittest.mock import MagicMock, patch

from PIL import Image

from opti.ui import instance, palette, tray, widgets as w, wizard


class InstanceTests(unittest.TestCase):
    def test_activate_when_no_server(self):
        # With an unused port
        with patch("opti.ui.instance.PORT", 49111):
            self.assertFalse(instance.activate_existing())

    def test_server_and_client_communication(self):
        test_port = 49112
        show_called = []
        uninstall_called = []

        with patch("opti.ui.instance.PORT", test_port):
            srv = instance.Server(lambda: show_called.append(True), lambda: uninstall_called.append(True))
            try:
                # Give server thread a moment to bind and listen
                time.sleep(0.05)
                # Send show message
                self.assertTrue(instance.activate_existing(instance.MESSAGE))
                time.sleep(0.05)
                self.assertEqual(len(show_called), 1)

                # Send uninstall message
                self.assertTrue(instance.activate_existing(instance.UNINSTALL))
                time.sleep(0.05)
                self.assertEqual(len(uninstall_called), 1)
            finally:
                srv.close()


class TrayTests(unittest.TestCase):
    def test_tray_image_generation(self):
        img_idle = tray.tray_image(0, w.GRAD["brand"])
        self.assertIsInstance(img_idle, Image.Image)
        self.assertEqual(img_idle.size, (64, 64))

        img_busy = tray.tray_image(75, w.GRAD["brand"])
        self.assertIsInstance(img_busy, Image.Image)

    @patch("pystray.Icon")
    @patch("threading.Thread")
    def test_tray_lifecycle(self, mock_thread, mock_icon_cls):
        mock_icon = MagicMock()
        mock_icon_cls.return_value = mock_icon
        mock_app = MagicMock()

        t = tray.Tray(mock_app)
        self.assertIsNotNone(t.icon)

        # Update stats
        t.update(45.0, 55.0)
        self.assertIn("45%", t.icon.title)
        self.assertIn("55%", t.icon.title)

        # Force refresh
        t.refresh_icon(cpu=90)
        self.assertTrue(mock_icon_cls.called)

        # Clean action
        t._clean()
        self.assertTrue(mock_app.bg.called)

        # GPU restart action
        with patch("opti.gpu.quick_restart") as mock_gpu:
            t._gpu()
            self.assertTrue(mock_gpu.called)
            self.assertTrue(mock_app.notify.called)

        # Notification & stop
        t.notify("Test Alert")
        mock_icon.notify.assert_called_with("Test Alert", "Opti")

        t.stop()
        mock_icon.stop.assert_called_once()


class PaletteTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.root = tk.Tk()
        cls.root.withdraw()
        w.apply_theme(w.DARK)

    @classmethod
    def tearDownClass(cls):
        cls.root.destroy()

    def test_commands_list(self):
        mock_app = MagicMock()
        mock_app.root = self.root
        cmds = palette.commands(mock_app)
        self.assertGreater(len(cmds), 10)
        # Check command structure
        for title, hint, icon, grad, action, kw in cmds:
            self.assertTrue(title)
            self.assertTrue(callable(action))

    def test_palette_navigation_and_search(self):
        mock_app = MagicMock()
        mock_app.root = self.root
        mock_app.pages = {"disk": MagicMock(), "network": MagicMock(), "settings": MagicMock()}
        mock_app.settings = {}

        p = palette.CommandPalette(mock_app)
        try:
            # Check initial population
            self.assertGreater(len(p.visible), 0)

            # Search query
            p.query.set("очищення")
            self.assertGreater(len(p.visible), 0)
            self.assertIn("очищення", (p.visible[0][0] + " " + p.visible[0][5]).lower())

            # Navigation
            initial_sel = p.selected
            p._move(1)
            self.assertEqual(p.selected, (initial_sel + 1) % len(p.visible))
            p._move(-1)
            self.assertEqual(p.selected, initial_sel)

            # Query without results
            p.query.set("xyznonexistentterm123")
            self.assertEqual(len(p.visible), 0)

            # Empty query restores items
            p.query.set("")
            self.assertGreater(len(p.visible), 0)

            # Run selected action
            called_actions = []
            p.visible = [("Test", "hint", "bolt", "brand", lambda: called_actions.append(True), "")]
            p._run(0)
            time.sleep(0.07)
            self.root.update()
            self.assertEqual(len(called_actions), 1)
        finally:
            p.close()

    def test_palette_helper_actions(self):
        mock_app = MagicMock()
        mock_app.pages = {"disk": MagicMock(), "network": MagicMock(), "settings": MagicMock()}
        mock_app.settings = {}

        palette._open_disk(mock_app, "dups")
        mock_app.show.assert_called_with("disk")
        mock_app.pages["disk"].select_tab.assert_called_with("dups")

        palette._open_network(mock_app)
        mock_app.show.assert_called_with("network")
        mock_app.pages["network"].run_dns_test.assert_called_once()

        palette._report(mock_app)
        mock_app.show.assert_called_with("settings")
        mock_app.pages["settings"].make_report.assert_called_once()

        palette._theme(mock_app, "light")
        self.assertEqual(mock_app.settings["theme"], "light")
        mock_app.apply_appearance.assert_called_once()


class WizardTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.root = tk.Tk()
        cls.root.withdraw()
        w.apply_theme(w.DARK)

    @classmethod
    def tearDownClass(cls):
        cls.root.destroy()

    def test_wizard_navigation_and_steps(self):
        mock_app = MagicMock()
        mock_app.root = self.root
        mock_app.pages = {}
        mock_app.admin = True
        mock_app.ctx = MagicMock()
        mock_app.history = MagicMock()

        wiz = wizard.QuickOptimize(mock_app)
        try:
            # Step analyze
            wiz.status.configure(text="Тест")
            wiz._progress("Сканування", 50)
            self.root.update()

            # Step plan
            cat = MagicMock(key="temp", default=True)
            cat.name = "Тимчасові файли"
            tweak = MagicMock(id="power")
            tweak.name = "Схема живлення"
            wiz.step_plan(([ (cat, 1024 * 1024) ], [tweak]))
            self.root.update()
            self.assertTrue(wiz.do_clean.get())
            self.assertTrue(wiz.do_tweaks.get())

            # Step run when deselected -> closes
            wiz.do_clean.set(False)
            wiz.do_tweaks.set(False)
            wiz.step_run()
            self.root.update()

            # Fresh wizard for step_done
            wiz2 = wizard.QuickOptimize(mock_app)
            try:
                failed_tweak = MagicMock()
                failed_tweak.name = "Твік з помилкою"
                wiz2.cats = [cat]
                wiz2.tweaks = [tweak]
                wiz2.step_done((1024 * 1024, [(tweak, True, None), (failed_tweak, True, "Помилка")]))
                self.root.update()
            finally:
                wiz2.close()
        finally:
            wiz.close()


if __name__ == "__main__":
    unittest.main()
