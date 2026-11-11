"""Автотести логіки. Справжній реєстр і системні команди НЕ використовуються."""

import os
import sys
import tempfile
import unittest
import winreg

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from opti import gpu, hardware, startup, tweaks  # noqa: E402
from opti.backup import Backup, MemoryBackup  # noqa: E402
from opti.common import files_word, human  # noqa: E402
from opti.registry import FakeRegistry  # noqa: E402

startup.log = tweaks.log = lambda message: None  # тести не пишуть у справжній журнал


class FakeRunner:
    """Імітує powercfg і sc, записуючи всі виклики."""

    def __init__(self, active=tweaks.BALANCED, plans=(tweaks.BALANCED, tweaks.HIGH)):
        self.active = active
        self.plans = list(plans)
        self.calls = []
        self.services = {}

    def __call__(self, args, timeout=120):
        self.calls.append(args)
        cmd = [a.lower() for a in args]
        if cmd[:2] == ["powercfg", "/getactivescheme"]:
            return 0, f"Power Scheme GUID: {self.active}  (Name)"
        if cmd[:2] == ["powercfg", "/list"]:
            return 0, "\n".join(f"Power Scheme GUID: {g}  (x)" for g in self.plans)
        if cmd[:2] == ["powercfg", "-duplicatescheme"]:
            new = f"{len(self.plans):08x}-2222-3333-4444-555555555555"
            self.plans.append(new)
            return 0, f"Power Scheme GUID: {new}  (copy)"
        if cmd[:2] == ["powercfg", "/delete"]:
            if args[2] in self.plans:
                self.plans.remove(args[2])
            return 0, ""
        if cmd[:2] == ["powercfg", "/setactive"]:
            if args[2] not in self.plans:
                return 1, "not found"
            self.active = args[2]
            return 0, ""
        if cmd[0] == "sc" and cmd[1] == "config":
            self.services[args[2]] = args[4]
            return 0, ""
        return 0, ""


def make_ctx(reg=None, runner=None, admin=True, battery=False, hw=None):
    return tweaks.Context(reg or FakeRegistry(), MemoryBackup(), runner or FakeRunner(),
                          admin=admin, battery=battery, hardware=hw or hardware.Hardware())


class RegTweakTests(unittest.TestCase):
    def test_every_reg_tweak_roundtrip_from_empty_registry(self):
        for t in tweaks.TWEAKS:
            if not isinstance(t, tweaks.RegTweak):
                continue
            with self.subTest(t.id):
                ctx = make_ctx()
                self.assertFalse(t.is_applied(ctx))
                t.apply(ctx)
                self.assertTrue(t.is_applied(ctx))
                t.revert(ctx)
                self.assertFalse(t.is_applied(ctx))
                self.assertEqual(ctx.reg.data, {}, "відкат має прибрати значення, яких не було")
                self.assertFalse(ctx.backup.has(t.id))

    def test_revert_restores_exact_original_values(self):
        for t in tweaks.TWEAKS:
            if not isinstance(t, tweaks.RegTweak):
                continue
            with self.subTest(t.id):
                original = {}
                for i, v in enumerate(t.values):
                    # «нестандартні» початкові значення, відмінні і від on, і від default
                    original[(v.hive, v.key, v.name)] = (v.typ, "777" if v.typ == winreg.REG_SZ else 77 + i)
                reg = FakeRegistry(original)
                before = dict(reg.data)
                ctx = make_ctx(reg)
                t.apply(ctx)
                t.revert(ctx)
                self.assertEqual(reg.data, before)

    def test_revert_without_backup_writes_windows_defaults(self):
        t = tweaks.TWEAK_BY_ID["menu_delay"]
        ctx = make_ctx()
        t.apply(ctx)
        ctx.backup.data.clear()  # наприклад, backup.json видалили
        t.revert(ctx)
        self.assertEqual(ctx.reg.read("HKCU", r"Control Panel\Desktop", "MenuShowDelay"),
                         (winreg.REG_SZ, "400"))

    def test_second_apply_keeps_first_backup(self):
        t = tweaks.TWEAK_BY_ID["transparency"]
        key = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"
        reg = FakeRegistry({("HKCU", key, "EnableTransparency"): (winreg.REG_DWORD, 1)})
        ctx = make_ctx(reg)
        t.apply(ctx)
        t.apply(ctx)
        t.revert(ctx)
        self.assertEqual(reg.read("HKCU", key, "EnableTransparency"), (winreg.REG_DWORD, 1))

    def test_admin_tweaks_unavailable_without_admin(self):
        ctx = make_ctx(admin=False)
        self.assertFalse(tweaks.TWEAK_BY_ID["gpu_scheduling"].available(ctx)[0])
        self.assertTrue(tweaks.TWEAK_BY_ID["menu_delay"].available(ctx)[0])


