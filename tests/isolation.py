"""Тимчасове перенаправлення даних програми, щоб тести не писали в %LOCALAPPDATA%\\Opti.

Без цього тестові прогони дописують у справжні файли користувача: фантомний запис
у `backup.json` (тобто «відкат змін» спробує відновити значення, яке ніколи не
змінювалося), фантомне очищення в `history.json` і кілометр вигаданих рядків
у `opti.log`, де користувач шукає, що реально робила програма.

Модулі Opti фіксують шляхи під час імпорту (`from .common import DATA_DIR`), тому
просто змінити змінну середовища недостатньо — треба перепризначити їх у вже
завантажених модулях.
"""

import os
import tempfile

_REDIRECTED = None


def redirect_user_data():
    """Перенаправляє шляхи в тимчасову теку. Повторний виклик нічого не робить."""
    global _REDIRECTED
    if _REDIRECTED is not None:
        return _REDIRECTED

    from opti import backup, common, cursors, gpu, history, settings

    root = tempfile.mkdtemp(prefix="opti-tests-")
    data = os.path.join(root, "Opti")
    os.makedirs(data, exist_ok=True)

    common.DATA_DIR = data
    common.LOG_PATH = os.path.join(data, "opti.log")
    for module in (backup, history, settings, cursors):
        module.DATA_DIR = data
    gpu.DATA_DIR = data
    gpu.STATE_FILE = os.path.join(data, "gpu-autorestart.json")
    gpu.LOG_FILE = os.path.join(data, "gpu-restart.log")
    # час функцій уже зв'язано з старими шляхами, тож перенаправляємо й їх
    gpu.read_state.__defaults__ = (gpu.STATE_FILE,)
    gpu.last_log_lines.__defaults__ = (3, gpu.LOG_FILE)

    _REDIRECTED = data
    return data