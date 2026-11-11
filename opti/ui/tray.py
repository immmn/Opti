"""Значок у треї: міні-індикатор процесора, швидкі дії, системні сповіщення."""

import os
import threading

import pystray
from PIL import Image, ImageDraw

from .. import audio, gpu
from ..common import DATA_DIR, human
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
        self.eq_folder = audio.config_dir(app.reg)
        self.eq_staging = os.path.join(DATA_DIR, "eq")
        post = app.post
        self.icon = pystray.Icon("Opti", tray_image(0, w.GRAD["brand"]), "Opti", self._build_menu())
        threading.Thread(target=self.icon.run, daemon=True).start()

    def _build_menu(self):
        post = self.app.post
        items = [
            pystray.MenuItem(tr("tray.open", "Відкрити Opti"), lambda icon: post(self.app.show_window), default=True),
            pystray.MenuItem(tr("tray.quick_opt", "Швидка оптимізація"), lambda icon: post(self.app.quick_optimize)),
            pystray.MenuItem(tr("tray.clean", "Очистити сміття зараз"), lambda icon: post(self._clean)),
            pystray.MenuItem(tr("tray.gpu", "Перезапустити графічний драйвер"), lambda icon: post(self._gpu)),
        ]
        # Пресети звуку — знизу, перед «Вихід»
        items.append(pystray.Menu.SEPARATOR)
        if self.eq_folder:
            sound_items = []
            active = audio.current(self.eq_folder)
            for key, name, desc, _ in audio.PRESETS:
                def make_apply(k):
                    return lambda icon: self._apply_preset(k)
                sound_items.append(pystray.MenuItem(
                    name,
                    make_apply(key),
                    checked=lambda item, key=key: audio.current(self.eq_folder) == key,
                ))
            sound_items.append(pystray.Menu.SEPARATOR)
            sound_items.append(pystray.MenuItem(
                tr("tray.sound_off", "Вимкнути"),
                lambda icon: self._disable_eq(),
                checked=lambda item: audio.current(self.eq_folder) is None,
            ))
            items.append(pystray.MenuItem(tr("tray.sound", "Звук (еквалайзер)"), pystray.Menu(*sound_items)))
        else:
            items.append(pystray.MenuItem(
                tr("tray.sound_install", "Встановити Equalizer APO"),
                lambda icon: post(lambda: __import__("webbrowser").open(audio.SITE)),
            ))
        items.append(pystray.Menu.SEPARATOR)
        items.append(pystray.MenuItem(tr("tray.quit", "Вихід"), lambda icon: post(self.app.quit)))
        return pystray.Menu(*items)

    def _is_active(self, key):
        return self.eq_folder is not None and audio.current(self.eq_folder) == key

    def _apply_preset(self, key):
        from ..common import log
        log(f"tray: apply preset {key}, folder={self.eq_folder}")
        if not self.eq_folder:
            return
        name = audio.PRESET_BY_KEY[key][1]

        def done(ok):
            if ok is None:
                self.app.notify(tr("dsp.eq_cancelled", "Скасовано"), "info")
            elif ok:
                self.app.history.add("sound", tr("dsp.eq_hist", name=name, default=f"Профіль: {name}"),
                                     tr("dsp.eq_profile", default="Профіль еквалайзера"))
                self.app.notify(tr("dsp.eq_toast", name=name, default=f"Звук: {name}"))
            else:
                self.app.notify(tr("dsp.eq_write_failed", "Не вдалося записати профіль"), "error")
            self._refresh_menu()

        self.app.bg(lambda: audio.apply(self.eq_folder, key, self.app.admin, self.eq_staging), done,
                    on_error=lambda: None)

    def _disable_eq(self):
        if not self.eq_folder:
            return

        def done(ok):
            if ok is None:
                self.app.notify(tr("dsp.eq_off_cancelled", "Скасовано"), "info")
            elif ok:
                self.app.history.add("sound", tr("dsp.eq_off_hist", default="Еквалайзер вимкнено"),
                                     tr("dsp.eq_off_detail", default="Повернено попередні налаштування"))
                self.app.notify(tr("dsp.eq_off_toast", default="Еквалайзер вимкнено"))
            else:
                self.app.notify(tr("dsp.eq_off_failed", "Не вдалося вимкнути"), "error")
            self._refresh_menu()

        self.app.bg(lambda: audio.disable(self.eq_folder, self.app.admin, self.eq_staging), done,
                    on_error=lambda: None)

    def _refresh_menu(self):
        self.eq_folder = audio.config_dir(self.app.reg)
        try:
            self.icon.menu = self._build_menu()
            self.icon.update_menu()
        except Exception:
            pass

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

