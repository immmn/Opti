"""Автотести логіки версії 2.3 («Нова Windows»). Система не змінюється: лише розбір даних і побудова команд."""

import json
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

import winreg  # noqa: E402

from opti import apps, appx, drivers, installer, licensing, sysinfo, tweaks  # noqa: E402
from opti.backup import MemoryBackup  # noqa: E402
from opti.registry import FakeRegistry  # noqa: E402

licensing.log = apps.log = appx.log = installer.log = tweaks.log = lambda message: None


class LicensingTests(unittest.TestCase):
    OUT = ('{"Products":[{"App":"55c92734-d682-4d71-983e-d6ec3f16059f","Name":"Windows(R), Professional edition",'
           '"Desc":"Windows(R) Operating System, RETAIL channel","Status":1,"Key":"3V66T","Grace":0},'
           '{"App":"0ff1ce15-a989-479d-af46-f275c6370663","Name":"Office 16, Office16StandardVL_Volume edition",'
           '"Desc":"Office 16, VOLUME channel","Status":5,"Key":"DRTFM","Grace":0}],'
           '"Oa3":"","Oa3Desc":"","C2R":"","M365":false}')

    def test_parse_windows_and_office(self):
        lic = licensing.parse(self.OUT)
        self.assertEqual(lic.windows.name, "Windows Professional")
        self.assertTrue(lic.windows.activated)
        self.assertEqual(lic.windows.channel, "роздрібна")
        self.assertEqual(len(lic.office), 1)
        office = lic.office[0]
        self.assertEqual(office.name, "Office 16 StandardVL")
        self.assertFalse(office.activated)
        self.assertTrue(office.volume)
        self.assertEqual(lic.bios_key, "")

    def test_parse_single_product_oem_and_grace(self):
        out = ('{"Products":{"App":"55C92734-D682-4D71-983E-D6EC3F16059F","Name":"Windows(R), Core edition",'
               '"Desc":"Windows(R) Operating System, OEM_DM channel","Status":2,"Key":"8HVX7","Grace":43200},'
               '"Oa3":"ABCDE","Oa3Desc":"[4.0] Core OEM:DM","C2R":"","M365":true}')
        lic = licensing.parse(out)
        self.assertEqual(lic.windows.name, "Windows Core")
        self.assertIn("OEM", lic.windows.channel)
        self.assertEqual(lic.windows.status_text, "пробний період, лишилося 30 дн.")
        self.assertEqual(lic.bios_key, "ABCDE")
        self.assertTrue(lic.m365)

    def test_parse_garbage(self):
        self.assertIsNone(licensing.parse("Get-CimInstance : Access denied"))

    def test_normalize_key(self):
        self.assertEqual(licensing.normalize_key(" abcde fghij-klmno—pqrst uvwx1 "), "ABCDE-FGHIJ-KLMNO-PQRST-UVWX1")
        self.assertIsNone(licensing.normalize_key("ABCDE-FGHIJ"))
        self.assertIsNone(licensing.normalize_key("ABCDE-FGHIJ-KLMNO-PQRST-UVW'1"))

    def test_activation_script_only_accepts_valid_keys(self):
        script = licensing.activation_script("ABCDE-FGHIJ-KLMNO-PQRST-UVWX1")
        self.assertIn("$k = 'ABCDE-FGHIJ-KLMNO-PQRST-UVWX1';", script)
        self.assertIn(licensing.WINDOWS_APP, script)
        with self.assertRaises(ValueError):
            licensing.activation_script("x'; Remove-Item C:\\ -Recurse; '")
        self.assertIn("OA3xOriginalProductKey", licensing.activation_script(None))