class UcpdRegTweakTests(unittest.TestCase):
    """Драйвер UCPD (Windows 11 24H2+) блокує прямий запис деяких значень навіть
    адміністратору — твік має переходити на secedit і не плодити фантомні backup-записи."""

    @staticmethod
    def _blocked_registry():
        """Реєстр, у якому запис AllowNewsAndInterests відмовляє (як робить UCPD)."""
        reg = FakeRegistry()
        real_write = reg.write

        def write(hive, key, name, typ, value):
            if hive == "HKLM" and name.lower() == "allownewsandinterests":
                raise PermissionError(5, "Access is denied")
            real_write(hive, key, name, typ, value)

        reg.write = write
        return reg

    def test_widgets_apply_falls_back_to_secedit(self):
        reg = self._blocked_registry()
        runner = FakeRunner()
        ctx = make_ctx(reg, runner=runner)
        tweaks.TWEAK_BY_ID["widgets"].apply(ctx)
        secedit = [c for c in runner.calls if c[0].lower() == "secedit"]
        self.assertEqual(len(secedit), 1, "запис має піти через secedit")
        self.assertIn("/configure", secedit[0])
        self.assertTrue(ctx.backup.has("widgets"), "backup потрібен для відкату")

    def test_widgets_revert_deletes_value(self):
        reg = self._blocked_registry()
        runner = FakeRunner()
        ctx = make_ctx(reg, runner=runner)
        t = tweaks.TWEAK_BY_ID["widgets"]
        t.apply(ctx)
        t.revert(ctx)
        self.assertFalse(ctx.backup.has(t.id))

    def test_failed_apply_leaves_no_backup_entry(self):
        """Осиротілий backup-запис змусив би «відкат» відновлювати значення, яке
        ніколи не змінювалося — тому backup пишуть лише після успішного apply."""
        reg = self._blocked_registry()
        runner = FakeRunner()

        def failing_run(args, timeout=120):
            if args[0].lower() == "secedit":
                return 1, "access denied"
            return runner(args, timeout)

        ctx = tweaks.Context(reg, MemoryBackup(), failing_run, admin=True, battery=False,
                             hardware=hardware.Hardware())
        with self.assertRaises(RuntimeError):
            tweaks.TWEAK_BY_ID["widgets"].apply(ctx)
        self.assertFalse(ctx.backup.has("widgets"))

    def test_partial_failure_rolls_back_written_values(self):
        reg = FakeRegistry({("HKCU", r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                             "AppsUseLightTheme"): (winreg.REG_DWORD, 1)})
        real_write = reg.write

        def write(hive, key, name, typ, value):
            if name == "SystemUsesLightTheme":
                raise PermissionError(5, "Access is denied")
            real_write(hive, key, name, typ, value)

        reg.write = write
        ctx = make_ctx(reg)
        with self.assertRaises(PermissionError):
            tweaks.TWEAK_BY_ID["dark_mode"].apply(ctx)
        self.assertFalse(ctx.backup.has("dark_mode"))
        self.assertEqual(
            reg.read("HKCU", r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                     "AppsUseLightTheme"), (winreg.REG_DWORD, 1),
            "перше значення має бути повернуте після збою другого")


