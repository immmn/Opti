"""Збереження початкових значень перед змінами, щоб їх можна було відкотити."""

import json
import os

from .common import DATA_DIR


def encode(value):
    """bytes не серіалізуються в JSON — зберігаємо їх як hex."""
    if isinstance(value, bytes):
        return {"hex": value.hex()}
    if isinstance(value, dict):
        return {k: encode(v) for k, v in value.items()}
    if isinstance(value, (list, tuple)):
        return [encode(v) for v in value]
    return value


def decode(value):
    if isinstance(value, dict):
        if len(value) == 1 and "hex" in value and isinstance(value["hex"], str):
            try:
                return bytes.fromhex(value["hex"])
            except ValueError:
                pass
        return {k: decode(v) for k, v in value.items()}
    if isinstance(value, list):
        return [decode(v) for v in value]
    return value


class Backup:
    def __init__(self, path=None):
        self.path = path or os.path.join(DATA_DIR, "backup.json")
        self.data = self._load()

    def _load(self):
        try:
            with open(self.path, encoding="utf-8") as f:
                data = json.load(f)
            return decode(data) if isinstance(data, dict) else {}
        except (OSError, ValueError):
            return {}

    def save(self):
        os.makedirs(os.path.dirname(self.path), exist_ok=True)
        tmp = self.path + ".tmp"
        with open(tmp, "w", encoding="utf-8") as f:
            json.dump(encode(self.data), f, ensure_ascii=False, indent=2)
        os.replace(tmp, self.path)  # атомарний запис: файл не зіпсується при збої

    def has(self, key):
        return key in self.data

    def get(self, key, default=None):
        return self.data.get(key, default)

    def set(self, key, value):
        self.data[key] = value
        self.save()

    def remove(self, key):
        if self.data.pop(key, None) is not None:
            self.save()


class MemoryBackup(Backup):
    """Backup без файлу — для тестів."""

    def __init__(self):
        self.path = None
        self.data = {}

    def save(self):
        pass
