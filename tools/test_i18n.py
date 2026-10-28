#!/usr/bin/env python3
__test__ = False
"""Test i18n loading from different working directories."""
import os
import sys
import tempfile

# Simulate running from different directories
original_cwd = os.getcwd()

print(f"Original CWD: {original_cwd}")
print(f"Script location: {os.path.abspath(__file__)}")

# Add project root to path
sys.path.insert(0, original_cwd)

from opti import i18n

print(f"\nLOCALE_DIR from i18n: {i18n._locale_dir()}")
print(f"LOCALE_DIR exists: {os.path.isdir(i18n._locale_dir())}")

# Test loading with default language
i18n.set_language("uk")
print(f"\nLanguage set to: {i18n.get_language()}")

keys_to_test = [
    "ov.g_temp", "ov.g_util", "ov.g_mem", "ov.g_clock", "ov.g_fan",
    "ov.refresh", "ov.quick", "ov.health", "ov.health_sub",
    "ov.live", "ov.gpu",
    "score.v_great", "score.disk", "score.startup_hint",
    "nav.admin_mode", "nav.version", "set.language",
    "unit.per_sec", "unit.gb", "unit.mhz", "unit.hour", "unit.minute",
    "dk.check_all"
]

print("\n=== Testing translations ===")
for key in keys_to_test:
    result = i18n.t(key)
    is_missing = result == key
    status = "MISSING" if is_missing else "OK"
    if is_missing:
        print(f"  {status}: {key} -> '{result}'")

# Test changing CWD
print("\n=== Testing with different CWD ===")
with tempfile.TemporaryDirectory() as tmpdir:
    os.chdir(tmpdir)
    print(f"Changed CWD to: {os.getcwd()}")
    print(f"LOCALE_DIR still: {i18n._locale_dir()}")
    
    # Clear cache and reload
    i18n._cache.clear()
    result = i18n.t("ov.g_temp")
    print(f"ov.g_temp after CWD change: '{result}' (missing: {result == 'ov.g_temp'})")

os.chdir(original_cwd)
print(f"\nRestored CWD: {os.getcwd()}")