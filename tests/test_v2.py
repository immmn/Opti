"""Автотести логіки версії 2.0. Реєстр — фейковий, файли — у тимчасових теках."""

import os
import sys
import tempfile
import time
import unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from opti import diskscan, gamemode, monitor, network, processes, schtasks, score, tweaks  # noqa: E402
from opti.backup import MemoryBackup  # noqa: E402
from opti.history import History  # noqa: E402
from opti.registry import FakeRegistry  # noqa: E402
from opti.settings import DEFAULTS, Settings  # noqa: E402

tweaks.log = lambda message: None


def ctx(reg=None, admin=True):
    return tweaks.Context(reg or FakeRegistry(), MemoryBackup(), lambda *a, **k: (0, ""), admin=admin, battery=False,
                          hardware=None)


class SettingsHistoryTests(unittest.TestCase):
    def test_settings_roundtrip_and_unknown_keys_ignored(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "s.json")
            s = Settings(path)
            self.assertEqual(s["theme"], DEFAULTS["theme"])
            s["theme"] = "light"
            again = Settings(path)
            self.assertEqual(again["theme"], "light")
            with open(path, "w", encoding="utf-8") as f:
                f.write('{"theme": "dark", "evil": 1}')
            self.assertNotIn("evil", Settings(path).data)

    def test_history_totals_and_days(self):
        h = History(path="")
        h.add("clean", "a", bytes=100)
        h.add("clean", "b", bytes=50)
        h.add("dns", "c")
        self.assertEqual(h.total_freed(), 150)
        days = h.freed_by_day(3)
        self.assertEqual(len(days), 3)
        self.assertEqual(list(days.values())[-1], 150)
        self.assertEqual(h.entries()[0]["title"], "c")

    def test_history_is_capped(self):
        h = History(path="")
        for i in range(600):
            h.add("dns", str(i))
        self.assertEqual(len(h.entries()), 500)


class ScoreTests(unittest.TestCase):
    GB = 1024 ** 3

    def test_perfect_and_bad(self):
        good, parts = score.compute(400 * self.GB, 500 * self.GB, 3, 10, 10, 3600, 30, 0)
        self.assertEqual(good, 100)
        bad, _ = score.compute(5 * self.GB, 500 * self.GB, 25, 0, 10, 30 * 86400, 95, 20 * self.GB)
        self.assertLess(bad, 15)
        self.assertEqual(sum(p.max for p in parts), 100)

    def test_without_junk_scan(self):
        value, parts = score.compute(400 * self.GB, 500 * self.GB, 3, 10, 10, 3600, 30, None)
        self.assertEqual(value, 100)
        self.assertEqual(len(parts), 5)


class DiskTests(unittest.TestCase):
    def test_squarify_fills_area_exactly(self):
        sizes = [50, 25, 12, 8, 3, 2]
        rects = diskscan.squarify(sizes, 0, 0, 600, 400)
        area = sum(w * h for _, _, w, h in rects)
        self.assertAlmostEqual(area, 600 * 400, delta=1)
        for (x, y, w, h), s in zip(rects, sizes):
            self.assertAlmostEqual(w * h, s / sum(sizes) * 600 * 400, delta=1)
            self.assertTrue(0 <= x and 0 <= y and x + w <= 600.01 and y + h <= 400.01)

    def test_scan_and_duplicates(self):
        with tempfile.TemporaryDirectory() as d:
            os.makedirs(os.path.join(d, "sub"))
            data = os.urandom(2 * 1024 * 1024)
            for name in ("a.bin", os.path.join("sub", "b.bin")):
                with open(os.path.join(d, name), "wb") as f:
                    f.write(data)
            with open(os.path.join(d, "c.bin"), "wb") as f:  # той самий розмір, інший вміст
                f.write(os.urandom(2 * 1024 * 1024))
            node, stats = diskscan.scan(d)
            self.assertEqual(stats.files, 3)
            self.assertEqual(node.size, 6 * 1024 * 1024)
            self.assertEqual(node.dirs[0].name, "sub")
            groups = diskscan.find_duplicates(d)
            self.assertEqual(len(groups), 1)
            self.assertEqual(len(groups[0][1]), 2)


class OldFilesTests(unittest.TestCase):
    def test_old_files_by_age_and_size(self):
        with tempfile.TemporaryDirectory() as d:
            for name, size in (("big.zip", 3000), ("small.txt", 10)):
                with open(os.path.join(d, name), "wb") as f:
                    f.write(b"x" * size)
            self.assertEqual(diskscan.find_old_files(d, 30), [], "щойно створені файли — не старі")
            future = time.time() + 400 * 86400  # «сьогодні» через 400 днів
            found = diskscan.find_old_files(d, 365, now=future)
            self.assertEqual([os.path.basename(p) for _, p, _ in found], ["big.zip", "small.txt"])
            self.assertGreaterEqual(found[0][2], 399)
            self.assertEqual(diskscan.find_old_files(d, 365, now=future, min_size=100)[0][0], 3000)
            self.assertEqual(diskscan.find_old_files(d, 500, now=future), [])

    def test_ago_text(self):
        from opti.common import ago
        self.assertEqual(ago(5), "5 днів тому")
        self.assertEqual(ago(1), "1 день тому")
        self.assertEqual(ago(95), "3 місяці тому")
        self.assertEqual(ago(800), "2 роки тому")


