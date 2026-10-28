"""Переклад інтерфейсу: словники, вибір мови, підстановка ключів.

Один ключ — обидві мови поруч, у плоских JSON-файлах `locales/uk.json` і `locales/en.json`.
Ключі не мають знати, чи їх уже перекладено: брак ключа не має зупиняти програму, тож
`t()` повертає сам ключ — такий «сирий» рядок відразу видно на екрані й у тестах.
"""

import json
import os
import sys
import threading

DEFAULT_LANG = "uk"
LANGUAGES = ("uk", "en")
FALLBACK = DEFAULT_LANG

_LOCALE_DIR = None

def _locale_dir():
    """Шлях до теки locales: у вихідному коді — поряд із модулем, у зібраному exe — у sys._MEIPASS."""
    global _LOCALE_DIR
    if _LOCALE_DIR is None:
        base = getattr(sys, "_MEIPASS", os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
        _LOCALE_DIR = os.path.join(base, "opti", "locales")
    return _LOCALE_DIR

_lock = threading.Lock()
_cache = {}
_lang = DEFAULT_LANG


def available():
    """Мови, для яких є словник (файл читається, але не розбирається)."""
    out = []
    for lang in LANGUAGES:
        if os.path.isfile(os.path.join(_locale_dir(), f"{lang}.json")):
            out.append(lang)
    return out


def normalize(lang):
    """Мова з налаштувань: невідома або порожня — типова українська."""
    lang = (lang or "").strip().lower()
    return lang if lang in LANGUAGES else DEFAULT_LANG


def load_dict(lang):
    """Словник мови; читається з диска один раз, далі віддається той самий словник."""
    lang = normalize(lang)
    with _lock:
        cached = _cache.get(lang)
        if cached is not None:
            return cached
    path = os.path.join(_locale_dir(), f"{lang}.json")
    try:
        with open(path, encoding="utf-8") as f:
            data = json.load(f)
    except (OSError, ValueError):
        data = {}
    if not isinstance(data, dict):
        data = {}
    with _lock:
        _cache[lang] = data
        return data


def set_language(lang):
    """Перемкнути мову для всього процесу. Повертає нормалізовану мову."""
    global _lang
    _lang = normalize(lang)
    return _lang


def get_language():
    return _lang


def t(key, default=None, **vars):
    """Переклад ключа. Невідомий ключ повертається як є — щоб прогалину було видно.

    default — підстраховка для даних, у яких український текст лишається в коді
    (назви оптимізацій, категорій очищення): ключ є, але якщо його забули внести,
    користувач побачить зрозумілу українську назву, а не `tweak.foo.name`.
    """
    value = load_dict(_lang).get(key)
    if value is None and _lang != FALLBACK:
        value = load_dict(FALLBACK).get(key)
    if value is None:
        return default if default is not None else key
    if not vars:
        return value
    try:
        return value.format(**vars)
    except (KeyError, IndexError, ValueError):
        # неправильний плейсхолдер у словнику не має ламати інтерфейс
        return value


def plural(count, one, few, many):
    """Українські правила множини: 1 файл, 2 файли, 5 файлів.

   count — число; one/few/many — ключі словника (без підстановки)."""
    n = abs(int(count))
    if n % 10 == 1 and n % 100 != 11:
        return t(one, n=n)
    if 2 <= n % 10 <= 4 and not 12 <= n % 100 <= 14:
        return t(few, n=n)
    return t(many, n=n)