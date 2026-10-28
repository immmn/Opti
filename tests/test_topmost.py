"""Автотести функції «Активне вікно поверх усіх». Справжня клавіатура, вікна й система не чіпаються."""

import ctypes
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from opti import topmost as tm  # noqa: E402

WM_HOTKEY, WM_QUIT, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN = 0x0312, 0x0012, 0x0100, 0x0101, 0x0104
VK_T, VK_K = 0x54, 0x4B
HWND = 0x1234


class FakeUser32:
    """Записує виклики й сама тримає стан «поверх усіх»."""

    def __init__(self, hotkey_ok=True, topmost=False, messages=()):
        self.calls = []
        self.hotkey_ok = hotkey_ok
        self.topmost = topmost
        self.messages = list(messages)
        self.foreground = HWND

    def RegisterHotKey(self, hwnd, hotkey_id, mods, vk):
        self.calls.append(("register", mods, vk))
        return 1 if self.hotkey_ok else 0

    def UnregisterHotKey(self, hwnd, hotkey_id):
        self.calls.append(("unregister",))
        return 1

    def GetWindowLongW(self, hwnd, index):
        return tm.WS_EX_TOPMOST if self.topmost else 0

    def SetWindowPos(self, hwnd, insert_after, x, y, cx, cy, flags):
        self.calls.append(("pos", hwnd, insert_after, flags))
        self.topmost = insert_after == tm.HWND_TOPMOST
        return 1

    def GetForegroundWindow(self):
        return self.foreground

    def PostThreadMessageW(self, thread_id, msg, wparam, lparam):
        self.calls.append(("post", thread_id, msg))
        return 1

    def GetMessageW(self, msg, hwnd, wmin, wmax):
        if self.messages:
            message, wparam = self.messages.pop(0)
        else:
            message, wparam = WM_QUIT, 0
        msg.message, msg.wParam = message, wparam
        return 1 if message != WM_QUIT else 0

    def SetWindowsHookExW(self, hook_type, proc, module, thread_id):
        self.calls.append(("hook",))
        return 7

    def UnhookWindowsHookEx(self, hook):
        self.calls.append(("unhook",))
        return 1

    def CallNextHookEx(self, hook, code, wparam, lparam):
        self.calls.append(("next",))
        return 0


class ParseTests(unittest.TestCase):
    def test_default_roundtrip(self):
        parsed = tm.parse_combo("win+ctrl+t")
        self.assertEqual(parsed, (tm.MOD_WIN | tm.MOD_CONTROL, VK_T))
        self.assertEqual(tm.format_combo(*parsed), "Win+Ctrl+T")

    def test_case_and_whitespace(self):
        self.assertEqual(tm.parse_combo("  WIN + Ctrl + T "), (tm.MOD_WIN | tm.MOD_CONTROL, VK_T))
        self.assertEqual(tm.parse_combo("alt+F5"), (tm.MOD_ALT, 0x74))

    def test_digits_and_letters(self):
        self.assertEqual(tm.parse_combo("ctrl+3"), (tm.MOD_CONTROL, 0x33))
        self.assertEqual(tm.parse_combo("shift+a"), (tm.MOD_SHIFT, 0x41))
        self.assertEqual(tm.parse_combo("ctrl+shift+alt+win+0"), (0xF, 0x30))

    def test_bad_combos_return_none(self):
        for bad in ("", "t", "win+t+u", "hyper+t", "ctrl+ё", "++"):
            self.assertIsNone(tm.parse_combo(bad), bad)

    def test_format_unknown_key(self):
        self.assertIsNone(tm.format_combo(tm.MOD_CONTROL, 0x07))  # зарезервований VK
        self.assertIsNone(tm.format_combo(0, VK_T))                 # без модифікатора

    def test_named_keys(self):
        for name in ("space", "insert", "delete", "f12", "up"):
            parsed = tm.parse_combo(f"win+{name}")
            self.assertIsNotNone(parsed, name)
            shown = tm.format_combo(*parsed)
            self.assertIn("F12" if name == "f12" else name.title(), shown)


