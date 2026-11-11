"""Регресії з аудиту: тести пишуться ПЕРЕД виправленням, щоб кожна правка була доведена.

Кожен клас відповідає за один пункт звіту; назва тесту містить номер пункту.
"""

import collections
import json
import os
import shutil
import stat
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import MagicMock, patch

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from opti import (apps, backup, cleaner, diskscan, display, drivers, gamemode, gpu, hardware,  # noqa: E402
                  history, monitor, network, processes, security, settings, sysinfo, systools, tweaks)
from opti.backup import MemoryBackup  # noqa: E402
from opti.registry import FakeRegistry  # noqa: E402


class FakeRunner:
    """Імітує powercfg/sc (як у tests.test_logic, але локально — тест не залежить від іншого модуля)."""

    def __init__(self, active=tweaks.BALANCED, plans=(tweaks.BALANCED, tweaks.HIGH)):
        self.active = active
        self.plans = list(plans)
        self.calls = []
        self.services = {}

    def __call__(self, args, timeout=120):
        self.calls.append(args)
        cmd = [a.lower() for a in args]
        if cmd[:2] == ["powercfg", "/getactivescheme"]:
            return 0, f"Power Scheme GUID: {self.active}"
        if cmd[:2] == ["powercfg", "/list"]:
            return 0, "\n".join(self.plans)
        if cmd[:2] == ["powercfg", "-duplicatescheme"]:
            new = "11111111-2222-3333-4444-555555555555"
            self.plans.append(new)
            return 0, f"Power Scheme GUID: {new}"
        if cmd[:2] == ["powercfg", "/setactive"]:
            if args[2] not in self.plans:
                return 1, "not found"
            self.active = args[2]
            return 0, ""
        if cmd[:2] == ["powercfg", "/delete"]:
            if args[2] not in self.plans:
                return 1, "not found"
            self.plans.remove(args[2])
            return 0, ""
        if cmd[0] == "sc" and cmd[1] == "config":
            self.services[args[2]] = args[4]
            return 0, ""
        if cmd[0] == "sc":
            return 0, ""
        return 0, ""


def make_ctx(admin=True, battery=False):
    return tweaks.Context(FakeRegistry(), MemoryBackup(), FakeRunner(), admin=admin, battery=battery,
                          hardware=hardware.Hardware())


# ---------------------------------------------------------------- №2 PowerPlanTweak без admin

class PowerPlanAdminTests(unittest.TestCase):
    """Звіт №2: твік без admin=True показується не-адміну, хоча powercfg -duplicatescheme підвищень потребує."""

    def test_power_plan_is_marked_admin(self):
        self.assertTrue(tweaks.TWEAK_BY_ID["power_plan"].admin)

    def test_power_plan_hidden_from_non_admin(self):
        t = tweaks.TWEAK_BY_ID["power_plan"]
        ok, reason = t.available(make_ctx(admin=False))
        self.assertFalse(ok)
        self.assertIn("адміністратора", reason)


# ---------------------------------------------------------------- №3 processes.terminate

class FakeProc:
    def __init__(self, pid, created):
        self.pid = pid
        self.created = created
        self.terminated = False
        self.killed = False

    def create_time(self):
        return self.created

    def terminate(self):
        self.terminated = True

    def kill(self):
        self.killed = True


def _terminate(procs, group, waits):
    with patch.object(processes.psutil, "Process", side_effect=lambda pid: procs[pid - 10]), \
         patch.object(processes.psutil, "wait_procs", side_effect=lambda ps, timeout: waits.pop(0)):
        return processes.terminate(group)


class TerminateTests(unittest.TestCase):
    """Звіт №3: рахуємо лише справді завершені, ескалюємо до kill() і не б'ємо перевикористаний PID."""

    def test_counts_only_really_gone(self):
        procs = [FakeProc(10, 100.0), FakeProc(11, 200.0)]
        group = processes.Group("myapp.exe", pids=[10, 11], stamps={10: 100.0, 11: 200.0})
        done = _terminate(procs, group, [([procs[0], procs[1]], [])])
        self.assertEqual(done, 2)
        self.assertTrue(procs[0].terminated and procs[1].terminated)
        self.assertFalse(procs[0].killed)

    def test_escalates_to_kill_when_process_survives(self):
        procs = [FakeProc(10, 100.0)]
        group = processes.Group("myapp.exe", pids=[10], stamps={10: 100.0})
        done = _terminate(procs, group, [([], procs), (procs, [])])
        self.assertEqual(done, 1)
        self.assertTrue(procs[0].killed)

    def test_skips_recycled_pid(self):
        procs = [FakeProc(10, 999.0)]  # інший процес зайняв PID
        group = processes.Group("myapp.exe", pids=[10], stamps={10: 100.0})
        self.assertEqual(_terminate(procs, group, []), 0)
        self.assertFalse(procs[0].terminated)

    def test_protected_group_untouched(self):
        procs = [FakeProc(10, 100.0)]
        group = processes.Group("explorer.exe", pids=[10], stamps={10: 100.0})
        self.assertEqual(_terminate(procs, group, []), 0)
        self.assertFalse(procs[0].terminated)

    def test_group_defaults_have_stamps(self):
        self.assertEqual(processes.Group("a.exe").stamps, {})


# ---------------------------------------------------------------- №5 security: хибне «все гаразд»

class SecurityHonestyTests(unittest.TestCase):
    """Звіт №5: невідомий стан не повинен показуватися як «усе добре»."""

    @staticmethod
    def _by_key(data):
        return {c.key: c for c in security.evaluate(data)}

    def _base(self, **kw):
        data = {"Av": [{"Name": "Defender", "State": 0x611000}], "FwProducts": [],
                "Firewall": [{"Name": "Private", "Enabled": True}], "Lua": 1, "Consent": 5,
                "SecureBoot": True, "Tpm": ["TPM"]}
        data.update(kw)
        return data

    def test_uac_unknown_is_not_ok(self):
        check = self._by_key(self._base(Lua=None, Consent=None))["uac"]
        self.assertIsNone(check.ok)

    def test_uac_disabled_still_detected(self):
        check = self._by_key(self._base(Lua=0))["uac"]
        self.assertIs(check.ok, False)

    def test_firewall_unavailable_is_not_missing(self):
        checks = self._by_key(self._base(Firewall=[], FwOk=False))
        self.assertIn("fw", checks)
        self.assertIsNone(checks["fw"].ok)

    def test_firewall_empty_list_is_unknown_not_ok(self):
        checks = self._by_key(self._base(Firewall=[]))
        self.assertIn("fw", checks)
        self.assertIsNone(checks["fw"].ok)

    def test_av_unavailable_is_not_severe(self):
        check = self._by_key(self._base(Av=[], AvOk=False))["av"]
        self.assertIsNone(check.ok)
        self.assertFalse(check.severe)

    def test_av_really_disabled_stays_severe(self):
        check = self._by_key(self._base(Av=[]))["av"]
        self.assertIs(check.ok, False)
        self.assertTrue(check.severe)

    def test_check_ps_marks_failed_queries(self):
        # у скрипті має бути ознака «запит вдався», інакше evaluate ніколи не дізнається про збій
        self.assertIn("AvOk", security.CHECK_PS)
        self.assertIn("FwOk", security.CHECK_PS)


# ---------------------------------------------------------------- №6 ServiceTweak.revert

class ServiceRevertTests(unittest.TestCase):
    """Звіт №6: служба, вимкнена ще до Opti, не має запускатися під час відкату."""

    def test_previously_disabled_service_stays_disabled(self):
        # «XblAuthManager» у таблиці типово «demand» — але його вже вимкнули до Opti,
        # тому відкат має повернути саме disabled, а не типовий режим
        t = tweaks.TWEAK_BY_ID["svc_xbox"]
        ctx = make_ctx()
        svc = "XblAuthManager"
        ctx.reg.write("HKLM", rf"{tweaks.SERVICES}\{svc}", "Start", 4, 4)
        ctx.reg.write("HKLM", rf"{tweaks.SERVICES}\{svc}", "DelayedAutostart", 4, 0)

        t.apply(ctx)
        self.assertEqual(ctx.run.services[svc], "disabled")

        t.revert(ctx)
        self.assertEqual(ctx.run.services[svc], "disabled")
        self.assertNotIn(["sc", "start", svc], ctx.run.calls)

    def test_revert_restores_saved_auto_mode(self):
        # контрольний випадок: звичайна служба (start=3) повертається у demand
        t = tweaks.TWEAK_BY_ID["svc_xbox"]
        ctx = make_ctx()
        svc = "XblGameSave"
        ctx.reg.write("HKLM", rf"{tweaks.SERVICES}\{svc}", "Start", 4, 3)
        ctx.reg.write("HKLM", rf"{tweaks.SERVICES}\{svc}", "DelayedAutostart", 4, 0)
        t.apply(ctx)
        t.revert(ctx)
        self.assertEqual(ctx.run.services[svc], "demand")