class NetworkTests(unittest.TestCase):
    def test_dns_packet(self):
        q = network.build_query("example.com", 0x1234)
        self.assertEqual(q[:2], b"\x12\x34")
        self.assertIn(b"\x07example\x03com\x00", q)
        reply = b"\x12\x34\x81\x80" + b"\x00" * 8
        self.assertEqual(network.parse_response(reply, 0x1234), 0)
        self.assertIsNone(network.parse_response(reply, 0x9999))
        self.assertIsNone(network.parse_response(q, 0x1234))  # це запит, а не відповідь

    def test_link_warning(self):
        nics = [{"Speed": "100 Mbps", "Desc": "Realtek PCIe GbE Family Controller"},
                {"Speed": "1 Gbps", "Desc": "Intel Gigabit"}]
        self.assertEqual(len(network.link_warnings(nics)), 1)

    def test_provider_detection(self):
        self.assertEqual(network.provider_of(["1.1.1.1", "1.0.0.1"]), "Cloudflare")
        self.assertIsNone(network.provider_of(["192.168.0.1"]))


class ParserTests(unittest.TestCase):
    def test_nvidia(self):
        out = "NVIDIA GeForce RTX 4060, 617.14, 30, 20, 1175, 8188, 375, [N/A], 35\n"
        g = monitor.parse_nvidia(out)
        self.assertEqual(g["name"], "NVIDIA GeForce RTX 4060")
        self.assertEqual(g["temp"], 30)
        self.assertIsNone(g["power"])
        self.assertIsNone(monitor.parse_nvidia("garbage"))

    def test_scheduled_tasks(self):
        out = ('[{"Name":"Updater","Path":"\\\\","State":"Ready","Author":"X","Desc":"","Exec":"u.exe",'
               '"Triggers":["MSFT_TaskLogonTrigger"]},{"Name":"Daily","Path":"\\\\Vendor\\\\","State":"Disabled",'
               '"Author":"","Desc":"d","Exec":"","Triggers":"MSFT_TaskDailyTrigger"}]')
        tasks = schtasks.parse(out)
        self.assertEqual([t.name for t in tasks], ["Updater", "Daily"])
        self.assertTrue(tasks[0].at_startup and tasks[0].enabled)
        self.assertFalse(tasks[1].enabled)
        self.assertEqual(tasks[1].trigger_text, "щодня")


class TweakV2Tests(unittest.TestCase):
    def test_classic_menu_roundtrip(self):
        c = ctx()
        t = tweaks.TWEAK_BY_ID["classic_menu"]
        self.assertFalse(t.is_applied(c))
        t.apply(c)
        self.assertTrue(t.is_applied(c))
        t.revert(c)
        self.assertFalse(t.is_applied(c))
        self.assertFalse(c.reg.key_exists("HKCU", tweaks.ClassicMenuTweak.CLSID))

    def test_profiles_only_known_and_available(self):
        c = ctx(admin=False)
        for pid in tweaks.PROFILES:
            targets = tweaks.profile_targets(pid, c)
            self.assertTrue(targets, pid)
            for tid in targets:
                self.assertIn(tid, tweaks.TWEAK_BY_ID)
                self.assertTrue(tweaks.TWEAK_BY_ID[tid].available(c)[0])
        # профіль «Ноутбук» вимикає «Високу продуктивність».
        # Для адміна — прибираємо її; для не-адміна твік недоступний (powercfg -duplicatescheme
        # вимагає підвищених прав), тож профіль не обіцяє того, чого не зможе зробити.
        self.assertIs(tweaks.profile_targets("laptop", ctx(admin=True)).get("power_plan", True), False)
        self.assertNotIn("power_plan", tweaks.profile_targets("laptop", c))

    def test_tweak_ids_unique(self):
        ids = [t.id for t in tweaks.TWEAKS]
        self.assertEqual(len(ids), len(set(ids)))


class ProcessTests(unittest.TestCase):
    def test_snapshot_and_protection(self):
        table = processes.ProcessTable()
        table.snapshot()
        time.sleep(0.2)
        groups = table.snapshot()
        self.assertTrue(groups)
        me = next(g for g in groups if os.getpid() in g.pids)
        self.assertTrue(me.protected)  # власний процес завершувати не можна
        self.assertEqual(processes.terminate(processes.Group("csrss.exe", pids=[1])), 0)


class FakeProc:
    def __init__(self, pid, name, exe, prio=32):  # 32 — NORMAL_PRIORITY_CLASS
        self.pid = pid
        self.info = {"pid": pid, "name": name, "exe": exe}
        self.prio = prio

    def nice(self, value=None):
        if value is None:
            return self.prio
        self.prio = value

    def create_time(self):
        return 1000.0 + self.pid  # сталий «відбиток» процесу: перевірка, що це той самий PID


