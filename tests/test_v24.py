"""Автотести логіки версії 2.4 («Налаштування ПК»). Справжні реєстр, монітори й файли не змінюються."""

import os
import sys
import tempfile
import unittest
import winreg

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from opti import apps, audio, cursors, display, drivers, security, tweaks  # noqa: E402
from opti.backup import MemoryBackup  # noqa: E402
from opti.registry import FakeRegistry  # noqa: E402

apps.log = audio.log = cursors.log = tweaks.log = lambda message: None
cursors._notify = lambda: None  # не розсилати Windows повідомлення про зміну курсорів


def ctx(reg=None, build=None):
    return tweaks.Context(reg or FakeRegistry(), MemoryBackup(), lambda *a, **k: (0, ""), admin=True, battery=False,
                          hardware=None, build=build)


class WindowsVersionTests(unittest.TestCase):
    def test_win11_only_tweaks_unavailable_on_win10(self):
        win10 = ctx(build=19045)
        for tid in ("classic_menu", "widgets", "windowed_opt"):
            ok, reason = tweaks.TWEAK_BY_ID[tid].available(win10)
            self.assertFalse(ok, tid)
            self.assertEqual(reason, "лише для Windows 11")
        self.assertTrue(tweaks.TWEAK_BY_ID["classic_menu"].available(ctx(build=26200))[0])

    def test_build_read_from_registry_or_assumed_newest(self):
        reg = FakeRegistry({("HKLM", r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber"):
                            (winreg.REG_SZ, "19045")})
        self.assertEqual(tweaks.windows_build(reg), 19045)
        self.assertEqual(tweaks.windows_build(FakeRegistry()), 99999)


class DxTweakTests(unittest.TestCase):
    def test_keeps_other_directx_settings(self):
        reg = FakeRegistry({("HKCU", tweaks.DX_KEY, tweaks.DX_VALUE): (winreg.REG_SZ, "AutoHDREnable=1;VRROptimizeEnable=0;")})
        c = ctx(reg)
        t = tweaks.TWEAK_BY_ID["windowed_opt"]
        self.assertFalse(t.is_applied(c))
        t.apply(c)
        value = reg.read("HKCU", tweaks.DX_KEY, tweaks.DX_VALUE)[1]
        self.assertEqual(tweaks.parse_dx(value), {"AutoHDREnable": "1", "VRROptimizeEnable": "0",
                                                  "SwapEffectUpgradeEnable": "1"})
        self.assertTrue(t.is_applied(c))
        t.revert(c)
        self.assertEqual(reg.read("HKCU", tweaks.DX_KEY, tweaks.DX_VALUE)[1], "AutoHDREnable=1;VRROptimizeEnable=0;")

    def test_revert_removes_value_when_it_was_absent(self):
        reg = FakeRegistry()
        c = ctx(reg)
        t = tweaks.TWEAK_BY_ID["windowed_opt"]
        t.apply(c)
        t.revert(c)
        self.assertIsNone(reg.read("HKCU", tweaks.DX_KEY, tweaks.DX_VALUE))


class AppsSetsTests(unittest.TestCase):
    def test_sets_only_use_catalog_apps(self):
        for key, name, *_, ids in apps.SETS:
            for pid in ids:
                self.assertIn(pid.lower(), apps.APP_BY_ID, f"{name}: {pid}")

    def test_my_programs_roundtrip_in_winget_format(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "Мої програми.json")
            n = apps.export_list({"google.chrome", "discord.discord", "some.other"}, path, "PC")
            self.assertEqual(n, 3)
            ids = apps.import_list(path)
            self.assertIn("Google.Chrome", ids)  # каталожне написання
            self.assertIn("some.other", ids)     # не з каталогу теж зберігається
            with open(path, encoding="utf-8") as f:
                self.assertEqual(apps.parse_export(f.read()), {"google.chrome", "discord.discord", "some.other"})


class DisplayTests(unittest.TestCase):
    def test_low_refresh_and_native(self):
        m = display.Monitor("\\\\.\\DISPLAY1", "Test", "HDMI", 1600, 900, 60,
                            [(1600, 900, 60), (1600, 900, 144), (1920, 1080, 60), (1920, 1080, 144)])
        self.assertTrue(m.low_refresh)
        self.assertEqual(m.max_hz, 144)
        self.assertTrue(m.not_native)
        self.assertEqual(display.best_mode(m), (1920, 1080, 144))
        ok = display.Monitor("x", width=1920, height=1080, hz=144, modes=[(1920, 1080, 60), (1920, 1080, 144)])
        self.assertFalse(ok.low_refresh or ok.not_native)
        office = display.Monitor("x", width=1920, height=1080, hz=60, modes=[(1920, 1080, 59), (1920, 1080, 60)])
        self.assertFalse(office.low_refresh)  # 59/60 Гц — не проблема


class GpuTipsTests(unittest.TestCase):
    def test_tips_match_the_graphics_card(self):
        from opti.ui.page_display import gpu_tips
        nvidia = [drivers.Gpu("NVIDIA GeForce RTX 4060", "PCI\\VEN_10DE&DEV_2882", "32.0.16.1714", "")]
        hdmi = [display.Monitor("x", connection="HDMI")]
        titles = [t[0] for t in gpu_tips(nvidia, hdmi)]
        self.assertIn("NVIDIA Smooth Motion", titles)
        self.assertIn("Бліді кольори через HDMI?", titles)
        self.assertNotIn("AMD Fluid Motion Frames", titles)
        amd = [drivers.Gpu("AMD Radeon RX 7800 XT", "PCI\\VEN_1002&DEV_747E", "31.0", "")]
        titles = [t[0] for t in gpu_tips(amd, [])]
        self.assertIn("AMD Fluid Motion Frames", titles)
        self.assertNotIn("NVIDIA Smooth Motion", titles)
        self.assertIn("Обережно з «чарівними» фільтрами", titles)  # попередження про античити — завжди


class AudioTests(unittest.TestCase):
    def test_apply_switch_and_disable_restores_user_config(self):
        with tempfile.TemporaryDirectory() as folder:
            with open(os.path.join(folder, audio.CONFIG_FILE), "w", encoding="utf-8") as f:
                f.write("Include: peace.txt\n")
            self.assertIsNone(audio.current(folder))
            self.assertTrue(audio.apply(folder, "steps", True, os.path.join(folder, "stage")))
            self.assertEqual(audio.current(folder), "steps")
            self.assertTrue(audio.apply(folder, "bass", True, os.path.join(folder, "stage")))
            self.assertEqual(audio.current(folder), "bass")
            with open(os.path.join(folder, audio.BACKUP_FILE), encoding="utf-8") as f:
                self.assertEqual(f.read(), "Include: peace.txt\n")  # копія — від користувача, не від Opti
            self.assertTrue(audio.disable(folder, True, os.path.join(folder, "stage")))
            self.assertIsNone(audio.current(folder))
            with open(os.path.join(folder, audio.CONFIG_FILE), encoding="utf-8") as f:
                self.assertEqual(f.read(), "Include: peace.txt\n")

    def test_presets_never_boost_without_preamp(self):
        for key, name, _, filters in audio.PRESETS:
            gains = [float(x.split("Gain ")[1].split(" dB")[0]) for x in filters.splitlines() if "Gain" in x]
            preamp = float(filters.split("Preamp: ")[1].split(" dB")[0])
            self.assertLessEqual(max([0] + gains) + preamp, 0.5, name)  # без перевантаження (хрипу)


class CursorTests(unittest.TestCase):
    def test_install_and_restore_previous(self):
        reg = FakeRegistry({("HKCU", cursors.KEY, ""): (winreg.REG_SZ, "Windows Default"),
                            ("HKCU", cursors.KEY, "Arrow"): (winreg.REG_EXPAND_SZ, r"%SystemRoot%\cursors\aero_arrow.cur")})
        backup = MemoryBackup()
        cursors.install(reg, backup, "w11_dark", copy=False)
        self.assertEqual(cursors.current(reg), "w11_dark")
        self.assertTrue(reg.read("HKCU", cursors.KEY, "Arrow")[1].endswith(os.path.join("w11_dark", "arrow.cur")))
        cursors.install(reg, backup, "w11_light", copy=False)  # перемикання не перезаписує початкову копію
        cursors.restore(reg, backup)
        self.assertEqual(reg.read("HKCU", cursors.KEY, "")[1], "Windows Default")
        self.assertEqual(reg.read("HKCU", cursors.KEY, "Arrow")[1], r"%SystemRoot%\cursors\aero_arrow.cur")
        self.assertIsNone(reg.read("HKCU", cursors.KEY, "Pin"))  # якого не було — прибрано
        self.assertIsNone(cursors.current(reg))

    def test_bundled_files_for_every_role(self):
        for key in cursors.SCHEMES:
            for _, name in cursors.ROLES:
                self.assertTrue(os.path.isfile(os.path.join(cursors.source_dir(key), name)), f"{key}: {name}")
        self.assertTrue(os.path.isfile(cursors.preview_path()))


class SecurityTests(unittest.TestCase):
    def test_everything_fine(self):
        data = {"Av": {"Name": "Windows Defender", "State": 0x061100}, "Firewall": [
            {"Name": "Domain", "Enabled": True}, {"Name": "Private", "Enabled": True},
            {"Name": "Public", "Enabled": True}], "Lua": 1, "Consent": 5, "SecureBoot": 1,
            "Tpm": "Trusted Platform Module 2.0"}
        checks = security.evaluate(data)
        self.assertTrue(all(c.ok for c in checks))

    def test_disabled_protection_is_severe(self):
        data = {"Av": [{"Name": "Windows Defender", "State": 0x060100}],
                "Firewall": [{"Name": "Public", "Enabled": False}], "Lua": 0, "SecureBoot": None, "Tpm": []}
        by_key = {c.key: c for c in security.evaluate(data)}
        self.assertFalse(by_key["av"].ok)
        self.assertTrue(by_key["av"].severe)
        self.assertTrue(by_key["fw"].severe)
        self.assertIn("загальнодоступна", by_key["fw"].text)
        self.assertTrue(by_key["uac"].severe)
        self.assertIsNone(by_key["sb"].ok)
        self.assertFalse(by_key["tpm"].ok)

    def test_third_party_antivirus_and_firewall(self):
        data = {"Av": [{"Name": "Kaspersky", "State": 0x041000}], "FwProducts": [{"Name": "Kaspersky", "State": 0x041000}],
                "Firewall": [{"Name": "Public", "Enabled": False}], "Lua": 1, "Consent": 5, "SecureBoot": 1,
                "Tpm": ["Trusted Platform Module 2.0"]}
        by_key = {c.key: c for c in security.evaluate(data)}
        self.assertTrue(by_key["av"].ok)
        self.assertTrue(by_key["fw"].ok)  # Windows-брандмауер вимкнено, бо працює сторонній


if __name__ == "__main__":
    unittest.main()
