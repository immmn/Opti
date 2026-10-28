"""Тести інсталятора Opti (opti_setup): вікно установлення й тихий режим.

Справжній реєстр і файли не торкаються: усі виклики installer підміняються.
"""

import os
import sys
import tkinter as tk
import unittest
from unittest.mock import patch

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

import opti_setup  # noqa: E402
from opti.registry import FakeRegistry  # noqa: E402
from opti.ui import widgets as w  # noqa: E402


def _real_payload():
    """Насправді існуючий файл: main() перевіряє os.path.isfile(payload())."""
    import tempfile
    handle = tempfile.NamedTemporaryFile(suffix=".exe", delete=False)
    handle.close()
    return handle.name


def _safe_destroy(root):
    try:
        if root.winfo_exists():
            root.destroy()
    except tk.TclError:
        pass  # вікно вже знищено самим open_opti()


class SetupWindowTests(unittest.TestCase):
    """Вікно установлення: шлях помилки, успіху й часткової невдачі."""

    @classmethod
    def setUpClass(cls):
        w.apply_theme(w.DARK)

    def _window(self):
        root = tk.Tk()
        root.withdraw()
        self.addCleanup(_safe_destroy, root)
        window = opti_setup.SetupWindow(root, source=r"C:\tmp\Opti.exe")
        window.reg = FakeRegistry()  # справжній реєстр не чіпаємо
        return window

    def _pump(self, root, seconds=4.0, until=None):
        import time
        deadline = time.time() + seconds
        while time.time() < deadline:
            root.update()
            if until is not None and until():
                return
            time.sleep(0.01)

    def test_start_install_reports_success(self):
        window = self._window()
        with patch("opti_setup.installer.install", return_value=(True, "Готово")) as install, \
             patch.object(window, "show_done") as done:
            window.start_install()
            self._pump(window.root, until=lambda: done.called)
        install.assert_called_once()
        self.assertEqual(done.call_args[0][:2], (True, "Готово"))
        self.assertEqual(done.call_args[1]["launch"], window.launch.get())

    def test_start_install_survives_exception(self):
        # зайнятий exe або брак місця не мають лишити вікно на «Встановлюю…» назавжди
        window = self._window()
        with patch("opti_setup.installer.install", side_effect=OSError("файл зайнятий")), \
             patch.object(window, "show_done") as done:
            window.start_install()
            self._pump(window.root, until=lambda: done.called)
        self.assertIsNone(done.call_args[0][0], "помилка має прийти як (None, текст)")

    def test_start_install_partial_failure(self):
        window = self._window()
        with patch("opti_setup.installer.install", return_value=(False, "ярлик не створився")), \
             patch.object(window, "show_done") as done:
            window.start_install()
            self._pump(window.root, until=lambda: done.called)
        self.assertFalse(done.call_args[0][0])

    def test_show_done_variants_render(self):
        window = self._window()
        for ok in (None, False, True):
            with self.subTest(ok=ok):
                window.show_done(ok, "текст", launch=False)
        self.assertTrue(window.body.winfo_children())

    def test_show_done_launches_only_when_installed(self):
        window = self._window()
        with patch.object(window, "open_opti") as opener:
            window.show_done(True, "Готово", launch=True)
            opener.assert_called_once()
        with patch.object(window, "open_opti") as opener:
            window.show_done(None, "помилка", launch=True)
            opener.assert_not_called()

    def test_open_opti_launches_and_closes(self):
        window = self._window()
        with patch("opti_setup.subprocess.Popen") as popen, \
             patch.object(tk.Tk, "destroy") as destroy:
            window.open_opti()
        popen.assert_called_once()
        destroy.assert_called_once()  # після запуску вікно має закритися


class SilentInstallTests(unittest.TestCase):
    """--silent: код повернення має відображавати реальний результат."""

    def test_missing_payload_reports_error(self):
        with patch("opti_setup.payload", return_value=r"C:\немає\Opti.exe"), \
             patch("opti_setup.installer.install") as install, \
             patch("ctypes.windll.user32.MessageBoxW"):
            self.assertEqual(opti_setup.main(["--silent"]), 1)
        install.assert_not_called()

    def test_silent_success_returns_zero(self):
        path = _real_payload()
        self.addCleanup(os.remove, path)
        with patch("opti_setup.payload", return_value=path), \
             patch("opti.installer.install", return_value=(True, "Готово")), \
             patch("opti_setup.Registry", FakeRegistry):
            self.assertEqual(opti_setup.main(["--silent"]), 0)

    def test_silent_failure_returns_one(self):
        path = _real_payload()
        self.addCleanup(os.remove, path)
        with patch("opti_setup.payload", return_value=path), \
             patch("opti.installer.install", return_value=(False, "не вдалося")), \
             patch("opti_setup.Registry", FakeRegistry):
            self.assertEqual(opti_setup.main(["--silent"]), 1)

    def test_silent_unexpected_error_returns_one(self):
        path = _real_payload()
        self.addCleanup(os.remove, path)
        with patch("opti_setup.payload", return_value=path), \
             patch("opti.installer.install", side_effect=OSError("файл зайнятий")), \
             patch("opti_setup.Registry", FakeRegistry):
            self.assertEqual(opti_setup.main(["--silent"]), 1)


if __name__ == "__main__":
    unittest.main()
