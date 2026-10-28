"""Доступ до реєстру. У тестах замість Registry підставляється FakeRegistry."""

import winreg

HIVES = {"HKCU": winreg.HKEY_CURRENT_USER, "HKLM": winreg.HKEY_LOCAL_MACHINE}
VIEW = winreg.KEY_WOW64_64KEY  # завжди 64-бітне представлення, як бачить Windows


class Registry:
    def read(self, hive, key, name):
        """Повертає (тип, значення) або None, якщо значення немає."""
        try:
            with winreg.OpenKey(HIVES[hive], key, 0, winreg.KEY_READ | VIEW) as k:
                value, typ = winreg.QueryValueEx(k, name)
                return typ, value
        except OSError:
            return None

    def write(self, hive, key, name, typ, value):
        with winreg.CreateKeyEx(HIVES[hive], key, 0, winreg.KEY_SET_VALUE | VIEW) as k:
            winreg.SetValueEx(k, name, 0, typ, value)

    def delete(self, hive, key, name):
        try:
            with winreg.OpenKey(HIVES[hive], key, 0, winreg.KEY_SET_VALUE | VIEW) as k:
                winreg.DeleteValue(k, name)
        except FileNotFoundError:
            pass

    def key_exists(self, hive, key):
        try:
            winreg.OpenKey(HIVES[hive], key, 0, winreg.KEY_READ | VIEW).Close()
            return True
        except OSError:
            return False

    def delete_tree(self, hive, key):
        """Видаляє ключ разом з усіма підключами (якщо він є)."""
        try:
            with winreg.OpenKey(HIVES[hive], key, 0, winreg.KEY_ALL_ACCESS | VIEW) as k:
                while True:
                    try:
                        sub = winreg.EnumKey(k, 0)
                    except OSError:
                        break
                    self.delete_tree(hive, rf"{key}\{sub}")
            winreg.DeleteKeyEx(HIVES[hive], key, VIEW, 0)
        except FileNotFoundError:
            pass

    def subkeys(self, hive, key):
        """Назви підключів (порожній список, якщо ключа немає)."""
        result = []
        try:
            with winreg.OpenKey(HIVES[hive], key, 0, winreg.KEY_READ | VIEW) as k:
                i = 0
                while True:
                    try:
                        result.append(winreg.EnumKey(k, i))
                    except OSError:
                        break
                    i += 1
        except OSError:
            pass
        return result

    def values(self, hive, key):
        """Список (ім'я, тип, значення) усіх значень ключа."""
        result = []
        try:
            with winreg.OpenKey(HIVES[hive], key, 0, winreg.KEY_READ | VIEW) as k:
                i = 0
                while True:
                    try:
                        name, value, typ = winreg.EnumValue(k, i)
                    except OSError:
                        break
                    result.append((name, typ, value))
                    i += 1
        except OSError:
            pass
        return result


class FakeRegistry(Registry):
    """Реєстр у пам'яті для автотестів."""

    def __init__(self, data=None):
        self.data = {}
        self.keys = set()
        for (hive, key, name), tv in (data or {}).items():
            self.data[self._k(hive, key, name)] = (key, name, tv)

    @staticmethod
    def _k(hive, key, name):
        return hive, key.lower(), name.lower()

    def read(self, hive, key, name):
        entry = self.data.get(self._k(hive, key, name))
        return entry[2] if entry else None

    def write(self, hive, key, name, typ, value):
        self.data[self._k(hive, key, name)] = (key, name, (typ, value))
        self.keys.add((hive, key.lower()))

    def delete(self, hive, key, name):
        self.data.pop(self._k(hive, key, name), None)

    def key_exists(self, hive, key):
        k = (hive, key.lower())
        return k in self.keys or any((h, kk) == k for h, kk, _ in self.data)

    def delete_tree(self, hive, key):
        prefix = key.lower()
        inside = lambda kk: kk == prefix or kk.startswith(prefix + "\\")  # noqa: E731
        self.keys = {(h, kk) for h, kk in self.keys if not (h == hive and inside(kk))}
        self.data = {k: v for k, v in self.data.items() if not (k[0] == hive and inside(k[1]))}

    def values(self, hive, key):
        return [(name, tv[0], tv[1]) for (h, k, _), (_, name, tv) in self.data.items()
                if h == hive and k == key.lower()]

    def subkeys(self, hive, key):
        prefix = key.lower() + "\\"
        names = {kk[len(prefix):].split("\\")[0] for h, kk in self.keys | {(h, k) for h, k, _ in self.data}
                 if h == hive and kk.startswith(prefix)}
        return sorted(names)