class PowerPlanTests(unittest.TestCase):
    def test_apply_and_revert(self):
        runner = FakeRunner()
        ctx = make_ctx(runner=runner)
        t = tweaks.TWEAK_BY_ID["power_plan"]
        self.assertFalse(t.is_applied(ctx))
        t.apply(ctx)
        self.assertEqual(runner.active, tweaks.HIGH)
        self.assertTrue(t.is_applied(ctx))
        t.revert(ctx)
        self.assertEqual(runner.active, tweaks.BALANCED)

    def test_hidden_high_plan_is_not_duplicated_while_applied(self):
        runner = FakeRunner(plans=[tweaks.BALANCED])
        ctx = make_ctx(runner=runner)
        t = tweaks.TWEAK_BY_ID["power_plan"]
        t.apply(ctx)
        self.assertTrue(t.is_applied(ctx))
        t.apply(ctx)  # повторне застосування не плодить копій
        duplicates = [c for c in runner.calls if c[1] == "-duplicatescheme"]
        self.assertEqual(len(duplicates), 1)

    def test_revert_deletes_created_copy_so_plans_do_not_accumulate(self):
        runner = FakeRunner(plans=[tweaks.BALANCED])
        ctx = make_ctx(runner=runner)
        t = tweaks.TWEAK_BY_ID["power_plan"]
        t.apply(ctx)
        t.revert(ctx)
        t.apply(ctx)
        # відкат видаляє свою копію, тому наступне застосування створює рівно одну нову
        self.assertEqual(len([c for c in runner.calls if c[1] == "-duplicatescheme"]), 2)
        self.assertEqual(len(runner.plans), 2)  # BALANCED + одна жива копія, без накопичення
        self.assertEqual(len([c for c in runner.calls if c[1] == "/delete"]), 1)

    def test_recommended_only_without_battery(self):
        t = tweaks.TWEAK_BY_ID["power_plan"]
        self.assertTrue(t.is_recommended(make_ctx(battery=False)))
        self.assertFalse(t.is_recommended(make_ctx(battery=True)))