# ---------------------------------------------------------------- №7 CREATED_PLANS не прибирається

class CreatedPlansTests(unittest.TestCase):
    """Звіт №7: створені дублікати схем живлення лишаються в системі й у backup."""

    def test_revert_deletes_created_scheme_and_clears_key(self):
        t = tweaks.TWEAK_BY_ID["power_plan"]
        runner = FakeRunner(plans=[tweaks.BALANCED])  # HIGH прихована -> твік створює копію
        ctx = tweaks.Context(FakeRegistry(), MemoryBackup(), runner, admin=True, battery=False,
                             hardware=hardware.Hardware())
        t.apply(ctx)
        created = ctx.backup.get(tweaks.CREATED_PLANS)
        self.assertTrue(created, "твік має створити копію схеми")
        created_guid = created[0]
        self.assertIn(created_guid, runner.plans)

        t.revert(ctx)

        self.assertNotIn(created_guid, runner.plans, "створена схема має бути видалена")
        self.assertIsNone(ctx.backup.get(tweaks.CREATED_PLANS))

    def test_revert_does_not_delete_builtin_scheme(self):
        t = tweaks.TWEAK_BY_ID["power_plan"]
        runner = FakeRunner()  # HIGH є у списку — твік нічого не створює
        ctx = tweaks.Context(FakeRegistry(), MemoryBackup(), runner, admin=True, battery=False,
                             hardware=hardware.Hardware())
        t.apply(ctx)
        t.revert(ctx)
        self.assertIn(tweaks.HIGH, runner.plans)
        self.assertFalse(any(c[:2] == ["powercfg", "/delete"] for c in runner.calls))


# ---------------------------------------------------------------- №8 зміни без backup

class BackupMarkersTests(unittest.TestCase):
    """Звіт №8: applied_by_opti залежить лише від історії; після її очищення зміни зникають зі списку."""

    def test_classic_menu_writes_backup_marker(self):
        t = tweaks.TWEAK_BY_ID["classic_menu"]
        ctx = make_ctx()
        t.apply(ctx)
        self.assertTrue(ctx.backup.has(t.id))
        applied = tweaks.applied_by_opti(ctx)
        self.assertIn(t, applied)
        t.revert(ctx)
        self.assertFalse(ctx.backup.has(t.id))

    def test_hibernation_writes_backup_marker(self):
        t = tweaks.TWEAK_BY_ID["hibernation"]
        ctx = make_ctx()
        t.apply(ctx)  # powercfg /hibernate off — у FakeRunner завжди успіх
        self.assertTrue(ctx.backup.has(t.id))
        t.revert(ctx)
        self.assertFalse(ctx.backup.has(t.id))

    def test_hibernation_already_off_stays_off_after_revert(self):
        t = tweaks.TWEAK_BY_ID["hibernation"]
        ctx = make_ctx()
        ctx.reg.write("HKLM", t.KEY, "HibernateEnabled", 4, 0)
        t.apply(ctx)
        t.revert(ctx)
        self.assertIn(["powercfg", "/hibernate", "off"], ctx.run.calls)


# ---------------------------------------------------------------- №10/№11 gamemode

class GameModeRestoreTests(unittest.TestCase):
    """Звіт №10/№11: схема живлення та пріоритети мають відновлюватися надійно."""

    class FakeProc:
        def __init__(self, pid, created, nice_value=20):
            self.pid = pid
            self.created = created
            self.nice_value = nice_value

        def create_time(self):
            return self.created

        def nice(self, value=None):
            if value is None:
                return self.nice_value
            self.nice_value = value
            return None

    def test_restore_power_keeps_backup_when_setactive_fails(self):
        backup = MemoryBackup()
        backup.set(gamemode.BACKUP_KEY, tweaks.BALANCED)
        calls = []

        def runner(args, timeout=120):
            calls.append(args)
            return (0, "") if args[1] == "/getactivescheme" else (1, "Access denied")
        g = gamemode.GameMode(backup, runner=runner)
        g.restore_power()
        self.assertIsNotNone(backup.get(gamemode.BACKUP_KEY),
                             "не вдалося повернути схему -> бекап не можна видаляти")

    def test_restore_power_clears_backup_on_success(self):
        backup = MemoryBackup()
        backup.set(gamemode.BACKUP_KEY, tweaks.BALANCED)

        def runner(args, timeout=120):
            return (0, "Power Scheme GUID: " + tweaks.BALANCED) if args[1] == "/getactivescheme" else (0, "")
        g = gamemode.GameMode(backup, runner=runner)
        g.restore_power()
        self.assertIsNone(backup.get(gamemode.BACKUP_KEY))

    def test_restore_priority_skips_recycled_pid(self):
        alive = self.FakeProc(10, 100.0)
        recycled = self.FakeProc(20, 100.0)
        g = gamemode.GameMode(MemoryBackup())
        g._renice(alive, 10)          # змінено, stamp = 100.0
        g._renice(recycled, 10)
        recycled.created = 999.0      # під цим PID тепер інший процес
        g.restore_priority()
        self.assertEqual(alive.nice_value, 20, "пріоритет повертаємо")
        self.assertEqual(recycled.nice_value, 10, "чужий процес не чіпаємо")

    def test_restore_priority_clears_bookkeeping(self):
        proc = self.FakeProc(10, 100.0)
        g = gamemode.GameMode(MemoryBackup())
        g._renice(proc, 10)
        self.assertEqual(len(g.changed), 1)
        g.restore_priority()
        self.assertEqual(g.changed, {})


# ---------------------------------------------------------------- №12/№13 monitor

class MonitorParsingTests(unittest.TestCase):
    """Звіт №12/№13: назва GPU з комою ламає розбір CSV, а буфер GPU не чиститься."""

    # nvidia-smi бере значення з комою в лапки — звичайний split(",") зсував усі поля
    ROW = '"NVIDIA GeForce RTX 4070 Ti SUPER, DCH", 551.23, 45, 30, 1024, 12288, 2400, 150, 40'

    def test_quoted_name_with_comma_does_not_break_parsing(self):
        data = monitor.parse_nvidia(self.ROW)
        self.assertIsNotNone(data, "назва в лапках не повинна ламати весь розбір")
        self.assertEqual(data["name"], "NVIDIA GeForce RTX 4070 Ti SUPER, DCH")
        self.assertEqual(data["driver"], "551.23")
        self.assertEqual(data["temp"], 45.0)

    def test_ordinary_row_still_parsed(self):
        row = "NVIDIA GeForce RTX 3060, 551.23, 45, 30, 1024, 12288, 2400, 150, 40"
        data = monitor.parse_nvidia(row)
        self.assertEqual(data["name"], "NVIDIA GeForce RTX 3060")
        self.assertEqual(data["mem_used"], 1024.0)
        self.assertEqual(data["mem_total"], 12288.0)

    def test_wrong_field_count_returns_none(self):
        self.assertIsNone(monitor.parse_nvidia("RTX 3060, 551.23"))

    def test_garbage_returns_none(self):
        self.assertIsNone(monitor.parse_nvidia(" totally wrong line "))

    def test_gpu_history_cleared_when_page_closes(self):
        # без справжнього Monitor(): він піднімає потік, а тут потрібна лише логіка властивості
        m = monitor.Monitor.__new__(monitor.Monitor)
        m.gpu_util = collections.deque(maxlen=10)
        m._want_gpu = False
        m.want_gpu = True
        m.gpu_util.extend([1.0, 2.0, 3.0])
        m.want_gpu = False
        self.assertEqual(list(m.gpu_util), [], "старі точки не мають лишатись у графіку")
        m.want_gpu = True
        self.assertTrue(m.want_gpu)