class DriversTests(unittest.TestCase):
    @staticmethod
    def report(**kw):
        data = {"Problems": [], "Gpus": [], "BoardVendor": "ASUSTeK COMPUTER INC.", "Board": "PRIME B660M-K D4",
                "Vendor": "ASUSTeK COMPUTER INC.", "Model": "System Product Name", "Family": "To be filled by O.E.M.",
                "Type": 1, "Cpu": "GenuineIntel"}
        data.update(kw)
        return drivers.parse(json.dumps(data))

    def test_custom_pc_uses_motherboard(self):
        r = self.report()
        self.assertEqual(r.machine, ("ASUSTeK COMPUTER INC.", "PRIME B660M-K D4", True))
        titles = [link.title for link in drivers.links(r)]
        self.assertIn("Драйвери материнської плати: ASUS PRIME B660M-K D4", titles)

    def test_lenovo_laptop_uses_family_name(self):
        r = self.report(Vendor="LENOVO", Model="82JW", Family="IdeaPad Gaming 3 15ACH6", Type=2, Cpu="AuthenticAMD")
        self.assertEqual(r.machine, ("LENOVO", "IdeaPad Gaming 3 15ACH6", False))
        links = drivers.links(r)
        self.assertTrue(any(link.url.startswith("https://pcsupport.lenovo.com") for link in links))
        self.assertFalse(any("чипсету" in link.title for link in links))  # ноутбук — усе з сайту виробника

    def test_missing_driver_and_basic_display(self):
        r = self.report(Problems=[{"Name": "PCI Device", "Class": "", "Code": 28, "Id": "PCI\\VEN_10EC"},
                                  {"Name": "TAP adapter", "Class": "Net", "Code": 22, "Id": "tap0901"}],
                        Gpus={"Name": "Microsoft Basic Display Adapter",
                              "Id": "PCI\\VEN_10DE&DEV_2882\\4&2E6F", "Version": "10.0.26100.1", "Date": ""})
        self.assertEqual([d.name for d in r.missing], ["PCI Device"])  # вимкнений вручну — не проблема
        first = drivers.links(r)[0]
        self.assertTrue(first.urgent)
        self.assertIn("NVIDIA", first.title)

    def test_nvidia_version_and_unknown_vendor(self):
        g = drivers.Gpu("NVIDIA GeForce RTX 4060", "PCI\\VEN_10DE&DEV_2882", "32.0.16.1714", "2026-09-17")
        self.assertEqual(g.friendly_version, "617.14")
        r = self.report(Vendor="Contoso", Model="Box 5", BoardVendor="Contoso", Board="X1")
        link = next(link for link in drivers.links(r) if "Contoso" in link.title)
        self.assertTrue(link.url.startswith("https://www.bing.com/search?q=Contoso+Box+5"))

    def test_parse_garbage(self):
        self.assertIsNone(drivers.parse("Access denied"))


class AppsTests(unittest.TestCase):
    def test_parse_export(self):
        text = ('{"Sources":[{"Packages":[{"PackageIdentifier":"7zip.7zip"},{"PackageIdentifier":"Git.Git"}],'
                '"SourceDetails":{"Name":"winget"}}]}')
        self.assertEqual(apps.parse_export(text), {"7zip.7zip", "git.git"})
        self.assertEqual(apps.parse_export("not json"), set())

    def test_explain_codes(self):
        self.assertEqual(apps.explain(0, ""), (True, "встановлено"))
        self.assertTrue(apps.explain(0x8A150061, "")[0])
        self.assertTrue(apps.explain(-1978335135, "")[0])  # той самий код зі знаком
        ok, text = apps.explain(0x8A150014, "")
        self.assertFalse(ok)
        self.assertIn("не знайдено", text)
        ok, text = apps.explain(1, "Downloading\n  ██████▒▒▒  \nInstaller failed with exit code: 1603\n")
        self.assertIn("1603", text)

    def test_install_many_uses_exact_silent_and_reports_progress(self):
        calls, seen = [], []

        def runner(args, timeout=120):
            calls.append(args)
            return (0, "") if args[3] == "Valve.Steam" else (0x8A150014, "")
        original, apps.winget_path = apps.winget_path, lambda: "winget.exe"
        try:
            results = apps.install_many(["Valve.Steam", "Nope.Nope"], lambda i, pid: seen.append(pid), runner)
        finally:
            apps.winget_path = original
        self.assertEqual([r[1] for r in results], [True, False])
        self.assertEqual(seen, ["Valve.Steam", "Nope.Nope"])
        for flag in ("--exact", "--silent", "--accept-package-agreements", "--source"):
            self.assertIn(flag, calls[0])

    def test_detect_by_windows_programs_store_and_files(self):
        names = {"Google Chrome", "Discord", "Microsoft Visual C++ v14 Redistributable (x64) - 14.51.36247", "Git",
                 "GitHub Desktop", "Steam App 730", "Counter-Strike 2", "Vivaldi"}
        with tempfile.TemporaryDirectory() as windows:
            os.makedirs(os.path.join(windows, "System32"))
            open(os.path.join(windows, "System32", "d3dx9_43.dll"), "wb").close()
            found = apps.match(names, ["TelegramMessengerLLP.TelegramDesktop", "Microsoft.Paint"], windows)
        self.assertEqual(found, {"google.chrome", "discord.discord", "microsoft.vcredist.2015+.x64", "git.git",
                                 "telegram.telegramdesktop", "microsoft.directx", "vivaldi.vivaldi"})
        # «Steam App 730» — гра зі Steam, а не сам Steam; «GitHub Desktop» — не Git

    def test_display_names_from_all_uninstall_keys(self):
        reg = FakeRegistry()
        for hive, key in apps.UNINSTALL_KEYS:
            reg.write(hive, key + "\\" + hive + "App", "DisplayName", winreg.REG_SZ, f"{hive} Program")
        reg.write("HKLM", apps.UNINSTALL_KEYS[0][1] + r"\NoName", "UninstallString", winreg.REG_SZ, "x")
        self.assertEqual(apps.display_names(reg), {"HKLM Program", "HKCU Program"})

    def test_every_catalog_app_can_be_detected(self):
        rules = {k.lower() for k in (*apps.DISPLAY_NAMES, *apps.FILES)}
        for pid in apps.APP_BY_ID:
            self.assertIn(pid, rules)

    def test_catalog_ids_unique(self):
        ids = [pid.lower() for _, _, _, items in apps.CATALOG for pid, _, _ in items]
        self.assertEqual(len(ids), len(set(ids)))