class AlwaysOnTopTests(unittest.TestCase):
    def _wait_thread(self, aot, timeout=2):
        if aot._thread:
            aot._thread.join(timeout=timeout)

    def test_toggle_sets_and_clears_flag(self):
        lib = FakeUser32()
        aot = tm.AlwaysOnTop(user32=lib)
        ok, state = aot.toggle_foreground()
        self.assertTrue(ok)
        self.assertTrue(state)
        self.assertEqual(lib.calls[-1], ("pos", HWND, tm.HWND_TOPMOST, tm.SWP_FLAGS))
        ok, state = aot.toggle_foreground()
        self.assertTrue(state is False)
        self.assertEqual(lib.calls[-1], ("pos", HWND, tm.HWND_NOTOPMOST, tm.SWP_FLAGS))

    def test_toggle_without_window(self):
        lib = FakeUser32()
        lib.foreground = 0
        aot = tm.AlwaysOnTop(user32=lib)
        self.assertEqual(aot.toggle_foreground(), (False, None))
        self.assertEqual(lib.calls, [])

    def test_is_topmost_reads_style(self):
        self.assertTrue(tm.AlwaysOnTop(user32=FakeUser32(topmost=True)).is_topmost())
        self.assertFalse(tm.AlwaysOnTop(user32=FakeUser32()).is_topmost())

    def test_start_registers_combo(self):
        lib = FakeUser32()
        aot = tm.AlwaysOnTop(user32=lib)
        ok, text = aot.start("win+ctrl+t")
        self.assertTrue(ok)
        self.assertEqual(text, "Win+Ctrl+T")
        self.assertTrue(aot.active)
        self.assertEqual(lib.calls[0], ("register", tm.MOD_WIN | tm.MOD_CONTROL | tm.MOD_NOREPEAT, VK_T))

    def test_stop_unregisters_and_wakes_thread(self):
        lib = FakeUser32()
        aot = tm.AlwaysOnTop(user32=lib)
        aot.start("win+ctrl+t")
        thread_id = aot._thread_id
        aot.stop()
        self.assertFalse(aot.active)
        self.assertIn(("unregister",), lib.calls)
        self.assertIn(("post", thread_id, WM_QUIT), lib.calls)
        self._wait_thread(aot)

    def test_bad_combo_text_rejected(self):
        aot = tm.AlwaysOnTop(user32=FakeUser32())
        ok, text = aot.start("t")
        self.assertFalse(ok)
        self.assertEqual(text, "нерозпізнана комбінація")
        self.assertFalse(aot.active)
        self.assertEqual(aot.user32.calls, [])

    def test_busy_combo_reports_error(self):
        aot = tm.AlwaysOnTop(user32=FakeUser32(hotkey_ok=False))
        ok, text = aot.start("ctrl+alt+k")
        self.assertFalse(ok)
        self.assertIn("комбінація", text)
        self.assertFalse(aot.active)

    def test_hotkey_toggles_window_and_reports_state(self):
        lib, seen = FakeUser32(messages=[(WM_HOTKEY, tm.HOTKEY_ID)]), []
        aot = tm.AlwaysOnTop(on_toggle=seen.append, user32=lib)
        aot.start("win+ctrl+t")
        self._wait_thread(aot)
        self.assertEqual(seen, [True])
        self.assertTrue(lib.topmost)
        aot.stop()

    def test_stop_without_start_is_safe(self):
        aot = tm.AlwaysOnTop(user32=FakeUser32())
        aot.stop()
        self.assertFalse(aot.active)

    def test_restart_registers_new_combo(self):
        lib = FakeUser32()
        aot = tm.AlwaysOnTop(user32=lib)
        aot.start("win+ctrl+t")
        ok, text = aot.restart("alt+shift+p")
        self.assertTrue(ok)
        self.assertEqual(text, "Alt+Shift+P")
        aot.stop()
        regs = [c for c in lib.calls if c[0] == "register"]
        self.assertEqual(regs[-1], ("register", tm.MOD_ALT | tm.MOD_SHIFT | tm.MOD_NOREPEAT, 0x50))
        self._wait_thread(aot)