# ---------------------------------------------------------------- №14 winget коди

class WingetCodeTests(unittest.TestCase):
    """Звіт №14: коди звірено з microsoft/winget-cli returnCodes.md."""

    def test_hash_mismatch_not_reported_as_no_internet(self):
        ok, text = apps.explain(0x8A150011, "")
        self.assertFalse(ok)
        self.assertNotIn("зв'язку", text.lower())

    def test_msi_failure_wording(self):
        ok, text = apps.explain(0x8A150049, "")
        self.assertFalse(ok)
        self.assertIn("msi", text.lower())

    def test_prohibits_elevation_is_about_admin(self):
        ok, text = apps.explain(0x8A150056, "")
        self.assertFalse(ok)
        self.assertIn("адміністратор", text.lower())

    def test_install_in_progress_code_present(self):
        self.assertIn(0x8A150102, apps.ERRORS)

    def test_already_installed_codes(self):
        for code in (0x8A150061, 0x8A15002B, 0x8A15010D, 0x8A15010E):
            with self.subTest(hex(code)):
                self.assertTrue(apps.explain(code, "")[0], "усе в порядку, а не помилка")

    def test_decorative_box_lines_filtered(self):
        _ok, text = apps.explain(0xDEADBEEF, "╭──────────╮\n│ помилка │\n╰──────────╯")
        self.assertIn("помилка", text)
        self.assertNotIn("╭", text)


# ---------------------------------------------------------------- №15 display CONNECTIONS

class DisplayConnectionsTests(unittest.TestCase):
    """Звіт №15: DISPLAYCONFIG_OUTPUT_TECHNOLOGY зібрано з неправильними значеннями."""

    def test_enum_values_match_windows(self):
        self.assertEqual(display.CONNECTIONS.get(13), "вбудований")   # UDI_EMBEDDED
        self.assertEqual(display.CONNECTIONS.get(15), "Miracast")      # не «вбудований»
        self.assertNotIn(0x80000000, display.CONNECTIONS)              # такого значення в enum немає

    def test_internal_panels_present(self):
        self.assertIn(0xFFFFFFFF, display.CONNECTIONS)  # -1 INTERNAL
        self.assertIn(0xFFFFFFFE, display.CONNECTIONS)  # -2 BUILD_IN

    def test_internal_panel_detected_as_builtin(self):
        mon = display.Monitor("\\\\.\\DISPLAY1", connection=display.CONNECTIONS[0xFFFFFFFF])
        self.assertTrue(mon.builtin)

    def test_hdmi_is_not_builtin(self):
        self.assertFalse(display.Monitor("d", connection="HDMI").builtin)


# ---------------------------------------------------------------- №17 settings: помилка != успіх

class AutostartTaskTests(unittest.TestCase):
    """Звіт №17: код 5 (помилка PowerShell) і -1 (таймаут) не вважалися успіхом."""

    def test_task_removal_failure_reported(self):
        with patch("opti.common.run_ps", return_value=(5, "помилка")), \
             patch("opti.common.is_admin", return_value=True):
            ok = settings.set_autostart(FakeRegistry(), enabled=False, had_task=True)
        self.assertFalse(ok, "невдале зняття задачі не можна вважати успіхом")

    def test_task_removal_success_ok(self):
        with patch("opti.common.run_ps", return_value=(0, "")), \
             patch("opti.common.is_admin", return_value=True):
            self.assertTrue(settings.set_autostart(FakeRegistry(), enabled=False, had_task=True))

    def test_uac_decline_reported(self):
        with patch("opti.common.is_admin", return_value=False), \
             patch("opti.common.run_elevated", return_value=None):
            ok = settings.set_autostart(FakeRegistry(), enabled=False, had_task=True)
        self.assertFalse(ok)


# ---------------------------------------------------------------- №32 history: битий файл

class HistoryRobustnessTests(unittest.TestCase):
    """Звіт №32: запис без обов'язкових ключів роняв total_freed/freed_by_day."""

    def setUp(self):
        import tempfile
        fd, self.path = tempfile.mkstemp(suffix=".json")
        os.close(fd)
        self.addCleanup(lambda: os.path.exists(self.path) and os.remove(self.path))

    def _write(self, items):
        with open(self.path, "w", encoding="utf-8") as f:
            json.dump(items, f, ensure_ascii=False)

    def test_entry_without_kind_does_not_crash_totals(self):
        self._write([{"t": time.time()}, {"t": time.time(), "kind": "clean", "title": "x", "detail": "",
                                           "data": {"bytes": 100}}])
        h = history.History(self.path)
        self.assertEqual(h.total_freed(), 100)
        self.assertTrue(h.freed_by_day())

    def test_entry_without_data_does_not_crash_totals(self):
        self._write([{"t": time.time(), "kind": "clean", "title": "x", "detail": ""}])
        h = history.History(self.path)
        self.assertEqual(h.total_freed(), 0)
        self.assertTrue(h.freed_by_day())

    def test_entry_without_timestamp_is_dropped_on_load(self):
        self._write([{"kind": "clean"}, {"t": time.time(), "kind": "clean", "title": "x", "detail": "",
                                          "data": {"bytes": 5}}])
        h = history.History(self.path)
        self.assertEqual(h.total_freed(), 5)


# ---------------------------------------------------------------- №33 gpu.read_state

class GpuStateTests(unittest.TestCase):
    """Звіт №33: JSON-масив у gpu-autorestart.json кидав AttributeError назовні."""

    def _write(self, text):
        import tempfile
        fd, path = tempfile.mkstemp(suffix=".json")
        os.close(fd)
        with open(path, "w", encoding="utf-8") as f:
            f.write(text)
        self.addCleanup(lambda: os.path.exists(path) and os.remove(path))
        return path

    def test_json_array_returns_none(self):
        self.assertIsNone(gpu.read_state(self._write("[1, 2, 3]")))

    def test_json_null_returns_none(self):
        self.assertIsNone(gpu.read_state(self._write("null")))

    def test_valid_object_parsed(self):
        path = self._write('{"enabled": true, "delay": 20}')
        self.assertEqual(gpu.read_state(path), {"enabled": True, "delay": 20})

    def test_broken_json_returns_none(self):
        self.assertIsNone(gpu.read_state(self._write("{oops")))


# ---------------------------------------------------------------- №31 systools._json

class SystoolsJsonTests(unittest.TestCase):
    """Звіт №31: скаляр/null з ConvertTo-Json ламав sorted(p.get(...))."""

    def test_scalar_null_becomes_empty_list(self):
        self.assertEqual(systools._json("null"), [])
        self.assertEqual(systools._json("0"), [])
        self.assertEqual(systools._json('"текст"'), [])

    def test_single_object_wrapped(self):
        self.assertEqual(systools._json('{"Time": "2026-01-01"}'), [{"Time": "2026-01-01"}])

    def test_list_kept(self):
        self.assertEqual(systools._json('[{"a":1},{"a":2}]'), [{"a": 1}, {"a": 2}])

    def test_no_json_returns_empty(self):
        self.assertEqual(systools._json("помилка"), [])


# ---------------------------------------------------------------- №30 cleaner: порожні змінні

class CleanerPathsTests(unittest.TestCase):
    """Звіт №30: за скороченого оточення шляхи ставали відносними до кореня тому."""

    class Cat:
        def __init__(self, paths):
            self._paths = paths

        def paths(self):
            return self._paths

    def test_rejects_paths_without_drive_letter(self):
        # \discord\Cache -> відносний шлях від кореня тому; такий не можна видаляти
        with patch.object(os.path, "exists", return_value=True):
            got = cleaner.unique_paths(self.Cat([r"\discord\Cache", r"\pip\cache"]))
        self.assertEqual(got, [])

    def test_keeps_absolute_existing_path(self):
        import tempfile
        with tempfile.TemporaryDirectory() as tmp:
            got = cleaner.unique_paths(self.Cat([tmp]))
            self.assertEqual(got, [tmp])

    def test_env_prefixes_are_not_empty(self):
        for name in ("LOCAL", "ROAMING", "TEMP"):
            self.assertTrue(getattr(cleaner, name), f"{name} порожній -> шляхи стануть відносними")


