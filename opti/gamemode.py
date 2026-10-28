"""Безпечний ігровий режим.

Коли запускається гра: їй підвищується пріоритет, фоновим програмам (браузери, хмарні диски, лаунчери) —
знижується, вмикається схема «Висока продуктивність». Коли гра закривається — усе повертається.
Нічого не закривається і не видаляється; Discord та інші голосові програми не чіпаються.
"""

import os
import re

import psutil

from .common import log, run

# частини шляху, за якими впізнаємо встановлені ігри
GAME_DIRS = ["\\steamapps\\common\\", "\\epic games\\", "\\riot games\\", "\\xboxgames\\", "\\gog games\\",
             "\\gog galaxy\\games\\", "\\ea games\\", "\\ubisoft game launcher\\games\\", "\\battle.net\\games\\",
             "\\games\\"]
# допоміжні програми поруч з іграми, які самі не є грою
NOT_GAME = ["launcher", "client", "crash", "helper", "update", "setup", "install", "anticheat", "easyanticheat",
            "battleye", "redist", "vc_redist", "dxsetup", "uninst", "unins000", "webhelper", "overlay", "report",
            "bootstrap", "service",
            "wallpaper", "lossless", "vrserver", "vrmonitor", "vrcompositor", "soundpad"]  # працюють постійно, не ігри
# фонові програми, яким на час гри знижуємо пріоритет (не закриваємо!)
BACKGROUND = ["chrome.exe", "msedge.exe", "firefox.exe", "opera.exe", "brave.exe", "vivaldi.exe", "onedrive.exe",
              "googledrivefs.exe", "dropbox.exe", "steamwebhelper.exe", "epicgameslauncher.exe",
              "epicwebhelper.exe", "battle.net.exe", "eadesktop.exe", "ms-teams.exe", "teams.exe",
              "searchindexer.exe", "msedgewebview2.exe"]
HIGH = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c"
GUID_RE = re.compile(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}", re.I)
BACKUP_KEY = "_gamemode_power_plan"


def is_game(exe, extra_names=()):
    """Чи схожий виконуваний файл на гру."""
    if not exe:
        return False
    low = exe.lower()
    name = os.path.basename(low)
    if name in extra_names:
        return True
    if not low.endswith(".exe") or any(word in name for word in NOT_GAME):
        return False
    return any(part in low for part in GAME_DIRS)


class GameMode:
    def __init__(self, backup, runner=run, process_iter=psutil.process_iter, process_cls=psutil.Process):
        self.backup = backup
        self.run = runner
        self.process_iter = process_iter
        self.process_cls = process_cls
        self.active = None       # (pid, назва гри)
        self.changed = {}        # pid -> початковий пріоритет
        self.options = {"power": True, "priority": True, "background": True}
        self.extra_games = set()

    # ---------------------------------------------------------------- схема живлення

    def _active_plan(self):
        _, out = self.run(["powercfg", "/getactivescheme"])
        m = GUID_RE.search(out)
        return m.group(0).lower() if m else None

    def _set_plan(self, guid):
        code, _ = self.run(["powercfg", "/setactive", guid])
        return code == 0

    def _high_plan(self):
        _, listing = self.run(["powercfg", "/list"])
        listing = listing.lower()
        if HIGH in listing:
            return HIGH
        created = self.backup.get("_created_power_plans", [])  # копія, яку створив PowerPlanTweak
        return next((g for g in created if g in listing), None)

    # ---------------------------------------------------------------- цикл

    def tick(self):
        """Викликати раз на кілька секунд. Повертає ("start"|"stop", назва гри) або None."""
        if self.active:
            pid = self.active[0]
            alive = False
            try:
                proc = self.process_cls(pid)
                alive = proc.is_running() if hasattr(proc, "is_running") else True
            except (psutil.NoSuchProcess, psutil.AccessDenied):
                alive = False
            if not alive:
                name = self.active[1]
                self.stop()
                return "stop", name
            return None
        procs = []
        for p in self.process_iter(["pid", "name", "exe"]):
            procs.append(p)
        for p in procs:
            if is_game(p.info.get("exe"), self.extra_games):
                self.start(p, procs)
                return "start", self.active[1]
        return None

    def _renice(self, proc, priority):
        try:
            original = proc.nice()
            if original != priority:
                proc.nice(priority)
                self.changed[proc.pid] = (proc, original, proc.create_time())
        except (psutil.Error, OSError):
            pass  # процес завершився або належить адміністратору — пропускаємо

    def start(self, game, procs):
        name = os.path.splitext(game.info.get("name") or "гра")[0]
        self.active = (game.info["pid"], name)
        self.changed = {}
        if self.options["priority"]:
            self._renice(game, psutil.ABOVE_NORMAL_PRIORITY_CLASS)
        if self.options["background"]:
            for p in procs:
                if (p.info.get("name") or "").lower() in BACKGROUND:
                    self._renice(p, psutil.BELOW_NORMAL_PRIORITY_CLASS)
        if self.options["power"]:
            current, high = self._active_plan(), self._high_plan()
            if current and high and current != high and self._set_plan(high):
                self.backup.set(BACKUP_KEY, current)  # якщо Opti закриють посеред гри — відновимо при запуску
        log(f"Ігровий режим увімкнено: {name} (змінено пріоритет {len(self.changed)} процесів)")

    def stop(self):
        self.restore_priority()
        self.restore_power()
        if self.active:
            log(f"Ігровий режим вимкнено: {self.active[1]}")
        self.active = None

    def restore_priority(self):
        """Повертаємо пріоритети. Порівнюємо create_time: під цим PID міг уже з'явитися інший процес."""
        for proc, original, stamp in self.changed.values():
            try:
                if abs(proc.create_time() - stamp) > 0.01:
                    continue  # це вже інший процес — не чіпаємо
                proc.nice(original)
            except (psutil.Error, OSError):
                pass  # процес завершився — його пріоритет зник разом із ним
        self.changed = {}

    def restore_power(self):
        previous = self.backup.get(BACKUP_KEY)
        if not previous:
            return
        if self._set_plan(previous):
            self.backup.remove(BACKUP_KEY)
        else:
            # не вдалося повернути — бекап лишаємо, щоб наступний запуск Opti спробував ще раз
            log("Ігровий режим: не вдалося повернути попередню схему живлення")
