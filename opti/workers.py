"""Скільки паралельних робочих потоків можна дозволити.

Кілька сторінок Opti (а саме «Система») виконують низку незалежних запитів
до системи, кожен із яких — це окремий `powershell.exe`. Послідовно це
кілька секунд чекання; паралельно — значно швидше. Але на слабкому ПК надто
великий паралелізм виїдає RAM (обмін з диском) і «підвішує» систему.

Тому кількість потоків рахуємо динамічно: щойно перед кожним паралельним
запуском, за реально вільною пам'яттю «зараз».
"""

import ctypes
import os
from concurrent.futures import ThreadPoolExecutor
from ctypes import wintypes

# ---------------------------------------------------------------- виміряні константи

# Скільки RAM додає кожен наступний паралельний процес PowerShell.
# Для обмеження потрібна не найбільша пам'ять одного процесу, а те, скільки кожен
# наступний реально додає до пікового споживання. Виміряно на цій машині
# (Windows 11, Python 3.12, 12 ядер, 31,8 ГБ RAM) за піковим WorkingSetSize усіх
# powershell.exe під час роботи сторінки «Система»:
#   1 потік  — 265 МБ;
#   2 потоки — 344 МБ (+78 МБ за другий процес);
#   3 потоки — 426 МБ (+82 МБ за третій);
#   4 потоки — 572 МБ (+147 МБ за четвертий).
# Беремо найбільшу маргінальну вартість із запасом: 150 МБ на процес.
POWERSHELL_COST_MB = 150

# Резерв RAM, який не можна віддавати під паралельні запити: системі та графічному
# інтерфейсу. Виміряно на цій машині: сума WorkingSetSize системних процесів
# (svchost, explorer, dwm, StartMenuExperienceHost тощо) — близько 1 685 МБ,
# плюс власний GUI Opti — 233 МБ. Разом ~1,9 ГБ; беремо 2 ГБ.
RAM_RESERVE_MB = 2048

MIN_WORKERS = 1
# Стеля — 3. Виміряно: другий потік економить 2,76 с, третій — ще 1,10 с,
# а четвертий — лише 0,28 с (ціною +147 МБ пікової пам'яті). Четвертий потік
# майже не додає швидкості, а RAM їсть.
MAX_WORKERS = 3
FALLBACK_WORKERS = 2       # якщо вільну RAM визначити не вдалося


# ---------------------------------------------------------------- системні показники

class MEMORYSTATUSEX(ctypes.Structure):
    _fields_ = [("dwLength", wintypes.DWORD), ("dwMemoryLoad", wintypes.DWORD),
                ("ullTotalPhys", ctypes.c_ulonglong), ("ullAvailPhys", ctypes.c_ulonglong),
                ("ullTotalPageFile", ctypes.c_ulonglong), ("ullAvailPageFile", ctypes.c_ulonglong),
                ("ullTotalVirtual", ctypes.c_ulonglong), ("ullAvailVirtual", ctypes.c_ulonglong),
                ("ullAvailExtendedVirtual", ctypes.c_ulonglong)]


def free_ram_mb():
    """Вільна фізична пам'ять у МБ або None, якщо визначити не вдалося."""
    try:
        m = MEMORYSTATUSEX()
        m.dwLength = ctypes.sizeof(MEMORYSTATUSEX)
        if not ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(m)):
            return None
        return m.ullAvailPhys // (1024 * 1024)
    except Exception:
        return None


def cpu_count():
    """Кількість логічних ядер CPU або None."""
    return os.cpu_count()


# ---------------------------------------------------------------- розрахунок

# «Значення не передано» — відрізняємо від «визначити не вдалося» (None).
_UNSET = object()


def pick_workers(cores=_UNSET, free_mb=_UNSET):
    """Скільки потоків можна запустити паралельно (від 1 до MAX_WORKERS).

    cores — логічні ядра (за замовчуванням читаються з системи);
    free_mb — вільна RAM у МБ (за замовчуванням читається з системи).

    Формула: мінімум з числа ядер і кількості процесів, що вмістяться у вільну
    пам'ять після резерву; результат обмежено діапазоном MIN_WORKERS..MAX_WORKERS.
    Якщо вільну RAM визначити не вдалося — повертаємо FALLBACK_WORKERS.
    """
    if cores is _UNSET:
        cores = cpu_count()
    if free_mb is _UNSET:
        free_mb = free_ram_mb()
    if free_mb is None:
        return FALLBACK_WORKERS
    by_ram = (free_mb - RAM_RESERVE_MB) // POWERSHELL_COST_MB
    workers = min(cores or 1, by_ram)
    return max(MIN_WORKERS, min(MAX_WORKERS, workers))


# ---------------------------------------------------------------- паралельні запити

def _safe(job):
    """Виконує завдання; виняток не зриває решту — його повертаємо замість результату."""
    try:
        return job()
    except Exception as e:
        return e


def run_parallel(jobs, workers=None, fallbacks=None):
    """Виконує незалежні завдання паралельно, повертає результати в тому самому порядку.

    jobs — список функцій без аргументів. Кожна має повертати свій результат
    або None, якщо їй не вдалося нічого дізнатися (як це вже роблять
    security.check(), drivers.scan() та інші модулі програми).

    fallbacks — значення, які підставляються замість результату завдання, що
    впало. Якщо не задано, на місці впавшого буде сам виняток.

    Помилка одного завдання не ламає решту.
    """
    jobs = list(jobs)
    if not jobs:
        return []
    limit = workers if workers is not None else pick_workers()
    limit = max(MIN_WORKERS, min(limit, len(jobs)))
    if limit == 1:
        results = [_safe(job) for job in jobs]
    else:
        with ThreadPoolExecutor(max_workers=limit) as pool:
            results = list(pool.map(_safe, jobs))
    if fallbacks is None:
        return results
    return [fb if isinstance(r, Exception) else r for r, fb in zip(results, fallbacks)]