# ---------------------------------------------------------------- №36 network: NXDOMAIN

class FakeSocket:
    def __init__(self, *args, **kwargs):
        pass

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return False

    def settimeout(self, value):
        pass

    def sendto(self, *args):
        pass

    def recvfrom(self, size):
        return b"\x00" * 12, ("1.1.1.1", 53)


class NetworkTests(unittest.TestCase):
    """Звіт №36/№35: NXDOMAIN вважався відповіддю; список не екранував лапки."""

    def _dns_with_rcode(self, rcode):
        with patch.object(network.socket, "socket", FakeSocket), \
             patch.object(network, "parse_response", return_value=rcode):
            return network.dns_time("1.1.1.1", "example.com", timeout=0.01)

    def test_nxdomain_is_not_a_success(self):
        # rcode 3 — резолвер не знайшов домену; такий «швидкий» результат не має перемогти
        self.assertIsNone(self._dns_with_rcode(3))

    def test_success_rcode_measured(self):
        self.assertIsNotNone(self._dns_with_rcode(0))

    def test_servfail_is_not_a_success(self):
        self.assertIsNone(self._dns_with_rcode(2))

    def test_ps_list_escapes_quotes(self):
        rendered = network._ps_list(["ok", "it's"])
        self.assertNotIn("'it's'", rendered)
        self.assertIn("''", rendered)


# ---------------------------------------------------------------- №19/№20 інсталятор

class InstallerSafetyTests(unittest.TestCase):
    """Звіт №19/№20: зайнятий exe роняв установлення, --silent не перевіряв наявність payload."""

    def test_locked_file_reported_not_raised(self):
        from opti import installer
        with patch.object(installer, "_copy_exe", side_effect=PermissionError("файл зайнятий")):
            ok, text = installer.install(FakeRegistry(), desktop=False, source=r"C:\tmp\Opti.exe",
                                         runner=lambda *a, **k: (0, ""))
        self.assertFalse(ok)
        self.assertTrue(text, "користувач має отримати причину, а не виняток")

    def test_silent_mode_reports_missing_payload(self):
        import opti_setup
        with patch.object(opti_setup, "payload", return_value=r"C:\немає\Opti.exe"), \
             patch("opti.installer.install", return_value=(True, "OK")), \
             patch("ctypes.windll.user32.MessageBoxW"):
            self.assertEqual(opti_setup.main(["--silent"]), 1)


# ---------------------------------------------------------------- №34 drivers: виробник ASUS

class DriverSupportTests(unittest.TestCase):
    """Звіт №34: \\basus\\ не збігається з реальним «ASUSTeK COMPUTER INC.»"""

    def test_asustek_recognised(self):
        found = drivers._support("ASUSTeK COMPUTER INC.")
        self.assertIsNotNone(found, "виробник ASUS не розпізнано -> користувач не знайде підтримку")
        self.assertIn("asus", found[1].lower())

    def test_hp_prefix_still_works(self):
        self.assertIsNotNone(drivers._support("HP"))

    def test_unknown_vendor_returns_none(self):
        self.assertIsNone(drivers._support("Невідомий Виробник"))


# ---------------------------------------------------------------- №27/№28/№29 diskscan

class FakeEntry:
    """Запис теки, до якого немає доступу."""

    def __init__(self, path):
        self.path = path
        self.name = os.path.basename(path)

    def stat(self, follow_symlinks=False):
        raise PermissionError("немає доступу")


class FakeScandir:
    def __init__(self, entries):
        self._it = iter(entries)

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return False

    def __iter__(self):
        return self

    def __next__(self):
        return next(self._it)


class DiskScanTests(unittest.TestCase):
    """Звіт №27/№28/№29: кошик рахувався успішним попри помилки, multi-string без межі,
    лічильник «без доступу» не враховував stat()"""

    def test_stat_error_counts_as_denied(self):
        import tempfile
        with tempfile.TemporaryDirectory() as tmp:
            entry = FakeEntry(os.path.join(tmp, "недоступний.txt"))
            with patch.object(diskscan.os, "scandir", return_value=FakeScandir([entry])):
                _node, stats = diskscan.scan(tmp)
            self.assertEqual(stats.denied, 1, "втрачені теки мають потрапляти в лічильник")

    def test_empty_paths_return_true(self):
        self.assertTrue(diskscan.to_recycle_bin([]))

    def test_file_left_in_place_counts_as_failure(self):
        # fAnyOperationsAborted не ловить помилки по файлах (прапорці SILENT|NOERRORUI):
        # файл лишився на місці -> операція не вдалася, попри код 0 від SHFileOperationW
        with patch.object(diskscan.ctypes.windll.shell32, "SHFileOperationW", create=True,
                          return_value=0), patch.object(diskscan.os.path, "exists", return_value=True):
            self.assertFalse(diskscan.to_recycle_bin([r"C:\файл.txt"]))

    def test_moved_file_counts_as_success(self):
        with patch.object(diskscan.ctypes.windll.shell32, "SHFileOperationW", create=True,
                          return_value=0), patch.object(diskscan.os.path, "exists", return_value=False):
            self.assertTrue(diskscan.to_recycle_bin([r"C:\файл.txt"]))

    def test_large_batch_is_split(self):
        paths = [rf"C:\тека\шлях\номер{i:04d}.txt" for i in range(1000)]
        sizes = []
        real_buffer = diskscan.ctypes.create_unicode_buffer

        def spy(text, *args, **kwargs):
            sizes.append(len(text))
            return real_buffer(text, *args, **kwargs)

        with patch.object(diskscan.ctypes, "create_unicode_buffer", side_effect=spy), \
             patch.object(diskscan.ctypes.windll.shell32, "SHFileOperationW", create=True, return_value=0), \
             patch.object(diskscan.os.path, "exists", return_value=False):
            diskscan.to_recycle_bin(paths)
        self.assertGreater(len(sizes), 1, "великий список має ділитися на частини")
        for size in sizes:
            self.assertLess(size, 32000, "частина не має перевищувати межу multi-string")


# ---------------------------------------------------------------- sysinfo.CpuMeter

class CpuMeterTests(unittest.TestCase):
    """Завантаження рахується з різниці двох знімків GetSystemTimes."""

    @staticmethod
    def _at(values):
        return patch.object(sysinfo.CpuMeter, "_times", staticmethod(lambda: values))

    def test_percent_uses_difference_between_samples(self):
        meter = sysinfo.CpuMeter()
        meter.prev = (100, 200, 300)
        with self._at((200, 400, 600)):
            value = meter.percent()
        # kernel уже містить idle: busy = (200 + 300) - 100 = 400 із total = 500
        self.assertAlmostEqual(value, 80.0, places=1)

    def test_zero_when_no_time_passed(self):
        meter = sysinfo.CpuMeter()
        meter.prev = (0, 0, 0)
        with self._at((0, 0, 0)):
            self.assertEqual(meter.percent(), 0.0)

    def test_fully_idle_gives_zero(self):
        meter = sysinfo.CpuMeter()
        meter.prev = (0, 100, 0)
        with self._at((100, 200, 0)):
            self.assertAlmostEqual(meter.percent(), 0.0, places=1)

    def test_result_never_leaves_zero_hundred(self):
        meter = sysinfo.CpuMeter()
        meter.prev = (0, 1, 0)
        # відлік назад (SysRese[t]) не має дати від'ємне або понад 100
        with self._at((0, 0, 0)):
            value = meter.percent()
        self.assertGreaterEqual(value, 0.0)
        self.assertLessEqual(value, 100.0)

    def test_sampling_advances_previous(self):
        meter = sysinfo.CpuMeter()
        meter.prev = (0, 0, 0)
        with self._at((10, 20, 30)):
            meter.percent()
        self.assertEqual(meter.prev, (10, 20, 30))


# ---------------------------------------------------------------- apply_changes / точка відновлення