class AppxTests(unittest.TestCase):
    def test_match_only_listed_and_never_protected(self):
        packages = [("Microsoft.BingNews", "Microsoft.BingNews_1_x64__8wekyb3d8bbwe"),
                    ("king.com.CandyCrushSaga", "king.com.CandyCrushSaga_1_x86__kgqvnymyfvs32"),
                    ("Microsoft.WindowsStore", "Microsoft.WindowsStore_1_x64__8wekyb3d8bbwe"),
                    ("Microsoft.Windows.Photos", "Microsoft.Windows.Photos_1_x64__8wekyb3d8bbwe"),
                    ("Microsoft.XboxGamingOverlay", "Microsoft.XboxGamingOverlay_1_x64__8wekyb3d8bbwe")]
        found = appx.match(packages)
        self.assertEqual([a.package for a in found], ["Microsoft.BingNews", "king.com.CandyCrushSaga"])

    def test_builtin_list_has_no_protected_packages(self):
        for pattern, title, *_ in appx.BUILTIN:
            self.assertFalse(appx.is_protected(pattern.replace("*", "x")), title)

    def test_remove_script_rejects_quotes(self):
        self.assertIn("Remove-AppxPackage", appx.remove_script(["Microsoft.BingNews_1_x64__8wekyb3d8bbwe"]))
        self.assertNotIn("AllUsers", appx.remove_script(["A_1"]))  # лише поточний користувач
        with self.assertRaises(ValueError):
            appx.remove_script(["x'; Remove-Item C:\\ -Recurse; '"])


class FreshInstallTests(unittest.TestCase):
    KEY = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"
    NOW = 1_800_000_000

    def reg(self, days_ago, updated=False):
        reg = FakeRegistry({("HKLM", self.KEY, "InstallDate"): (winreg.REG_DWORD, self.NOW - days_ago * 86400)})
        reg.write("HKLM", r"SYSTEM\Setup\Pid", "x", winreg.REG_SZ, "1")
        if updated:
            reg.write("HKLM", r"SYSTEM\Setup\Source OS (Updated on 9/1/2026 10:00:00)", "InstallDate",
                      winreg.REG_DWORD, 1)
        return reg

    def test_fresh_old_and_updated(self):
        self.assertEqual(sysinfo.fresh_install_days(self.reg(3), self.NOW), 3)
        self.assertIsNone(sysinfo.fresh_install_days(self.reg(40), self.NOW))
        self.assertIsNone(sysinfo.fresh_install_days(self.reg(3, updated=True), self.NOW))  # велике оновлення
        self.assertIsNone(sysinfo.fresh_install_days(FakeRegistry(), self.NOW))

    def test_recommendation_points_to_setup(self):
        info = sysinfo.SystemInfo(uptime=60, ram_total=16 * sysinfo.GB, fresh_days=2)
        level, text, page = sysinfo.recommendations(info)[0]
        self.assertEqual(page, "drivers")
        self.assertIn("2 дні тому", text)

    def test_fake_registry_subkeys(self):
        reg = self.reg(1, updated=True)
        self.assertEqual(reg.subkeys("HKLM", r"SYSTEM\Setup"), ["pid", "source os (updated on 9/1/2026 10:00:00)"])


