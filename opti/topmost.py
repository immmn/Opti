"""«Активне вікно поверх усіх»: глобальна комбінація клавіш.

Combo is registered via the Windows API (RegisterHotKey), so it works in any program — even when
Opti is hidden to the tray. A background thread runs a message loop; Windows sends WM_HOTKEY to it,
and the foreground window's WS_EX_TOPMOST flag gets toggled. Press again — back to normal.

Everything is separated from tkinter: the WinAPI library and the functions that touch windows can be
replaced with fakes in tests.
"""

import ctypes
import threading
from ctypes import wintypes

from .common import log

MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN = 0x0001, 0x0002, 0x0004, 0x0008
MOD_NOREPEAT = 0x4000  # комбінація не залипає при утриманні
HOTKEY_ID = 0xB175  # унікальний номер для RegisterHotKey/UnregisterHotKey
WM_HOTKEY, WM_QUIT = 0x0312, 0x0012
WH_KEYBOARD_LL = 13
WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP = 0x0100, 0x0101, 0x0104, 0x0105

GWL_EXSTYLE = -20
WS_EX_TOPMOST = 0x00000008
HWND_TOPMOST, HWND_NOTOPMOST = -1, -2
SWP_NOSIZE, SWP_NOMOVE, SWP_NOACTIVATE = 0x0001, 0x0002, 0x0010
SWP_FLAGS = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE

DEFAULT_COMBO = "win+ctrl+t"

# клавіша для комбінації в читабельному вигляді → virtual-key code
KEYS = {}
KEYS.update({chr(0x30 + i): 0x30 + i for i in range(10)})       # 0…9
KEYS.update({chr(0x61 + i): 0x41 + i for i in range(26)})        # a…z (VK — великі літери)
KEYS.update({f"f{i}": 0x6F + i for i in range(1, 25)})          # F1…F24
KEYS.update({"space": 0x20, "pgup": 0x21, "pgdn": 0x22, "end": 0x23, "home": 0x24,
             "left": 0x25, "up": 0x26, "right": 0x27, "down": 0x28, "insert": 0x2D, "delete": 0x2E})
VK_NAMES = {v: k.upper() for k, v in KEYS.items()}
VK_NAMES.update({0x20: "Space", 0x21: "PgUp", 0x22: "PgDn", 0x23: "End", 0x24: "Home",
                 0x25: "Left", 0x26: "Up", 0x27: "Right", 0x28: "Down", 0x2D: "Insert", 0x2E: "Delete"})
MOD_NAMES = {"ctrl": MOD_CONTROL, "alt": MOD_ALT, "shift": MOD_SHIFT, "win": MOD_WIN}
MOD_TITLES = [(MOD_WIN, "Win"), (MOD_CONTROL, "Ctrl"), (MOD_ALT, "Alt"), (MOD_SHIFT, "Shift")]

# клавіші-модифікатори для перехоплення (включно з лівими/правими варіантами)
MOD_VK_NAMES = {0xA0: "shift", 0xA1: "shift", 0x10: "shift",
                0xA2: "ctrl", 0xA3: "ctrl", 0x11: "ctrl",
                0xA4: "alt", 0xA5: "alt", 0x12: "alt",
                0x5B: "win", 0x5C: "win"}


def parse_combo(combo):
    """"win+ctrl+t" → (MOD_WIN|MOD_CONTROL, 0x54). None — якщо комбінація нерозпізнана."""
    parts = [p.strip().lower() for p in str(combo).split("+") if p.strip()]
    if len(parts) < 2:
        return None
    mods, key = 0, parts[-1]
    for part in parts[:-1]:
        bit = MOD_NAMES.get(part)
        if not bit:  # невідомий модифікатор: опечатка або зайва частина
            return None
        mods |= bit
    vk = KEYS.get(key)
    return (mods, vk) if mods and vk else None


def format_combo(mods, vk):
    """(MOD_WIN|MOD_CONTROL, 0x54) → «Win+Ctrl+T». None — якщо не розпізнано жодної частини."""
    name = VK_NAMES.get(vk)
    parts = [title for bit, title in MOD_TITLES if mods & bit]
    if not name or not parts:
        return None
    return "+".join([*parts, name])


class KBDLLHOOKSTRUCT(ctypes.Structure):
    _fields_ = [("vkCode", wintypes.DWORD), ("scanCode", wintypes.DWORD), ("flags", wintypes.DWORD),
                ("time", wintypes.DWORD), ("dwExtraInfo", ctypes.c_void_p)]


HOOKPROC = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_int, wintypes.WPARAM, ctypes.c_void_p)