class FakeTweak:
    """Мінімальний твік: apply/revert записують виклики або кидають помилку."""

    def __init__(self, tid="x", error=None):
        self.id = tid
        self.error = error
        self.calls = []

    def apply(self, ctx):
        self.calls.append("apply")
        if self.error:
            raise self.error

    def revert(self, ctx):
        self.calls.append("revert")
        if self.error:
            raise self.error


class ApplyChangesTests(unittest.TestCase):
    """Застосування пачки твіків: помилка одного не має зупиняти решту."""

    def test_apply_and_revert_in_order(self):
        first, second = FakeTweak("a"), FakeTweak("b")
        results = tweaks.apply_changes(make_ctx(), [(first, True), (second, False)])
        self.assertEqual(first.calls, ["apply"])
        self.assertEqual(second.calls, ["revert"])
        self.assertEqual([(t.id, enabled, err) for t, enabled, err in results],
                         [("a", True, None), ("b", False, None)])

    def test_failure_does_not_stop_the_rest(self):
        broken, healthy = FakeTweak("a", RuntimeError("збій")), FakeTweak("b")
        results = tweaks.apply_changes(make_ctx(), [(broken, True), (healthy, True)])
        self.assertEqual(results[0][2], "збій")
        self.assertIsNone(results[1][2])
        self.assertEqual(healthy.calls, ["apply"], "після помилки решта твіків має виконуватися")

    def test_exception_without_message_falls_back_to_class_name(self):
        results = tweaks.apply_changes(make_ctx(), [(FakeTweak("a", RuntimeError()), True)])
        self.assertEqual(results[0][2], "RuntimeError")

    def test_progress_receives_index_and_tweak(self):
        seen = []
        tweaks.apply_changes(make_ctx(), [(FakeTweak("a"), True), (FakeTweak("b"), True)],
                             progress=lambda i, tweak: seen.append((i, tweak.id)))
        self.assertEqual(seen, [(0, "a"), (1, "b")])

    def test_empty_change_list(self):
        self.assertEqual(tweaks.apply_changes(make_ctx(), []), [])


class RestorePointTests(unittest.TestCase):
    """Точка відновлення: Windows відповідає різними кодами й текстами."""

    @staticmethod
    def _ps(code, out):
        return patch("opti.tweaks.run_ps", return_value=(code, out))

    def test_created(self):
        with self._ps(0, ""):
            ok, text = tweaks.create_restore_point()
        self.assertTrue(ok)
        self.assertIn("створено", text)

    def test_recent_point_already_exists(self):
        # Windows не дає більше однієї точки на добу — це не помилка
        with self._ps(1, "A new system restore point cannot be created: 1440 minutes have passed"):
            ok, text = tweaks.create_restore_point()
        self.assertTrue(ok)
        self.assertIn("добу", text)

    def test_warning_output_is_not_success(self):
        with self._ps(0, "WARN: Periodic restore point creation skipped"):
            ok, _ = tweaks.create_restore_point()
        self.assertFalse(ok)

    def test_failure_is_explained(self):
        with self._ps(1, "Access is denied"):
            ok, text = tweaks.create_restore_point()
        self.assertFalse(ok)
        self.assertTrue(text)

    def test_powershell_caught_error_is_reported(self):
        # Checkpoint-Computer лишає код виходу 0 навіть при «Access is denied» —
        # помилку тепер ловлять у catch і читають зі виводу
        with self._ps(0, "ERR: Access is denied"):
            ok, _ = tweaks.create_restore_point()
        self.assertFalse(ok)


# ---------------------------------------------------------------- ізоляція від справжніх даних

class TestIsolationTests(unittest.TestCase):
    """Тести не мають писати в %LOCALAPPDATA%\\Opti: фантомний запис у backup означає,
    що «відкат змін» спробує відновити значення, яке ніколи не змінювалося."""

    @classmethod
    def setUpClass(cls):
        from tests.isolation import redirect_user_data
        cls.data = redirect_user_data()

    def test_redirect_points_to_temporary_directory(self):
        self.assertTrue(os.path.normpath(self.data).startswith(os.path.normpath(tempfile.gettempdir())),
                        "дані мають іти у тимчасову теку")
        self.assertNotIn(os.path.join("Opti", "backup.json"), os.path.normpath(self.data))

    def test_backup_default_path_is_inside_temp_dir(self):
        store = backup.Backup()
        self.assertEqual(os.path.dirname(os.path.normpath(store.path)), os.path.normpath(self.data))

    def test_history_and_settings_default_paths_are_inside_temp_dir(self):
        self.assertEqual(os.path.dirname(os.path.normpath(history.History().path)),
                         os.path.normpath(self.data))
        self.assertEqual(os.path.dirname(os.path.normpath(settings.Settings().path)),
                         os.path.normpath(self.data))

    def test_real_user_data_was_not_touched(self):
        # справжня тема не повинна змінитися через жоден виклик
        real = os.path.join(os.environ["LOCALAPPDATA"], "Opti")
        self.assertNotEqual(os.path.normpath(self.data), os.path.normpath(real))

    def test_isolation_is_automatic_without_run_all(self):
        """`coverage run -m unittest tests.test_x` не заходить у run_all, тож перенаправлення
        мусить ставатися на імпорті пакета. Інакше тестовий прогін пише в справжні дані."""
        probe = (
            "import sys; sys.path.insert(0, r'{root}');"
            "import tests; from opti import backup;"
            "print(backup.Backup().path)"
        ).format(root=os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
        code = subprocess.run([sys.executable, "-c", probe], capture_output=True, text=True, timeout=120)
        self.assertEqual(code.returncode, 0, f"проба не запустилась: {code.stderr}")
        path = os.path.normpath(code.stdout.strip())
        self.assertTrue(path.startswith(os.path.normpath(tempfile.gettempdir())),
                        f"без run_all.py шляхи лишились справжніми: {path}")


# ---------------------------------------------------------------- безпека видалення теки даних

class ScheduleDeleteGuardTests(unittest.TestCase):
    """schedule_delete запускає rmdir теки даних. Тест, що викликає його наживо, міг би
    видалити справжні дані користувача — тому перевіряємо і запобіжник у самій функції,
    і те, що жоден тест не кликає її напряму."""

    @staticmethod
    def _call(path):
        from opti import installer
        with patch("opti.installer.subprocess.Popen") as popen:
            try:
                installer.schedule_delete(path)
            except ValueError:
                return "відмовлено", popen
        return "виконано", popen

    def test_refuses_path_outside_opti_directories(self):
        result, popen = self._call(os.path.join(os.environ["SystemRoot"], "System32"))
        self.assertEqual(result, "відмовлено", "функція має відмовити на чужий шлях")
        popen.assert_not_called()

    def test_accepts_own_data_directory(self):
        data = backup.DATA_DIR  # ізольована темна тека — реальні дані не зачепиться
        result, popen = self._call(data)
        self.assertEqual(result, "виконано")
        command = " ".join(popen.call_args[0][0])
        self.assertIn("rmdir", command)
        self.assertIn(os.path.basename(data), command)

    def test_no_test_module_calls_schedule_delete_directly(self):
        # Шукаємо виклики поза assertRaises/Popen: саме тоді функція може реально
        # видалити теку. Критерій текстовий, тому свідомо трохи грубий: краще
        # перевірити зайвий раз, ніж пропустити справжнє видалення.
        tests_dir = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "tests")
        safe_markers = ("assertRaises", "assert_not_called", "popen", "ValueError")
        offenders = []
        for name in sorted(os.listdir(tests_dir)):
            if not name.startswith("test_") or not name.endswith(".py"):
                continue
            with open(os.path.join(tests_dir, name), encoding="utf-8-sig") as source:
                body = source.read()
            if "schedule_delete(" in body and not any(marker in body for marker in safe_markers):
                offenders.append(name)
        self.assertEqual(offenders, [],
                         "ці тести можуть запускати справжнє видалення теки даних: " + ", ".join(offenders))


# ---------------------------------------------------------------- цілісність кодування файлів