class ComboListenerTests(unittest.TestCase):
    def test_feed_finds_combo_with_win(self):
        seen = []
        listener = tm.ComboListener(on_combo=lambda mods, vk: seen.append((mods, vk)),
                                    on_bare=lambda r=None: seen.append(("bare", r)))
        listener._feed(WM_KEYDOWN, 0x5B)   # Win
        listener._feed(WM_KEYDOWN, 0x11)   # Ctrl
        listener._feed(WM_KEYDOWN, 0xA2)   # правий Ctrl — той самий модифікатор
        self.assertEqual(listener.mods, {"win", "ctrl"})
        self.assertEqual(seen, [])
        listener._feed(WM_KEYDOWN, VK_K)
        self.assertEqual(seen, [(tm.MOD_WIN | tm.MOD_CONTROL, VK_K)])

    def test_bare_key_without_modifiers(self):
        seen = []
        listener = tm.ComboListener(on_combo=seen.append, on_bare=lambda r=None: seen.append(("bare", r)))
        listener._feed(WM_KEYDOWN, VK_T)
        self.assertEqual(seen, [("bare", None)])

    def test_modifier_release_removes_it(self):
        listener = tm.ComboListener()
        listener._feed(WM_KEYDOWN, 0xA0)   # лівий Shift
        listener._feed(WM_KEYUP, 0xA0)
        self.assertEqual(listener.mods, set())

    def test_key_release_ignored(self):
        seen = []
        listener = tm.ComboListener(on_combo=seen.append)
        listener._feed(WM_KEYDOWN, 0xA2)   # правий Ctrl
        listener._feed(WM_KEYUP, VK_K)     # відпускання звичайної клавіші — не комбінація
        self.assertEqual(seen, [])

    def test_syskey_alt_counted(self):
        seen = []
        listener = tm.ComboListener(on_combo=lambda mods, vk: seen.append(vk))
        listener._feed(WM_SYSKEYDOWN, 0x12)   # Alt через SysKey
        listener._feed(WM_KEYDOWN, VK_T)
        self.assertEqual(seen, [VK_T])

    def test_hook_thread_starts_and_stops(self):
        lib = FakeUser32()
        listener = tm.ComboListener(on_combo=lambda *a: None, user32=lib)
        thread = listener.start()
        thread.join(timeout=2)
        self.assertFalse(thread.is_alive())
        thread_id = listener._thread_id
        listener.stop()
        self.assertIn(("hook",), lib.calls)
        self.assertIn(("unhook",), lib.calls)
        self.assertIn(("post", thread_id, WM_QUIT), lib.calls)

    def test_hook_callback_reads_struct_and_passes_through(self):
        struct = tm.KBDLLHOOKSTRUCT(vkCode=VK_T, scanCode=0, flags=0, time=0, dwExtraInfo=None)
        seen = []
        lib = FakeUser32()
        listener = tm.ComboListener(on_combo=lambda mods, vk: seen.append(vk), user32=lib)
        listener.mods.add("ctrl")
        result = listener._on_hook(0, WM_KEYDOWN, ctypes.addressof(struct))
        self.assertEqual(seen, [VK_T])          # комбінація з модифікатором розпізнана
        self.assertIn(("next",), lib.calls)     # подію пропустили далі
        self.assertEqual(result, 0)


