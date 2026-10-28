"""Історія дій Opti: очищення, оптимізації, автозапуск, DNS тощо."""

import json
import os
import threading
import time
from collections import OrderedDict

from .common import DATA_DIR

KINDS = {  # тип -> (іконка, колір плитки)
    "clean": ("broom", "teal"),
    "tweak_on": ("bolt", "violet"),
    "tweak_off": ("restore", "slate"),
    "profile": ("speed", "blue"),
    "startup": ("power", "orange"),
    "task": ("clock", "orange"),
    "dns": ("globe", "cyan"),
    "gpu": ("monitor", "green"),
    "process": ("cancel", "red"),
    "files": ("delete", "pink"),
    "restore": ("shield", "blue"),
    "settings": ("settings", "slate"),
    "license": ("lock", "brand"),
    "install": ("download", "green"),
    "appx": ("apps", "pink"),
    "network": ("wifi", "cyan"),
    "display": ("monitor", "pink"),
    "sound": ("play", "teal"),
    "look": ("color", "violet"),
}

MAX_ENTRIES = 500

REQUIRED = ("t", "kind", "title", "detail", "data")


def _valid(entry):
    """Запис придатний лише з повним набором полів — інакше зведення історії падає на KeyError."""
    return isinstance(entry, dict) and all(k in entry for k in REQUIRED) and isinstance(entry["data"], dict)


class History:
    def __init__(self, path=None):
        self.path = path if path is not None else os.path.join(DATA_DIR, "history.json")
        self.lock = threading.Lock()
        self.items = []
        if self.path:
            try:
                with open(self.path, encoding="utf-8") as f:
                    data = json.load(f)
                self.items = [e for e in data if _valid(e)] if isinstance(data, list) else []
            except (OSError, ValueError):
                pass

    def add(self, kind, title, detail="", **data):
        """Додає запис. Безпечно викликати з будь-якого потоку."""
        entry = {"t": time.time(), "kind": kind, "title": title, "detail": detail, "data": data}
        with self.lock:
            self.items.append(entry)
            self.items = self.items[-MAX_ENTRIES:]
            self._save()
        return entry

    def _save(self):
        if not self.path:
            return
        try:
            os.makedirs(os.path.dirname(self.path), exist_ok=True)
            tmp = self.path + ".tmp"
            with open(tmp, "w", encoding="utf-8") as f:
                json.dump(self.items, f, ensure_ascii=False)
            os.replace(tmp, self.path)
        except OSError:
            pass

    def entries(self, newest_first=True):
        with self.lock:
            items = list(self.items)
        return items[::-1] if newest_first else items

    def total_freed(self):
        return sum(e["data"].get("bytes", 0) for e in self.entries() if e.get("kind") == "clean")

    def freed_by_day(self, days=14, now=None):
        """OrderedDict «дд.мм» -> звільнено байтів за кожен із останніх days днів."""
        now = now or time.time()
        result = OrderedDict()
        start = time.localtime(now)
        midnight = time.mktime((start.tm_year, start.tm_mon, start.tm_mday, 0, 0, 0, 0, 0, -1))
        for i in range(days - 1, -1, -1):
            day = midnight - i * 86400
            result[time.strftime("%d.%m", time.localtime(day))] = 0
        for e in self.entries(newest_first=False):
            if e.get("kind") == "clean" and e.get("t", 0) >= midnight - (days - 1) * 86400:
                key = time.strftime("%d.%m", time.localtime(e["t"]))
                if key in result:
                    result[key] += e["data"].get("bytes", 0)
        return result
