"""Значок у треї: міні-індикатор процесора, швидкі дії, системні сповіщення."""

import threading

import pystray
from PIL import Image, ImageDraw

from .. import gpu
from ..common import human
from ..i18n import t as tr
from . import gfx
from . import widgets as w


def tray_image(cpu, colors):
    """Іконка 64×64: фірмова плитка з блискавкою та смужкою завантаження процесора внизу."""
    size = 64
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    mask = Image.new("L", (size, size), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, size - 1, size - 1], radius=16, fill=255)
    img.paste(gfx._fill(size, size, colors), (0, 0), mask)
    d = ImageDraw.Draw(img)
    d.text((size / 2, size / 2 - 5), w.G["bolt"], font=gfx.icon_font(32), fill=(255, 255, 255, 255), anchor="mm")
    d.rounded_rectangle([10, 50, 54, 56], radius=3, fill=(255, 255, 255, 80))
    if cpu > 0:
        d.rounded_rectangle([10, 50, 10 + max(6, 44 * min(cpu, 100) / 100), 56], radius=3,
                            fill=(255, 255, 255, 255))
    return img


class Tray:
    def __init__(self, app):
        self.app = app
        self.bucket = None
        post = app.post
        menu = pystray.Menu(
            pystray.MenuItem("Відкрити Opti", lambda: post(app.show_window), default=True),
            pystray.MenuItem("Швидка оптимізація", lambda: post(app.quick_optimize)),
            pystray.MenuItem("Очистити сміття зараз", lambda: post(self._clean)),
            pystray.MenuItem("Перезапустити графічний драйвер", lambda: post(self._gpu)),
            pystray.Menu.SEPARATOR,
            pystray.MenuItem("Вихід", lambda: post(app.quit)),
        )
        self.icon = pystray.Icon("Opti", tray_image(0, w.GRAD["brand"]), "Opti", menu)
        threading.Thread(target=self.icon.run, daemon=True).start()

    def _clean(self):
        self.app.bg(self.app.auto_clean, lambda freed: self.app.notify(f"Очищено: {human(freed)}"))

    def _gpu(self):
        gpu.quick_restart()
        self.app.notify("Графічну підсистему перезапущено")

    def update(self, cpu, ram):
        bucket = round(cpu / 10)
        if bucket != self.bucket:
            self.bucket = bucket
            self.refresh_icon(cpu)
        self.icon.title = f"Opti — процесор {cpu:.0f}%, пам'ять {ram:.0f}%"

    def refresh_icon(self, cpu=None, force=False):
        if force or cpu is not None:
            self.icon.icon = tray_image(cpu if cpu is not None else (self.bucket or 0) * 10, w.GRAD["brand"])

    def notify(self, text, title="Opti"):
        try:
            self.icon.notify(text, title)
        except Exception:
            pass

    def stop(self):
        try:
            self.icon.stop()
        except Exception:
            pass