def _bind_lib(lib):
    """І типи аргументів WinAPI — щоб вказівники не обрізалися на 64 бітах."""
    try:
        lib.GetWindowLongW.argtypes = [wintypes.HWND, ctypes.c_int]
        lib.GetWindowLongW.restype = wintypes.LONG
        lib.SetWindowPos.argtypes = [wintypes.HWND, wintypes.HWND, ctypes.c_int, ctypes.c_int,
                                     ctypes.c_int, ctypes.c_int, ctypes.c_uint]
        lib.SetWindowPos.restype = wintypes.BOOL
        lib.GetForegroundWindow.restype = wintypes.HWND
        lib.RegisterHotKey.argtypes = [wintypes.HWND, ctypes.c_int, ctypes.c_uint, wintypes.UINT]
        lib.UnregisterHotKey.argtypes = [wintypes.HWND, ctypes.c_int]
        lib.GetMessageW.argtypes = [ctypes.POINTER(wintypes.MSG), wintypes.HWND, wintypes.UINT, wintypes.UINT]
        lib.PostThreadMessageW.argtypes = [wintypes.DWORD, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
        lib.SetWindowsHookExW.argtypes = [ctypes.c_int, HOOKPROC, wintypes.HINSTANCE, wintypes.DWORD]
        lib.CallNextHookEx.argtypes = [wintypes.HANDLE, ctypes.c_int, wintypes.WPARAM, wintypes.LPARAM]
        lib.UnhookWindowsHookEx.argtypes = [wintypes.HANDLE]
    except (AttributeError, TypeError):  # фейк у тестах
        pass
    return lib


class AlwaysOnTop:
    """Re-registers the combo in a background thread and toggles «on top» for the active window.

    on_toggle(state) is called from the hotkey thread after each switch — the interface should
    redirect it to the main thread itself (for example, through app.post).
    """

    def __init__(self, on_toggle=None, user32=None, foreground=None):
        self.on_toggle = on_toggle
        self.user32 = _bind_lib(user32 if user32 is not None else ctypes.windll.user32)
        self._foreground = foreground or self.user32.GetForegroundWindow
        self.combo = None
        self.active = False
        self._thread = None
        self._thread_id = None
        self._ready = None
        self._result = {}

    # ------------------------------------------------------------------ вікна

    def is_topmost(self, hwnd=None):
        hwnd = hwnd if hwnd is not None else self._foreground()
        return bool(self.user32.GetWindowLongW(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST)

    def toggle_foreground(self, hwnd=None):
        """(ok, state) state — True якщо вікно стало «поверх усіх»."""
        hwnd = hwnd if hwnd is not None else self._foreground()
        if not hwnd:
            return False, None
        topmost = self.is_topmost(hwnd)
        ok = self.user32.SetWindowPos(hwnd, HWND_NOTOPMOST if topmost else HWND_TOPMOST,
                                      0, 0, 0, 0, SWP_FLAGS)
        if not ok:
            return False, None
        return True, not topmost

    # ------------------------------------------------------------------ комбінація

    def start(self, combo=DEFAULT_COMBO):
        """(ok, text): text — робоча комбінація або причина відмови."""
        self.stop()  # подвійне вмикання без зупинки: інакше WM_HOTKEY отримають обидва потоки
        parsed = parse_combo(combo)
        if not parsed:
            return False, "нерозпізнана комбінація"
        mods, vk = parsed
        text = format_combo(mods, vk)
        self._ready = threading.Event()
        self._result = {}
        self._thread = threading.Thread(target=self._run, args=(mods, vk), daemon=True,
                                        name="opti-hotkey")
        self._thread.start()
        self._ready.wait(timeout=5)
        if not self._result.get("ok"):
            self.combo = None  # колишня вже знята, нова не зареєстрована
            self.active = False
            return False, self._result.get("error") or "не вдалося перехопити комбінацію"
        self.combo = text
        self.active = True
        return True, self.combo

    def _run(self, mods, vk):
        self._thread_id = threading.get_ident()
        try:
            ok = bool(self.user32.RegisterHotKey(None, HOTKEY_ID, mods | MOD_NOREPEAT, vk))
            error = None if ok else "комбінація зайнята іншою програмою"
        except Exception as e:  # noqa: BLE001 — різні WinAPI помилки не мають валити програму
            log(f"«Поверх усіх»: не вдалося зареєструвати комбінацію: {e}")
            ok, error = False, "система відмовила"
        self._result = {"ok": ok, "error": error}
        self._ready.set()
        if not ok:
            return
        msg = wintypes.MSG()
        try:
            while True:
                r = self.user32.GetMessageW(msg, None, 0, 0)
                if r == 0 or r == -1:  # WM_QUIT або помилка — цикл закінчено
                    return
                if msg.message == WM_HOTKEY and msg.wParam == HOTKEY_ID:
                    self._on_hotkey()
        except Exception as e:  # noqa: BLE001
            log(f"«Поверх усіх»: цикл клавіші завершився помилкою: {e}")

    def _on_hotkey(self):
        ok, state = self.toggle_foreground()
        if self.on_toggle:
            # state=None — вікно не піддається (підвищені права, захищене вікно)
            self.on_toggle(state)
        if ok:
            log(f"«Поверх усіх»: вікно {'поверх усіх' if state else 'у звичайний режим'}")
        else:
            log("«Поверх усіх»: не вдалося змінити вікно — ймовірно, воно захищене")

    def stop(self):
        if not self.active:
            return
        self.active = False
        try:
            self.user32.UnregisterHotKey(None, HOTKEY_ID)
        except Exception as e:  # noqa: BLE001
            log(f"«Поверх усіх»: не вдалося зняти комбінацію: {e}")
        if self._thread_id is not None:
            # WM_QUIT виводить потік із GetMessageW — інакше він висів би до закриття Opti
            self.user32.PostThreadMessageW(self._thread_id, WM_QUIT, 0, 0)
        if self._thread is not None:
            self._thread.join(timeout=1.0)
            self._thread = None
        self._thread_id = None

    def restart(self, combo):
        """Міняє комбінацію: знімає стару, реєструє нову. Нова зайнята → функція вимкнена."""
        self.stop()
        return self.start(combo)


class ComboListener:
    """Caught of the pressed combination (including Win key) — for the «Change combo» dialog.

    Ordinary keyboard events are unreliable here (they get lost), so we use a low-level
    WH_KEYBOARD_LL hook in a background thread — it sees all keys and all programs.

    on_combo(mods, vk) — a combination has been caught; on_bare() — a bare key pressed without modifiers.
    Everything happens in the hook thread; interface — through app.post.
    """

    def __init__(self, on_combo=None, on_bare=None, user32=None):
        self.on_combo = on_combo
        self.on_bare = on_bare
        self.user32 = _bind_lib(user32 if user32 is not None else ctypes.windll.user32)
        self.cancelled = threading.Event()
        self.mods = set()  # назви затиснутих зараз модифікаторів
        self._hook = None
        self._thread = None
        self._thread_id = None
        self._proc = None  # посилання на колбек: без нього його збере GC

    def start(self):
        self.cancelled.clear()
        self._thread = threading.Thread(target=self._run, daemon=True, name="opti-hook")
        self._thread.start()
        return self._thread

    def _run(self):
        self._thread_id = threading.get_ident()
        self._proc = HOOKPROC(self._on_hook)  # посилання тримаємо: без нього його збере GC
        try:
            self._hook = self.user32.SetWindowsHookExW(WH_KEYBOARD_LL, self._proc, None, 0)
        except Exception as e:  # noqa: BLE001
            log(f"«Поверх усіх»: не вдалося поставити хук клавіатури: {e}")
            self._on_reject("no_hook")
            return
        msg = wintypes.MSG()
        try:
            while not self.cancelled.is_set():
                r = self.user32.GetMessageW(msg, None, 0, 0)
                if r == 0 or r == -1:
                    return
        except Exception as e:  # noqa: BLE001
            log(f"«Поверх усіх»: цикл хука завершився помилкою: {e}")

    def _on_hook(self, ncode, wparam, lparam):
        """Викликається з кожним натисканням клавіші в системі; нічого не блокує."""
        if ncode >= 0 and not self.cancelled.is_set():
            vk = ctypes.cast(lparam, ctypes.POINTER(KBDLLHOOKSTRUCT))[0].vkCode
            self._feed(wparam, vk)
        return self.user32.CallNextHookEx(self._hook, ncode, wparam, lparam)

    def _feed(self, msg, vk):
        """Обробляє натискання (без потоків і WinAPI — так це тестується)."""
        if vk in MOD_VK_NAMES:
            name = MOD_VK_NAMES[vk]
            if msg in (WM_KEYDOWN, WM_SYSKEYDOWN):
                self.mods.add(name)
            else:
                self.mods.discard(name)
            return
        if msg not in (WM_KEYDOWN, WM_SYSKEYDOWN):
            return
        if not self.mods:
            if self.on_bare:
                self.on_bare()
            return
        mods = 0
        for name in self.mods:
            mods |= MOD_NAMES[name]
        self.stop()
        if self.on_combo:
            self.on_combo(mods, vk)

    def _on_reject(self, reason):
        if self.on_bare:
            self.on_bare(reason)

    def stop(self):
        self.cancelled.set()
        if self._thread_id is not None:
            self.user32.PostThreadMessageW(self._thread_id, WM_QUIT, 0, 0)
        if self._thread is not None and self._thread is not threading.current_thread():
            self._thread.join(timeout=1.0)
            self._thread = None
        self._thread_id = None
        if self._hook is not None:
            try:
                self.user32.UnhookWindowsHookEx(self._hook)
            except Exception as e:  # noqa: BLE001
                log(f"«Поверх усіх»: не вдалося зняти хук клавіатури: {e}")
            self._hook = None
