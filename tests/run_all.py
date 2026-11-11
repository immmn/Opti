"""Єдиний запуск усіх тестів Opti.

Дві речі, чого не дає звичайний `python -m unittest`:

1. Стек потоків. Окремі потоки отримують ~1 МБ стеку. Під трекером покриття кожен
   трасований виклик додає кадр, тому глибокі виклики Tk (update() + after + трасування)
   переповнюють стек потоку — і процес падає з STACK_OVERFLOW. 128 МБ вистачає із запасом.
   Без цього `coverage run` усіх модулів у одному процесі падає.

2. Захист від «тихих» тестів. Тест зі зламаним відступом стає функцією модуля, а не
   методом класу: він не падає, не запускається і непомітно зменшує кількість перевірок.
   Тому звіряємо, скільки тестів оголошено в коді і скільки реально виконано.
"""

import ast
import os
import sys
import threading
import unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

MODULES = [
    "tests.test_logic", "tests.test_v2", "tests.test_v23", "tests.test_v24", "tests.test_services",
    "tests.test_cli", "tests.test_pages", "tests.test_ui_more", "tests.test_ui_app",
    "tests.test_ui_infra", "tests.test_deep_coverage", "tests.test_ui", "tests.test_audit_fixes",
    "tests.test_fixes", "tests.test_topmost", "tests.test_widgets", "tests.test_setup",
    "tests.test_ui_perf_fixes", "tests.test_design", "tests.test_i18n", "tests.test_workers",
    "tests.test_system_parallel", "tests.test_overview_parallel", "tests.test_font_cache",
]

THREAD_STACK = 128 * 1024 * 1024  # має вистачити з трекером покриття


def declared_tests(module):
    """Кількість методів test_* у класів unittest.TestCase — за кодом, а не за завантаженням."""
    with open(module.__file__, encoding="utf-8-sig") as source:
        tree = ast.parse(source.read())
    total = 0
    for node in ast.walk(tree):
        if isinstance(node, ast.ClassDef):
            total += sum(1 for item in node.body
                         if isinstance(item, ast.FunctionDef) and item.name.startswith("test"))
    return total


def main(argv=None):
    threading.stack_size(THREAD_STACK)  # має бути до створення потоків
    from tests.isolation import redirect_user_data
    redirect_user_data()  # тести не мають писати в справжній %LOCALAPPDATA%\Opti
    suite = unittest.defaultTestLoader.loadTestsFromNames(MODULES)
    result = unittest.TextTestRunner(verbosity=1).run(suite)

    declared = {name: declared_tests(sys.modules[name]) for name in MODULES}
    total_declared = sum(declared.values())

    print("\n" + "=" * 60)
    print(f"Виконано тестів: {result.testsRun}, оголошено в коді: {total_declared}")
    skipped = sorted(name for name, count in declared.items() if count == 0)
    for name, count in declared.items():
        if count:
            print(f"  {name:<32} {count:>4}")
    if skipped:
        print("ПОПЕРЕДЖЕННЯ: модулі без тестів:", ", ".join(skipped))

    if result.testsRun != total_declared:
        print("ПОМИЛКА: кількість виконаних тестів не збігається з оголошеними у коді.")
        print("  Або частина тестів має зламаний відступ і ніколи не запускається,")
        print("  або файли тестів змінилися під час прогону (не редагуй тести, поки йде збірка).")
        return 1
    return 0 if result.wasSuccessful() else 1


def module_path(name):
    """Шлях до файлу модуля без імпорту (щоб не піднімати Tk у батьківському процесі)."""
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    candidate = os.path.join(root, *name.split(".")) + ".py"
    return candidate if os.path.exists(candidate) else None


def declared_in_file(name):
    """Скільки методів test_* оголошено у файлі модуля."""
    path = module_path(name)
    if path is None:
        return None
    with open(path, encoding="utf-8-sig") as source:
        tree = ast.parse(source.read())
    return sum(1 for node in ast.walk(tree) if isinstance(node, ast.ClassDef)
               for item in node.body
               if isinstance(item, ast.FunctionDef) and item.name.startswith("test"))


def run_each_module():
    """Кожен модуль — окремим процесом.

    В одному процесі повний набір обвалює процес аварійно (Tcl_AsyncDelete: async handler
    deleted by the wrong thread) майже завжди: накопичується надто багато інтерпретаторів Tk
    і фонових потоків, і фіналізація Tcl припадає не на той потік. Вилучення будь-якого
    одного Tk-модуля знімає аварію, тож це граничний ефект, а не один винуватець.
    Окремий процес на модуль прибирає нестабільність, а звірка кількості тестів і далі
    захищає від «тихих» тестів.
    """
    import re
    import subprocess
    import tempfile

    scratch = tempfile.mkdtemp(prefix="opti-tests-")
    child_env = dict(os.environ, LOCALAPPDATA=scratch)  # дані програми — у тимчасову теку

    failed, mismatched, total = [], [], 0
    for name in MODULES:
        process = subprocess.run([sys.executable, "-m", "unittest", name],
                                 capture_output=True, text=True, errors="replace", env=child_env)
        output = process.stdout + process.stderr
        found = re.search(r"Ran (\d+) test", output)
        ran_count = int(found.group(1)) if found else 0
        declared = declared_in_file(name)
        total += ran_count

        status = "OK" if process.returncode == 0 else f"ПРОВАЛ (код {process.returncode})"
        if process.returncode != 0:
            failed.append(name)
        if declared is not None and ran_count != declared:
            mismatched.append((name, ran_count, declared))
        print(f"  {name:<32} {ran_count:>4} тестів  {status}")
        if "Tcl_AsyncDelete" in output:
            print(f"    УВАГА: аварія Tcl під час {name}")

    print("\n" + "=" * 60)
    print(f"Виконано тестів: {total}")
    if mismatched:
        print("ПОМИЛКА: кількість виконаних тестів не збігається з оголошеними у коді.")
        for name, ran_count, declared_count in mismatched:
            print(f"  {name}: виконано {ran_count}, оголошено {declared_count}")
        print("  Або частина тестів має зламаний відступ і ніколи не запускається,")
        print("  або файли тестів змінилися під час прогону.")
    if failed:
        print("ПОМИЛКА: модулі з помилками:", ", ".join(failed))
    return 1 if (failed or mismatched) else 0


if __name__ == "__main__":
    if "--list-modules" in sys.argv:
        print(" ".join(MODULES))  # build.ps1 бере список звідси, щоб не дублювати його
    elif "--each" in sys.argv:
        sys.exit(run_each_module())
    else:
        sys.exit(main(sys.argv[1:]))