class PowerRunner:
    def __init__(self):
        self.active = tweaks.BALANCED

    def __call__(self, args, timeout=120):
        if args[1] == "/getactivescheme":
            return 0, f"GUID: {self.active} (x)"
        if args[1] == "/list":
            return 0, f"{tweaks.BALANCED}\n{tweaks.HIGH}"
        if args[1] == "/setactive":
            self.active = args[2]
        return 0, ""


class GameModeTests(unittest.TestCase):
    def setUp(self):
        import psutil
        self.psutil = psutil
        gamemode.log = lambda message: None
        self.procs = {1: FakeProc(1, "chrome.exe", r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
                      2: FakeProc(2, "Discord.exe", r"C:\Users\u\AppData\Local\Discord\Discord.exe")}
        self.power = PowerRunner()
        self.backup = MemoryBackup()
        def process(pid):  # як psutil.Process: завершений процес — NoSuchProcess
            if pid not in self.procs:
                raise psutil.NoSuchProcess(pid)
            return self.procs[pid]

        self.gm = gamemode.GameMode(self.backup, self.power, lambda attrs: list(self.procs.values()), process)

    def test_full_cycle_restores_everything(self):
        self.assertIsNone(self.gm.tick())
        self.procs[3] = FakeProc(3, "Game.exe", r"D:\Steam\steamapps\common\Game\Game.exe")
        self.assertEqual(self.gm.tick(), ("start", "Game"))
        self.assertEqual(self.procs[3].prio, self.psutil.ABOVE_NORMAL_PRIORITY_CLASS)
        self.assertEqual(self.procs[1].prio, self.psutil.BELOW_NORMAL_PRIORITY_CLASS)
        self.assertEqual(self.procs[2].prio, 32, "Discord не чіпаємо")
        self.assertEqual(self.power.active, tweaks.HIGH)
        self.assertIsNone(self.gm.tick(), "поки гра працює — нічого не змінюється")
        del self.procs[3]
        self.assertEqual(self.gm.tick(), ("stop", "Game"))
        self.assertEqual(self.procs[1].prio, 32)
        self.assertEqual(self.power.active, tweaks.BALANCED)
        self.assertFalse(self.backup.has(gamemode.BACKUP_KEY))

    def test_options_respected(self):
        self.gm.options = {"power": False, "priority": True, "background": False}
        self.procs[3] = FakeProc(3, "Game.exe", r"C:\XboxGames\Game\Content\Game.exe")
        self.gm.tick()
        self.assertEqual(self.procs[1].prio, 32)
        self.assertEqual(self.power.active, tweaks.BALANCED)

    def test_power_restored_after_crash(self):
        self.backup.set(gamemode.BACKUP_KEY, tweaks.BALANCED)
        self.power.active = tweaks.HIGH
        gamemode.GameMode(self.backup, self.power).restore_power()
        self.assertEqual(self.power.active, tweaks.BALANCED)

    def test_game_detection(self):
        yes = [r"D:\SteamLibrary\steamapps\common\Cyberpunk 2077\bin\x64\Cyberpunk2077.exe",
               r"C:\Riot Games\VALORANT\live\VALORANT.exe", r"C:\XboxGames\Forza\Content\forza.exe"]
        no = [r"C:\Riot Games\Riot Client\RiotClientServices.exe",
              r"D:\Steam\steamapps\common\wallpaper_engine\wallpaper64.exe",
              r"C:\Program Files\Epic Games\Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe",
              r"C:\Windows\explorer.exe", None]
        for path in yes:
            self.assertTrue(gamemode.is_game(path), path)
        for path in no:
            self.assertFalse(gamemode.is_game(path), path)
        self.assertTrue(gamemode.is_game(r"C:\Any\mygame.exe", {"mygame.exe"}))


class AutostartHealTests(unittest.TestCase):
    def test_moved_exe_is_updated(self):
        from opti import settings as settings_module
        settings_module.log = lambda message: None
        reg = FakeRegistry({("HKCU", settings_module.RUN_KEY, "Opti"): (1, r'"C:\old\Opti.exe" --tray')})
        s = Settings(path="")
        s.path = None
        self.assertIsNotNone(settings_module.heal_autostart(reg, s))
        self.assertEqual(reg.read("HKCU", settings_module.RUN_KEY, "Opti")[1], settings_module.launch_command())
        self.assertIsNone(settings_module.heal_autostart(reg, s), "вдруге нічого не змінюється")

    def test_other_existing_copy_is_left_alone(self):
        """Запис указує на інший, але наявний exe (інша копія Opti) — його не перехоплюємо."""
        from opti import settings as settings_module
        settings_module.log = lambda message: None
        other = f'"{sys.executable}" --tray'  # файл точно існує
        reg = FakeRegistry({("HKCU", settings_module.RUN_KEY, "Opti"): (1, other)})
        s = Settings(path="")
        s.path = None
        self.assertIsNone(settings_module.heal_autostart(reg, s))
        self.assertEqual(reg.read("HKCU", settings_module.RUN_KEY, "Opti")[1], other)


if __name__ == "__main__":
    unittest.main()