class ServiceTests(unittest.TestCase):
    KEY = r"SYSTEM\CurrentControlSet\Services\DiagTrack"

    def test_disable_and_restore_start_mode(self):
        reg = FakeRegistry({("HKLM", self.KEY, "Start"): (winreg.REG_DWORD, 2)})
        runner = FakeRunner()
        ctx = make_ctx(reg, runner)
        t = tweaks.TWEAK_BY_ID["diagtrack"]
        t.apply(ctx)
        self.assertEqual(runner.services["DiagTrack"], "disabled")
        t.revert(ctx)
        self.assertEqual(runner.services["DiagTrack"], "auto")

    def test_missing_service_unavailable(self):
        ok, reason = tweaks.TWEAK_BY_ID["diagtrack"].available(make_ctx())
        self.assertFalse(ok)

    @staticmethod
    def _reg(starts):
        return FakeRegistry({("HKLM", rf"SYSTEM\CurrentControlSet\Services\{s}", "Start"): (winreg.REG_DWORD, v)
                             for s, v in starts.items()})

    def test_group_restores_each_service_and_skips_missing(self):
        # WMPNetworkSvc немає (редакція N), TrkWks був увімкнений, MapsBroker — відкладений автозапуск
        reg = self._reg({"Fax": 3, "RetailDemo": 3, "MapsBroker": 2, "TrkWks": 2})
        reg.write("HKLM", r"SYSTEM\CurrentControlSet\Services\MapsBroker", "DelayedAutostart", winreg.REG_DWORD, 1)
        runner = FakeRunner()
        ctx = make_ctx(reg, runner)
        t = tweaks.TWEAK_BY_ID["svc_rare"]
        t.apply(ctx)
        self.assertEqual(runner.services, {"Fax": "disabled", "RetailDemo": "disabled", "MapsBroker": "disabled",
                                           "TrkWks": "disabled"})
        for s in runner.services:  # FakeRunner не змінює реєстр — робимо це за нього
            reg.write("HKLM", rf"SYSTEM\CurrentControlSet\Services\{s}", "Start", winreg.REG_DWORD, 4)
        self.assertTrue(t.is_applied(ctx))
        t.revert(ctx)
        self.assertEqual(runner.services, {"Fax": "demand", "RetailDemo": "demand", "MapsBroker": "delayed-auto",
                                           "TrkWks": "auto"})
        self.assertFalse(ctx.backup.has(t.id))

    def test_revert_without_backup_uses_windows_defaults(self):
        reg = self._reg({"XblAuthManager": 4, "XblGameSave": 4, "XboxNetApiSvc": 4})
        runner = FakeRunner()
        tweaks.TWEAK_BY_ID["svc_xbox"].revert(make_ctx(reg, runner))
        self.assertEqual(set(runner.services.values()), {"demand"})
        self.assertFalse(any(c[:2] == ["sc", "start"] for c in runner.calls))  # «вручну» — не запускаємо

    def test_old_single_service_backup_format(self):
        reg = self._reg({"DiagTrack": 4})
        runner = FakeRunner()
        ctx = make_ctx(reg, runner)
        ctx.backup.set("diagtrack", {"start": 3, "delayed": False})  # як зберігала версія 2.2
        tweaks.TWEAK_BY_ID["diagtrack"].revert(ctx)
        self.assertEqual(runner.services["DiagTrack"], "demand")

    def test_hardware_dependent_services(self):
        reg = self._reg({"Spooler": 2, "bthserv": 3, "BTAGService": 3, "WbioSrvc": 3})
        cases = [("svc_print", hardware.Hardware(printers=["HP LaserJet"])),
                 ("svc_bluetooth", hardware.Hardware(bluetooth=True)),
                 ("svc_biometric", hardware.Hardware(biometric=True))]
        for tid, hw in cases:
            with self.subTest(tid):
                t = tweaks.TWEAK_BY_ID[tid]
                self.assertTrue(t.available(make_ctx(reg))[0])           # обладнання немає — можна
                self.assertFalse(t.available(make_ctx(reg, hw=hw))[0])   # є — не пропонуємо
                unknown = tweaks.Context(reg, MemoryBackup(), FakeRunner(), admin=True, battery=False, hardware=None)
                self.assertFalse(t.available(unknown)[0])                # не вдалося перевірити — не пропонуємо

    def test_already_disabled_service_can_be_reverted_even_with_hardware(self):
        reg = self._reg({"Spooler": 4})
        t = tweaks.TWEAK_BY_ID["svc_print"]
        self.assertTrue(t.available(make_ctx(reg, hw=hardware.Hardware(printers=["HP"])))[0])

    def test_protected_services_never_touched(self):
        for t in tweaks.TWEAKS:
            if isinstance(t, tweaks.ServiceTweak):
                for s in t.services:
                    self.assertNotIn(s.lower(), tweaks.PROTECTED_SERVICES, f"{t.id}: {s}")


class HardwareTests(unittest.TestCase):
    def test_virtual_printers_ignored(self):
        out = ('{"Printers":[{"Name":"Microsoft Print to PDF","Port":"PORTPROMPT:"},'
               '{"Name":"OneNote (Desktop)","Port":"nul:"},{"Name":"Fax","Port":"SHRFAX:"},'
               '{"Name":"Adobe PDF","Port":"Documents\\\\*.pdf (Adobe PDF)"},'
               '{"Name":"Canon G3010","Port":"USB001"},{"Name":"\\\\\\\\office\\\\HP","Port":"IP_10.0.0.5"}],'
               '"Classes":["Bluetooth","Bluetooth"]}')
        hw = hardware.parse(out)
        self.assertEqual(hw.printers, ["Canon G3010", "\\\\office\\HP"])
        self.assertTrue(hw.bluetooth)
        self.assertFalse(hw.biometric)

    def test_single_items_and_garbage(self):
        hw = hardware.parse('{"Printers":{"Name":"Microsoft XPS Document Writer","Port":"PORTPROMPT:"},'
                            '"Classes":"Biometric"}')
        self.assertEqual(hw.printers, [])
        self.assertTrue(hw.biometric)
        self.assertIsNone(hardware.parse("Get-CimInstance : Generic failure"))