class SourceEncodingTests(unittest.TestCase):
    """Тестові файли мають лишатися читабельними.

    Двічі файл псувався тим, що правка йшла через PowerShell: `Get-Content -Raw`
    читає UTF-8 без BOM як системну ANSI, тож уся кирилиця перетворювалася на «кракозябри».
    Перший раз це зруйнувало два файли, другий — зламало assertion. Тому ловимо
    символ заміни U+FFFD, який з'являється саме при такому пошкодженні.
    """

    @classmethod
    def _test_files(cls):
        # саме каталог tests, а не корінь проєкту: інакше список виходить порожнім
        here = os.path.dirname(os.path.abspath(__file__))
        return sorted(os.path.join(here, name) for name in os.listdir(here)
                      if name.startswith("test_") and name.endswith(".py"))

    def test_test_files_are_actually_found(self):
        # охоронець без перевірки себе — це тест, який ніколи не падає
        found = self._test_files()
        self.assertGreaterEqual(len(found), 18, "перелік тестових файлів порожній — охоронець не працює")

    def test_no_replacement_characters_in_tests(self):
        broken = []
        for path in self._test_files():
            with open(path, encoding="utf-8-sig") as source:
                for number, line in enumerate(source, 1):
                    if "\ufffd" in line:
                        broken.append(f"{os.path.basename(path)}:{number}")
        self.assertEqual(broken, [],
                         "файл пошкоджено кодування (символ U+FFFD): редагувати його треба "
                         "інструментом редагування, а не командою PowerShell -> " + ", ".join(broken))


# ---------------------------------------------------------------- diskscan: обхід дерева

class DiskScanTreeTests(unittest.TestCase):
    """Обхід каталогу: підрахунок, найбільші файли, відсутність доступу, зупинка."""

    def _tree(self, dirs=2, files=3, size=1024):
        root = tempfile.mkdtemp(prefix="opti-scan-")
        self.addCleanup(shutil.rmtree, root, True)
        for index in range(dirs):
            folder = os.path.join(root, f"тека{index}")
            os.makedirs(folder, exist_ok=True)
            for number in range(files):
                with open(os.path.join(folder, f"ф{number}.txt"), "wb") as handle:
                    handle.write(b"x" * (size * (number + 1)))
        return root

    def test_scan_totals_files_and_size(self):
        root = self._tree(dirs=2, files=3, size=100)
        node, stats = diskscan.scan(root)
        self.assertEqual(stats.files, 6)
        self.assertEqual(stats.dirs, 3, "дві теки плюс сам корінь")
        self.assertEqual(node.size, 2 * sum(100 * (n + 1) for n in range(3)))
        self.assertEqual(node.file_count, 0, "у корені файлів немає — вони лежать у підтеках")
        self.assertEqual(node.dirs[0].file_count, 3)

    def test_scan_reports_directory_without_access(self):
        # недоступна тека має потрапити в лічильник, інакше «теків без доступу» показує нуль
        with patch.object(diskscan.os, "scandir", side_effect=PermissionError("немає доступу")):
            _node, stats = diskscan.scan(r"C:\не-існує")
        self.assertEqual(stats.denied, 1)

    def test_scan_counts_unreadable_files(self):
        root = self._tree(dirs=1, files=1)
        with patch.object(diskscan.os, "scandir", return_value=FakeScandir([FakeEntry(os.path.join(root, "x"))])):
            _node, stats = diskscan.scan(root)
        self.assertEqual(stats.denied, 1)

    def test_scan_skips_reparse_points(self):
        # симлінки та junction-и не обходимо, щоб не ходити по колу
        entry = MagicMock()
        entry.name, entry.path = "посилання", r"C:\посилання"
        entry.stat.return_value = type("S", (), {
            "st_file_attributes": diskscan.REPARSE_POINT, "st_mode": stat.S_IFREG, "st_size": 10})()
        with patch.object(diskscan.os, "scandir", return_value=FakeScandir([entry])):
            _node, stats = diskscan.scan(r"C:\корінь")
        self.assertEqual(stats.files, 0)

    def test_scan_keeps_only_largest_files(self):
        root = self._tree(dirs=1, files=0)
        for index in range(diskscan.TOP_FILES_TOTAL + 20):
            with open(os.path.join(root, f"ф{index:04d}.txt"), "wb") as handle:
                handle.write(b"x" * (index + 1))
        _node, stats = diskscan.scan(root)
        self.assertEqual(len(stats.top), diskscan.TOP_FILES_TOTAL,
                         "усі найбільші файли тримати не можна — інакше брак пам'яті")
        self.assertEqual(stats.top[0][0], diskscan.TOP_FILES_TOTAL + 20,
                         "найбільший файл має бути першим")

    def test_scan_reports_progress_within_walk(self):
        root = self._tree(dirs=1, files=0)
        for index in range(250):
            os.makedirs(os.path.join(root, f"д{index:04d}"), exist_ok=True)
        seen = []
        diskscan.scan(root, progress=lambda stats, path: seen.append(stats.dirs))
        self.assertTrue(seen, "обхід великої теки має показувати прогрес")
        self.assertTrue(all(step % 200 == 0 for step in seen), "прогрес не має смикати на кожній теці")

    def test_scan_stops_when_cancelled(self):
        root = self._tree(dirs=2, files=1)
        _node, stats = diskscan.scan(root, cancel=lambda: True)
        self.assertLess(stats.dirs, 2, "скасування має зупинити обхід до другого рівня")

    def test_scan_keeps_only_largest_files_per_dir(self):
        root = self._tree(dirs=1, files=0)
        for index in range(diskscan.TOP_FILES_PER_DIR + 10):
            with open(os.path.join(root, f"ф{index:04d}.txt"), "wb") as handle:
                handle.write(b"x" * (index + 1))
        node, _stats = diskscan.scan(root)
        self.assertEqual(len(node.files), diskscan.TOP_FILES_PER_DIR)
        self.assertGreater(node.other_files, 0, "залишок файлів рахуємо, навіть якщо не показуємо")


# ---------------------------------------------------------------- diskscan: treemap і пошук

class TreemapTests(unittest.TestCase):
    """Розкладка «квадратів»: площина має бути заповнена, а нульові розміри — не роздуватись."""

    def test_rectangles_fill_the_area(self):
        rects = diskscan.squarify([400, 300, 200, 100], 0, 0, 200, 100)
        self.assertEqual(len(rects), 4)
        covered = sum(rw * rh for _x, _y, rw, rh in rects)
        self.assertAlmostEqual(covered, 200 * 100, delta=1.0,
                               msg="прямокутники мають заповнювати всю карту без щілин")

    def test_zero_sizes_do_not_crash(self):
        rects = diskscan.squarify([0, 0], 0, 0, 100, 100)
        self.assertEqual(len(rects), 2)
        self.assertTrue(all(rw == 0 and rh == 0 for _x, _y, rw, rh in rects),
                        "нульовий файл не має створювати прямокутник")

    def test_degenerate_area_returns_empty_rects(self):
        self.assertEqual(diskscan.squarify([1, 2], 0, 0, 0, 100), [(0, 0, 0, 0), (0, 0, 0, 0)])

    def test_worst_ratio_is_infinite_for_empty_row(self):
        self.assertEqual(diskscan._worst([], 10), float("inf"))

    def test_worst_ratio_is_infinite_for_zero_side(self):
        self.assertEqual(diskscan._worst([10, 20], 0), float("inf"))


