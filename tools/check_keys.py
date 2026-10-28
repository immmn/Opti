import json
import os
import inspect

LOCALE_DIR = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "opti", "locales")

# Check exact case sensitivity
with open(os.path.join(LOCALE_DIR, "uk.json"), 'r', encoding='utf-8') as f:
    uk = json.load(f)
with open(os.path.join(LOCALE_DIR, "en.json"), 'r', encoding='utf-8') as f:
    en = json.load(f)

# Keys from screenshot (exact case)
keys = [
    "ov.G_TEMP", "ov.G_UTIL", "ov.G_MEM", "ov.G_CLOCK", "ov.G_FAN",
    "size.gb", "unit.mhz", "unit.hour", "unit.minute", "unit.mbunit.per_sec",
    "ov.g_temp", "ov.g_util", "ov.g_mem", "ov.g_clock", "ov.g_fan",
    "unit.gb", "unit.per_sec", "nav.admin_mode", "nav.version", "set.language",
    "ov.refresh", "ov.quick",
    "ov.health", "ov.health_sub", "ov.live", "ov.gpu", "score.v_great",
    "score.disk", "score.startup_hint", "dk.check_all"
]

print("=== Case-sensitive key check ===")
for k in keys:
    in_uk = k in uk
    in_en = k in en
    status = "OK" if (in_uk and in_en) else "MISSING"
    if status == "MISSING":
        print(f"  {status} {k:30s} UK:{in_uk} EN:{in_en}")

# Check for any keys with uppercase G_
print("\n=== Keys with uppercase G_ in code ===")
import re
for root, dirs, files in os.walk("opti"):
    for f in files:
        if f.endswith(".py"):
            path = os.path.join(root, f)
            try:
                with open(path, 'r', encoding='utf-8') as fp:
                    content = fp.read()
                for m in re.finditer(r'tr\(["\'](ov\.G_[^"\']+)["\']', content):
                    print(f"  {path}:{content[:m.start()].count(chr(10))+1}: {m.group(1)}")
            except:
                pass

# Check locale directory resolution
print(f"\n=== Locale directory: {LOCALE_DIR} ===")
print(f"  Exists: {os.path.isdir(LOCALE_DIR)}")
print(f"  CWD: {os.getcwd()}")