class StartupTests(unittest.TestCase):
    def test_state_bytes(self):
        self.assertTrue(startup.is_enabled_bytes(startup.state_bytes(True)))
        disabled = startup.state_bytes(False, now=0)
        self.assertFalse(startup.is_enabled_bytes(disabled))
        self.assertEqual(len(disabled), 12)
        self.assertTrue(startup.is_enabled_bytes(None))
        self.assertTrue(startup.is_enabled_bytes(b"\x06" + b"\x00" * 11))
        self.assertFalse(startup.is_enabled_bytes(b"\x07" + b"\x00" * 11))

    def test_exe_from_command(self):
        cases = {
            r'"C:\Program Files\App\app.exe" --minimized': r"C:\Program Files\App\app.exe",
            r"C:\Tools\tool.exe /background": r"C:\Tools\tool.exe",
            r"rundll32.exe shell32.dll,Control_RunDLL": "rundll32.exe",
            r'"C:\x\y.exe"': r"C:\x\y.exe",
        }
        for cmd, exe in cases.items():
            self.assertEqual(startup.exe_from_command(cmd), exe)

    def test_list_and_toggle(self):
        reg = FakeRegistry({("HKCU", startup.RUN, "MyApp"): (winreg.REG_SZ, r'"C:\nope\my.exe" -x')})
        items = [i for i in startup.list_items(reg, with_details=False) if i.name == "MyApp"]
        self.assertEqual(len(items), 1)
        item = items[0]
        self.assertTrue(item.enabled)
        self.assertFalse(item.exists)
        startup.set_enabled(reg, item, False)
        again = [i for i in startup.list_items(reg, with_details=False) if i.name == "MyApp"][0]
        self.assertFalse(again.enabled)
        startup.set_enabled(reg, again, True)
        self.assertTrue([i for i in startup.list_items(reg, False) if i.name == "MyApp"][0].enabled)


class BackupAndFormatTests(unittest.TestCase):
    def test_backup_file_roundtrip_with_bytes(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "b.json")
            b = Backup(path)
            b.set("x", [{"value": tweaks.encode(b"\x01\x02")}])
            again = Backup(path)
            self.assertEqual(tweaks.decode(again.get("x")[0]["value"]), b"\x01\x02")

    def test_formatting(self):
        self.assertEqual(human(0), "0 Б")
        self.assertEqual(human(1536), "1.5 КБ")
        self.assertEqual([files_word(n) for n in (1, 2, 5, 11, 21, 22, 112)],
                         ["файл", "файли", "файлів", "файлів", "файл", "файли", "файлів"])


class GpuTests(unittest.TestCase):
    def test_state_and_log(self):
        with tempfile.TemporaryDirectory() as d:
            state = os.path.join(d, "s.json")
            self.assertIsNone(gpu.read_state(state))
            with open(state, "w", encoding="utf-8-sig") as f:  # PowerShell пише UTF-8 з BOM
                f.write('{"enabled": true, "delay": 20, "updated": "x"}')
            self.assertEqual(gpu.read_state(state), {"enabled": True, "delay": 20})
            log = os.path.join(d, "l.log")
            with open(log, "w", encoding="utf-8-sig") as f:
                f.write("a\nb\n\nc\n")
            self.assertEqual(gpu.last_log_lines(5, log), ["a", "b", "c"])

    def test_script_params(self):
        p = gpu.script_params("Enable", 15)
        self.assertIn("-Action Enable", p)
        self.assertIn("-Delay 15", p)
        self.assertIn(gpu.SCRIPT, p)
        self.assertTrue(os.path.isfile(gpu.SCRIPT))


if __name__ == "__main__":
    unittest.main()