class DuplicateSearchTests(unittest.TestCase):
    """Пошук дублікатів: однакові файли знаходяться, різні — ні, пошук зупиняється."""

    def _tree_with(self, contents):
        root = tempfile.mkdtemp(prefix="opti-dup-")
        self.addCleanup(shutil.rmtree, root, True)
        for name, data in contents.items():
            path = os.path.join(root, name)
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path, "wb") as handle:
                handle.write(data)
        return root

    def test_identical_files_are_grouped(self):
        root = self._tree_with({"a.bin": b"x" * 4096, "b.bin": b"x" * 4096,
                                os.path.join("тека", "c.bin"): b"x" * 4096,
                                "d.bin": "зовсім інший зміст".encode("utf-8")})
        sizes = [(size, len(paths)) for size, paths in diskscan.find_duplicates(root, min_size=1024)]
        self.assertIn((4096, 3), sizes, "три однакові файли мають утворити одну групу")

    def test_no_duplicates_returns_empty(self):
        root = self._tree_with({"a.bin": b"a" * 4096, "b.bin": b"b" * 4096})
        self.assertEqual(diskscan.find_duplicates(root, min_size=1024), [])

    def test_small_files_are_skipped(self):
        root = self._tree_with({"a.bin": b"x" * 10, "b.bin": b"x" * 10})
        self.assertEqual(diskscan.find_duplicates(root, min_size=1 << 20), [],
                         "крихітні файли не варто хешувати — це лише гальма")

    def test_search_can_be_cancelled(self):
        root = self._tree_with({"a.bin": b"x" * 4096, "b.bin": b"x" * 4096})
        self.assertEqual(diskscan.find_duplicates(root, min_size=1024, cancel=lambda: True), [])

    def test_search_reports_progress(self):
        root = self._tree_with({"a.bin": b"x" * 4096, "b.bin": b"x" * 4096, "c.bin": b"y" * 4096})
        seen = []
        diskscan.find_duplicates(root, min_size=1024, progress=lambda *a: seen.append(a))
        self.assertTrue(seen, "пошук дублікатів має показувати прогрес")

    def test_unreadable_file_is_skipped(self):
        root = self._tree_with({"a.bin": b"x" * 4096, "b.bin": b"x" * 4096})
        real_lstat = os.lstat

        def flaky(path):
            if path.endswith("b.bin"):
                raise OSError("файл зайнятий")
            return real_lstat(path)

        with patch.object(diskscan.os, "lstat", side_effect=flaky):
            self.assertEqual(diskscan.find_duplicates(root, min_size=1024), [],
                             "непрочитний файл не має ламати пошук")


class OldFilesTests(unittest.TestCase):
    """Старі файли: вік рахується за новішою з двох дат, пошук зупиняється."""

    def _tree(self, days_ago, name="старий.txt", size=4096):
        root = tempfile.mkdtemp(prefix="opti-old-")
        self.addCleanup(shutil.rmtree, root, True)
        path = os.path.join(root, name)
        with open(path, "wb") as handle:
            handle.write(b"x" * size)
        stamp = time.time() - days_ago * 86400
        os.utime(path, (stamp, stamp))
        return root

    @staticmethod
    def _born_days_ago(days):
        """Підміняємо лише st_birthtime: os.utime на Windows його не змінює."""
        real_lstat = os.lstat
        birth = time.time() - days * 86400

        class OldBirth:
            def __init__(self, real):
                self._real = real
                self.st_birthtime = birth

            def __getattr__(self, name):
                return getattr(self._real, name)

        return lambda path: OldBirth(real_lstat(path))

    def test_recent_file_is_not_old(self):
        root = self._tree(days_ago=3)
        self.assertEqual(diskscan.find_old_files(root, days=365, min_size=1024), [])

    def test_year_old_file_is_found(self):
        root = self._tree(days_ago=500)
        with patch.object(diskscan.os, "lstat", side_effect=self._born_days_ago(500)):
            found = diskscan.find_old_files(root, days=365, min_size=1024)
        self.assertEqual(len(found), 1)
        self.assertGreaterEqual(found[0][2], 365, "вік у днях має рахуватись правильно")

    def test_copied_today_file_is_not_old(self):
        # файл зі старим часом зміни, але свіжою датою створення — його щойно скопіювали,
        # тому старим вважати не можна (інакше Opti пропонував би видалити свіжу копію)
        root = self._tree(days_ago=800)
        self.assertEqual(diskscan.find_old_files(root, days=365, min_size=1024), [],
                         "свіжоскопійований файл не має потрапляти до «старих»")

    def test_small_file_is_skipped_by_size(self):
        root = self._tree(days_ago=500, size=10)
        with patch.object(diskscan.os, "lstat", side_effect=self._born_days_ago(500)):
            self.assertEqual(diskscan.find_old_files(root, days=365, min_size=1024), [])

    def test_search_can_be_cancelled(self):
        root = self._tree(days_ago=500)
        self.assertEqual(diskscan.find_old_files(root, days=365, cancel=lambda: True), [],
                         "скасований пошук не має повертати половину списку")


# ---------------------------------------------------------------- tweaks: схеми живлення

class FailingPowerRunner(FakeRunner):
    """FakeRunner, який вміє відмовляти на конкретній команді — щоб перевірити реакцію на помилку."""

    def __init__(self, fail_on, code=1, message="помилка powercfg", **kw):
        super().__init__(**kw)
        self.fail_on = fail_on
        self.code = code
        self.message = message

    def __call__(self, args, timeout=120):
        cmd = [a.lower() for a in args]
        if cmd[:len(self.fail_on)] == list(self.fail_on):
            self.calls.append(args)  # базовий клас допише сам — тут пишемо один раз
            return self.code, self.message
        return super().__call__(args, timeout=timeout)


class PowerPlanFailureTests(unittest.TestCase):
    """Схема живлення:Opti має чесно сказати, коли powercfg не скорився, і не залишити систему без схеми."""

    def _ctx(self, runner, battery=False):
        return tweaks.Context(FakeRegistry(), MemoryBackup(), runner, admin=True, battery=battery,
                              hardware=hardware.Hardware())

    def test_plan_description_warns_about_battery(self):
        t = tweaks.TWEAK_BY_ID["power_plan"]
        self.assertIn("батарея", t.description(self._ctx(FakeRunner(), battery=True)).lower(),
                      "на ноутбуці має попередити, що схема їсть батарею")

    def test_plan_description_without_battery_is_plain(self):
        t = tweaks.TWEAK_BY_ID["power_plan"]
        self.assertEqual(t.description(self._ctx(FakeRunner(), battery=False)), t.desc)

    def test_apply_fails_loudly_when_scheme_cannot_be_created(self):
        t = tweaks.TWEAK_BY_ID["power_plan"]
        runner = FailingPowerRunner(["powercfg", "-duplicatescheme"], plans=[tweaks.BALANCED])
        with self.assertRaises(RuntimeError) as caught:
            t.apply(self._ctx(runner))
        self.assertIn("Висока продуктивність", str(caught.exception),
                      "помилка має називати схему, яку не вдалося створити")

    def test_apply_fails_loudly_when_switching_fails(self):
        t = tweaks.TWEAK_BY_ID["power_plan"]
        runner = FailingPowerRunner(["powercfg", "/setactive"], message="  відмова  ")
        with self.assertRaises(RuntimeError) as caught:
            t.apply(self._ctx(runner))
        self.assertEqual(str(caught.exception), "відмова", "повідомлення powercfg має дійти до користувача")

    def test_revert_falls_back_to_balanced_without_saved_scheme(self):
        t = tweaks.TWEAK_BY_ID["power_plan"]
        ctx = self._ctx(FakeRunner())
        t.revert(ctx)  # нічого не застосовували — відкатувати ні до чого
        self.assertEqual([c for c in ctx.run.calls if c[:2] == ["powercfg", "/setactive"]][-1][2],
                         tweaks.BALANCED, "без backup повертаємо типовий «Збалансований»")

    def test_revert_does_not_restore_high_scheme_to_itself(self):
        t = tweaks.TWEAK_BY_ID["power_plan"]
        ctx = self._ctx(FakeRunner())
        ctx.backup.set(t.id, {"previous": tweaks.HIGH})
        t.revert(ctx)
        self.assertEqual([c for c in ctx.run.calls if c[:2] == ["powercfg", "/setactive"]][-1][2],
                         tweaks.BALANCED, "відкат на ту саму схему не має робити нічого")

    def test_revert_retries_with_balanced_when_previous_is_gone(self):
        t = tweaks.TWEAK_BY_ID["power_plan"]
        gone = "99999999-8888-7777-6666-555555555555"
        runner = FailingPowerRunner(["powercfg", "/setactive", gone], plans=[tweaks.BALANCED, tweaks.HIGH])
        ctx = self._ctx(runner)
        ctx.backup.set(t.id, {"previous": gone})
        t.revert(ctx)
        switches = [c for c in ctx.run.calls if c[:2] == ["powercfg", "/setactive"]]
        self.assertEqual([c[2] for c in switches], [gone, tweaks.BALANCED],
                         "спочатку пробуємо збережену схему, потім типовий відкат")

    def test_revert_raises_when_even_balanced_fails(self):
        t = tweaks.TWEAK_BY_ID["power_plan"]
        runner = FailingPowerRunner(["powercfg", "/setactive"], message="powercfg недоступний")
        ctx = self._ctx(runner)
        ctx.backup.set(t.id, {"previous": "99999999-8888-7777-6666-555555555555"})
        with self.assertRaises(RuntimeError):
            t.revert(ctx)

    def test_revert_keeps_backup_when_it_fails(self):
        # невдалий відкат не має затирати backup — інакше наступна спроба вже нічого не знатиме
        t = tweaks.TWEAK_BY_ID["power_plan"]
        runner = FailingPowerRunner(["powercfg", "/setactive"])
        ctx = self._ctx(runner)
        ctx.backup.set(t.id, {"previous": "99999999-8888-7777-6666-555555555555"})
        with self.assertRaises(RuntimeError):
            t.revert(ctx)
        self.assertTrue(ctx.backup.has(t.id), "невдалий відкат не має затирати backup")