class RecommendationsTests(unittest.TestCase):
    """Поради на головному екрані: кожна реальна ситуація має дати свою пораду й вести на свою сторінку."""

    def _info(self, **kw):
        kw.setdefault("uptime", 60)
        kw.setdefault("ram_total", 16 * sysinfo.GB)
        kw.setdefault("ram_used_pct", 50)
        return sysinfo.SystemInfo(**kw)

    @staticmethod
    def _find(recs, needle):
        """Знайти пораду за фрагментом тексту."""
        for level, text, page in recs:
            if needle in text:
                return level, text, page
        raise AssertionError(f"немає поради з «{needle}»: {[r[1] for r in recs]}")

    def test_healthy_system_gets_ok(self):
        level, _text, page = sysinfo.recommendations(self._info())[0]
        self.assertEqual(level, "ok")
        self.assertIsNone(page)

    def test_low_free_space_points_to_cleaner(self):
        drive = sysinfo.Drive("C", "Windows", 100 * sysinfo.GB, 2 * sysinfo.GB)
        recs = sysinfo.recommendations(self._info(drives=[drive]))
        self.assertEqual(self._find(recs, "очистіть сміття")[2], "cleaner")

    def test_low_free_ratio_flags_even_with_many_gigabytes(self):
        # 500 ГБ, з них вільно 20 ГБ — гігабайтів багато, але відсоток критичний
        drive = sysinfo.Drive("D", "Ігри", 500 * sysinfo.GB, 20 * sysinfo.GB)
        recs = sysinfo.recommendations(self._info(drives=[drive]))
        self.assertIn("D", self._find(recs, "очистіть сміття")[1])

    def test_hdd_system_drive_suggests_ssd(self):
        drive = sysinfo.Drive("C", "Windows", 100 * sysinfo.GB, 50 * sysinfo.GB, media="HDD")
        recs = sysinfo.recommendations(self._info(drives=[drive]))
        self.assertIn("SSD", self._find(recs, "Перехід на SSD")[1])

    def test_ssd_system_drive_has_no_ssd_advice(self):
        drive = sysinfo.Drive("C", "Windows", 100 * sysinfo.GB, 50 * sysinfo.GB, media="NVMe SSD")
        recs = sysinfo.recommendations(self._info(drives=[drive]))
        self.assertEqual(recs[0][0], "ok", "на SSD порада про перехід на SSD зайва")

    def test_many_startup_programs_point_to_startup_page(self):
        recs = sysinfo.recommendations(self._info(), startup_enabled=27)
        self.assertEqual(self._find(recs, "автозапуску")[2], "startup")

    def test_few_startup_programs_are_not_warned_about(self):
        recs = sysinfo.recommendations(self._info(), startup_enabled=4)
        self.assertEqual(recs[0][0], "ok")

    def test_pending_tweaks_point_to_tweaks_page(self):
        recs = sysinfo.recommendations(self._info(), pending_tweaks=6)
        self.assertEqual(self._find(recs, "рекомендованих оптимізацій")[2], "tweaks")

    def test_zero_pending_tweaks_says_nothing(self):
        recs = sysinfo.recommendations(self._info(), pending_tweaks=0)
        self.assertEqual(recs[0][0], "ok")

    def test_long_uptime_asks_for_restart(self):
        recs = sysinfo.recommendations(self._info(uptime=20 * 86400))
        self.assertIn("Перезавантаження", self._find(recs, "без перезавантаження")[1])

    def test_high_ram_usage_points_to_startup_page(self):
        recs = sysinfo.recommendations(self._info(ram_used_pct=91))
        self.assertEqual(self._find(recs, "Пам'ять заповнена")[2], "startup")

    def test_small_ram_is_info_not_warning(self):
        recs = sysinfo.recommendations(self._info(ram_total=4 * sysinfo.GB))
        level, text, _page = self._find(recs, "Встановлено")
        self.assertEqual(level, "info", "мало пам'яті — це не аварія, а порада")

    def test_power_saver_points_to_tweaks_page(self):
        recs = sysinfo.recommendations(self._info(power_guid=sysinfo.POWER_SAVER))
        self.assertEqual(self._find(recs, "Економія енергії")[2], "tweaks")

    def test_fresh_install_advice_comes_first(self):
        # на щойно встановленій Windows з чого почати — це перше, що бачить користувач
        recs = sysinfo.recommendations(self._info(fresh_days=0), startup_enabled=30)
        self.assertEqual(recs[0][2], "drivers")
        self.assertIn("сьогодні", recs[0][1])

    def test_fresh_install_days_are_pluralized(self):
        for days, expected in ((1, "1 день"), (2, "2 дні"), (5, "5 днів"), (21, "21 день")):
            recs = sysinfo.recommendations(self._info(fresh_days=days))
            self.assertIn(expected, recs[0][1])


class InstallerTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.saved = installer.INSTALL_DIR, installer.INSTALLED_EXE
        installer.INSTALL_DIR = os.path.join(self.tmp.name, "Programs", "Opti")
        installer.INSTALLED_EXE = os.path.join(installer.INSTALL_DIR, "Opti.exe")
        self.source = os.path.join(self.tmp.name, "Downloads", "Opti.exe")
        os.makedirs(os.path.dirname(self.source))
        with open(self.source, "wb") as f:
            f.write(b"MZ" + b"0" * 4096)
        self.scripts = []

    def tearDown(self):
        installer.INSTALL_DIR, installer.INSTALLED_EXE = self.saved
        self.tmp.cleanup()

    def runner(self, script, timeout=120):
        self.scripts.append(script)
        return 0, ""

    def test_install_and_uninstall_roundtrip(self):
        reg = FakeRegistry()
        reg.write("HKCU", installer.RUN_KEY, "Opti", winreg.REG_SZ, f'"{self.source}" --tray')
        ok, _ = installer.install(reg, desktop=True, source=self.source, runner=self.runner)
        self.assertTrue(ok)
        self.assertTrue(os.path.isfile(installer.INSTALLED_EXE))
        self.assertTrue(installer.is_installed(reg))
        self.assertEqual(reg.read("HKCU", installer.UNINSTALL_KEY, "UninstallString")[1],
                         f'"{installer.INSTALLED_EXE}" --uninstall')
        self.assertIn(installer.INSTALLED_EXE, reg.read("HKCU", installer.RUN_KEY, "Opti")[1])  # автозапуск
        self.assertIn("$desk", self.scripts[0].split("foreach")[1])
        installer.uninstall(reg, runner=self.runner, remove_files=False)
        self.assertFalse(installer.is_installed(reg))
        self.assertIsNone(reg.read("HKCU", installer.RUN_KEY, "Opti"))
        self.assertIn("Remove-Item", self.scripts[-1])

    def test_reinstall_over_existing_copy(self):
        reg = FakeRegistry()
        installer.install(reg, desktop=False, source=self.source, runner=self.runner)
        self.assertNotIn("$desk)", self.scripts[0])
        installer.install(reg, desktop=False, source=self.source, runner=self.runner)  # оновлення поверх
        self.assertTrue(os.path.isfile(installer.INSTALLED_EXE))

    def test_schedule_delete_refuses_foreign_paths(self):
        with self.assertRaises(ValueError):
            installer.schedule_delete(self.tmp.name)
        with self.assertRaises(ValueError):
            installer.schedule_delete("C:\\Windows")


class AppliedByOptiTests(unittest.TestCase):
    def test_backup_or_history_and_still_applied(self):
        key = r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo"
        reg = FakeRegistry({("HKCU", key, "Enabled"): (winreg.REG_DWORD, 0),
                            ("HKCU", r"Control Panel\Desktop", "MenuShowDelay"): (winreg.REG_SZ, "100")})
        ctx = tweaks.Context(reg, MemoryBackup(), lambda *a, **k: (0, ""), admin=True, battery=False,
                             hardware=None)
        events = [{"kind": "tweak_on", "data": {"tweak": "ad_id"}},
                  {"kind": "tweak_on", "data": {"tweak": "menu_delay"}},
                  {"kind": "tweak_off", "data": {"tweak": "menu_delay"}}]
        ids = [t.id for t in tweaks.applied_by_opti(ctx, events)]
        self.assertEqual(ids, ["ad_id"])  # menu_delay діє, але останнім Opti його відкотив — користувач зробив сам
        ctx.backup.set("menu_delay", [])
        self.assertIn("menu_delay", [t.id for t in tweaks.applied_by_opti(ctx, events)])


class SetupWindowTests(unittest.TestCase):
    def test_screens_build_without_installing(self):
        import tkinter as tk
        import opti_setup
        calls = []
        original = installer.install
        installer.install = lambda *a, **k: calls.append(a) or (True, "")
        root = tk.Tk()
        root.withdraw()
        try:
            win = opti_setup.SetupWindow(root, source=__file__)
            self.assertIn(win.install_btn.text, ("Встановити", "Оновити", "Перевстановити"))
            win.show_done(False, "Ярлики не створено", launch=False)
            win.show_done(None, "Немає місця", launch=False)
            root.update()
        finally:
            installer.install = original
            root.destroy()
            from opti.ui import gfx
            gfx._cache.clear()  # картинки прив'язані до цього вікна Tk — іншим тестам вони не годяться
        self.assertEqual(calls, [])  # жодного встановлення


if __name__ == "__main__":
    unittest.main()