class ErrorPathTests(unittest.TestCase):
    """Гілки, де WinAPI відмовляє: вони не мають ламати програму, а лише повертати причину."""

    class RaisingUser32(FakeUser32):
        """Піднімає виняток у методі, який треба зламати (ім'я — у self.broken)."""

        def __init__(self, broken, **kw):
            super().__init__(**kw)
            self.broken = broken

        def __getattribute__(self, name):
            if name == object.__getattribute__(self, "broken"):  # без object.__getattribute__ была б рекурсія
                raise OSError("доступ заборонено")
            return object.__getattribute__(self, name)

    # ------------------------------------------------------------------ вікна

    def test_no_foreground_window_is_refused(self):
        lib = FakeUser32()
        aot = tm.AlwaysOnTop(user32=lib, foreground=lambda: 0)
        self.assertEqual(aot.toggle_foreground(), (False, None))

    def test_setwindowpos_failure_is_reported(self):
        lib = FakeUser32()
        lib.SetWindowPos = lambda *a: 0  # вікно захищене
        aot = tm.AlwaysOnTop(user32=lib, foreground=lambda: HWND)
        self.assertEqual(aot.toggle_foreground(), (False, None))

    def test_toggle_twice_returns_to_normal(self):
        lib = FakeUser32()
        aot = tm.AlwaysOnTop(user32=lib, foreground=lambda: HWND)
        self.assertEqual(aot.toggle_foreground(), (True, True))
        self.assertEqual(aot.toggle_foreground(), (True, False))

    # ------------------------------------------------------------------ реєстрація

    def test_register_exception_reports_system_refused(self):
        aot = tm.AlwaysOnTop(user32=self.RaisingUser32("RegisterHotKey"))
        ok, text = aot.start(tm.DEFAULT_COMBO)
        self.assertFalse(ok)
        self.assertEqual(text, "система відмовила")
        self.assertIsNone(aot.combo)
        self.assertFalse(aot.active)

    def test_busy_combo_keeps_previous_disabled(self):
        # не вдалося зареєструвати нову -> стара вже знята, тож стан має бути «вимкнено»
        lib = FakeUser32(hotkey_ok=True)
        aot = tm.AlwaysOnTop(user32=lib, foreground=lambda: HWND)
        self.assertTrue(aot.start(tm.DEFAULT_COMBO)[0])
        aot.stop()
        lib.hotkey_ok = False
        aot.user32 = self.RaisingUser32("RegisterHotKey")
        self.assertFalse(aot.start(tm.DEFAULT_COMBO)[0])
        self.assertFalse(aot.active)

    def test_getmessage_error_ends_thread_quietly(self):
        lib = FakeUser32()

        def boom(msg, hwnd, a, b):
            return -1  # помилка циклу повідомлень

        lib.GetMessageW = boom
        aot = tm.AlwaysOnTop(user32=lib, foreground=lambda: HWND)
        self.assertTrue(aot.start(tm.DEFAULT_COMBO)[0])
        aot.stop()

    def test_getmessage_exception_is_logged_not_raised(self):
        lib = FakeUser32()

        def boom(msg, hwnd, a, b):
            raise OSError("цикл здох")

        lib.GetMessageW = boom
        aot = tm.AlwaysOnTop(user32=lib, foreground=lambda: HWND)
        self.assertTrue(aot.start(tm.DEFAULT_COMBO)[0])
        aot.stop()

    def test_hotkey_without_callback_does_not_crash(self):
        aot = tm.AlwaysOnTop(on_toggle=None, user32=FakeUser32(), foreground=lambda: HWND)
        aot._on_hotkey()

    def test_protected_window_passes_none_state(self):
        lib = FakeUser32()
        lib.SetWindowPos = lambda *a: 0
        seen = []
        aot = tm.AlwaysOnTop(on_toggle=seen.append, user32=lib, foreground=lambda: HWND)
        aot._on_hotkey()
        self.assertEqual(seen, [None], "інтерфейс має знати, що стан невідомий")

    def test_unregister_exception_is_logged_not_raised(self):
        aot = tm.AlwaysOnTop(user32=FakeUser32(), foreground=lambda: HWND)
        self.assertTrue(aot.start(tm.DEFAULT_COMBO)[0])
        aot.user32 = self.RaisingUser32("UnregisterHotKey")
        aot.stop()  # не має винятка
        self.assertFalse(aot.active)

    def test_format_combo_unknown_key(self):
        self.assertIsNone(tm.format_combo(tm.MOD_WIN, 0x9999))
        self.assertIsNone(tm.format_combo(0, 0x54))

    # ------------------------------------------------------------------ хук клавіатури

    def test_hook_install_failure_reports_reason(self):
        seen = []
        lib = self.RaisingUser32("SetWindowsHookExW")
        listener = tm.ComboListener(on_bare=seen.append, user32=lib)
        listener.start()
        listener._thread.join(timeout=2)
        self.assertEqual(seen, ["no_hook"], "діалог має знати, чому хук не встав")

    def test_hook_message_loop_ends_on_quit(self):
        listener = tm.ComboListener(on_bare=lambda *a: None, user32=FakeUser32())
        listener.start()
        listener.stop()
        self.assertFalse(listener._thread)

    def test_hook_loop_exception_is_logged_not_raised(self):
        lib = FakeUser32()

        def boom(msg, hwnd, a, b):
            raise OSError("хук здох")

        lib.GetMessageW = boom
        listener = tm.ComboListener(on_bare=lambda *a: None, user32=lib)
        listener.start()
        listener._thread.join(timeout=2)

    def test_negative_hook_code_passes_through_without_feed(self):
        seen = []
        lib = FakeUser32()
        listener = tm.ComboListener(on_bare=lambda: seen.append("bare"), user32=lib)
        listener._on_hook(-1, WM_KEYDOWN, self._struct_ptr(0x54))
        self.assertEqual(seen, [], "ncode < 0 — подія не для нас, але ланцюг має піти далі")
        self.assertIn(("next",), lib.calls)

    def test_hook_ignored_while_cancelled(self):
        seen = []
        lib = FakeUser32()
        listener = tm.ComboListener(on_bare=lambda: seen.append("bare"), user32=lib)
        listener.cancelled.set()
        listener._on_hook(0, WM_KEYDOWN, self._struct_ptr(0x54))
        self.assertEqual(seen, [], "після зупинки хук не має реагувати")

    def test_unhook_exception_is_logged_not_raised(self):
        listener = tm.ComboListener(on_bare=lambda *a: None, user32=FakeUser32())
        listener.start()
        listener.user32 = self.RaisingUser32("UnhookWindowsHookEx")
        listener.stop()  # не має винятка
        self.assertIsNone(listener._hook)

    def test_stop_without_hook_is_safe(self):
        tm.ComboListener(on_bare=lambda *a: None, user32=FakeUser32()).stop()

    @staticmethod
    def _struct_ptr(vk):
        data = tm.KBDLLHOOKSTRUCT()
        data.vkCode = vk
        return ctypes.byref(data)


if __name__ == "__main__":
    unittest.main()