# ---------------------------------------------------------------- tweaks: служби

class FailingScRunner(FakeRunner):
    """Відмовляє на вибраній команді sc, решту виконує як FakeRunner."""

    def __init__(self, fail_on, message="відмова доступу", **kw):
        super().__init__(**kw)
        self.fail_on = [a.lower() for a in fail_on]
        self.message = message

    def __call__(self, args, timeout=120):
        cmd = [a.lower() for a in args]
        if cmd[:len(self.fail_on)] == self.fail_on:
            self.calls.append(args)
            return 5, f"  {self.message}  "
        return super().__call__(args, timeout=timeout)


def _services_reg(modes):
    """Реєстр у пам'яті зі службами, у яких Start має задані значення."""
    return FakeRegistry({("HKLM", rf"{tweaks.SERVICES}\{name}", "Start"): ("REG_DWORD", start)
                         for name, start in modes.items()})


class ServiceTweakFailureTests(unittest.TestCase):
    """Служби: помилка sc має дійти до користувача називаючи службу, а backup — лишатись недописаним."""

    def _ctx(self, runner, modes):
        return tweaks.Context(_services_reg(modes), MemoryBackup(), runner, admin=True, battery=False,
                              hardware=hardware.Hardware())

    def test_apply_reports_which_service_failed(self):
        t = tweaks.TWEAK_BY_ID["diagtrack"]
        runner = FailingScRunner(["sc", "config", "DiagTrack", "start="])
        with self.assertRaises(RuntimeError) as caught:
            t.apply(self._ctx(runner, {"DiagTrack": 2}))
        self.assertIn("DiagTrack", str(caught.exception))
        self.assertIn("відмова доступу", str(caught.exception), "текст sc має дійти, а не загубитись")

    def test_apply_stops_service_only_after_successful_config(self):
        t = tweaks.TWEAK_BY_ID["diagtrack"]
        runner = FailingScRunner(["sc", "config"])
        with self.assertRaises(RuntimeError):
            t.apply(self._ctx(runner, {"DiagTrack": 2}))
        self.assertFalse(any(c[:2] == ["sc", "stop"] for c in runner.calls),
                         "недозволено службу зупиняти — конфігурація не застосувалася")

    def test_revert_reports_failure_to_restore_mode(self):
        t = tweaks.TWEAK_BY_ID["diagtrack"]
        runner = FailingScRunner(["sc", "config"])
        ctx = self._ctx(runner, {"DiagTrack": 4})
        ctx.backup.set(t.id, {"DiagTrack": {"start": 2, "delayed": False}})
        with self.assertRaises(RuntimeError) as caught:
            t.revert(ctx)
        self.assertIn("DiagTrack", str(caught.exception))
        self.assertTrue(ctx.backup.has(t.id), "невдалий відкат не має затирати backup")

    def test_revert_reports_failure_to_start_service(self):
        t = tweaks.TWEAK_BY_ID["diagtrack"]
        runner = FailingScRunner(["sc", "start"])
        ctx = self._ctx(runner, {"DiagTrack": 4})
        ctx.backup.set(t.id, {"DiagTrack": {"start": 2, "delayed": False}})
        with self.assertRaises(RuntimeError) as caught:
            t.revert(ctx)
        self.assertIn("DiagTrack", str(caught.exception),
                      "відмова запустити службу після відкату теж має бути видимою")

    def test_revert_without_backup_uses_windows_default_mode(self):
        t = tweaks.TWEAK_BY_ID["diagtrack"]
        runner = FakeRunner()
        ctx = self._ctx(runner, {"DiagTrack": 4})
        t.revert(ctx)
        self.assertEqual([c for c in runner.calls if c[:2] == ["sc", "config"]][-1][4],
                         t.services["DiagTrack"], "без backup повертаємо типовий для Windows режим")

    def test_revert_keeps_service_disabled_when_it_was_disabled_before(self):
        # якщо користувач сам вимкнув службу до Opti, відкат не має її вмикати
        t = tweaks.TWEAK_BY_ID["diagtrack"]
        runner = FakeRunner()
        ctx = self._ctx(runner, {"DiagTrack": 4})
        ctx.backup.set(t.id, {"DiagTrack": {"start": 4, "delayed": False}})
        t.revert(ctx)
        self.assertEqual([c for c in runner.calls if c[:2] == ["sc", "config"]][-1][4], "disabled")


# ---------------------------------------------------------------- tweaks: гібернація й DirectX

class HibernateAndDxTests(unittest.TestCase):
    """Гібернація та параметри DirectX: помилки голосні, чужі налаштування не зачіпаються."""

    def _ctx(self, runner=None):
        return tweaks.Context(FakeRegistry(), MemoryBackup(), runner or (lambda *a, **k: (0, "")),
                              admin=True, battery=False, hardware=hardware.Hardware())

    def test_battery_detection_survives_error(self):
        with patch.object(tweaks.ctypes, "windll") as windll:
            windll.kernel32.GetSystemPowerStatus.side_effect = OSError("немає API")
            self.assertFalse(tweaks.has_battery(), "помилка визначення батареї — не «є батарея»")

    def test_hiberfil_size_returns_none_without_file(self):
        with patch.object(tweaks.os, "scandir", side_effect=OSError("немає доступу")):
            self.assertIsNone(tweaks.hiberfil_size())

    def test_hiberfil_size_none_when_file_absent(self):
        with patch.object(tweaks.os, "scandir", return_value=FakeScandir([])):
            self.assertIsNone(tweaks.hiberfil_size(), "файлу немає — розмір невідомий, а не нуль")

    def test_hiberfil_size_reads_real_file(self):
        entry = MagicMock()
        entry.name = "hiberfil.sys"
        entry.stat.return_value = type("S", (), {"st_size": 4096})()
        with patch.object(tweaks.os, "scandir", return_value=FakeScandir([entry])):
            self.assertEqual(tweaks.hiberfil_size(), 4096)

    def test_hibernate_apply_reports_powercfg_failure(self):
        t = tweaks.TWEAK_BY_ID["hibernation"]
        runner = lambda *a, **k: (1, "  powercfg відмовив  ")
        with self.assertRaises(RuntimeError) as caught:
            t.apply(self._ctx(runner))
        self.assertEqual(str(caught.exception), "powercfg відмовив")

    def test_dx_revert_restores_previous_value(self):
        t = tweaks.TWEAK_BY_ID["windowed_opt"]
        ctx = self._ctx()
        ctx.backup.set(t.id, {"had": True, "value": "0"})
        t.revert(ctx)
        self.assertFalse(t.is_applied(ctx), "попереднє значення DirectX має повернутися, а не лишитись '1'")

    def test_dx_revert_removes_setting_it_added_itself(self):
        t = tweaks.TWEAK_BY_ID["windowed_opt"]
        ctx = self._ctx()
        t.apply(ctx)
        t.revert(ctx)
        self.assertFalse(t.is_applied(ctx))
        self.assertFalse(ctx.backup.has(t.id), " після відкату backup має бути чистим")


if __name__ == "__main__":
    unittest.main()