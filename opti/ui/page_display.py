"""Сторінка «Екран і звук»: частота й роздільна здатність моніторів, кольори та генерація кадрів під вашу
відеокарту, тест екрана, звук і профілі еквалайзера."""

import os
import re
import tkinter as tk

from .. import audio, display, drivers
from ..common import DATA_DIR, shell_open
from ..i18n import t as tr
from . import widgets as w
from .tweakrows import TweakList
from .widgets import S

HDR_CALIBRATION = "ms-windows-store://pdp/?productid=9N7F2SM5D1LR"
NVIDIA_APP = "https://www.nvidia.com/en-us/software/nvidia-app/"
NVIDIA_BROADCAST = "https://www.nvidia.com/en-us/geforce/broadcasting/broadcast-app/"
AMD_SOFTWARE = "https://www.amd.com/en/products/software/adrenalin.html"
LOSSLESS_SCALING = "https://store.steampowered.com/app/993090/Lossless_Scaling/"
TESTUFO = "https://www.testufo.com/"
TEST_COLORS = ["#ff0000", "#00ff00", "#0000ff", "#ffffff", "#000000", "#808080", "#ffff00", "#00ffff", "#ff00ff"]
KEEP_SECONDS = 15


def clear(frame):
    for child in frame.winfo_children():
        child.destroy()


def gpu_tips(gpus, monitors):
    """Поради щодо кольору й генерації кадрів під встановлену відеокарту: [(назва, текст, кнопка, адреса)]."""
    names = " ".join(g.name for g in gpus)
    vendors = {g.vendor_id for g in gpus}
    tips = []
    if "10de" in vendors:
        if any(m.connection == "HDMI" for m in monitors):
            tips.append((tr("dsp.hdmi_dull_title"), tr("dsp.hdmi_dull_text"), None, None))
        if re.search(r"RTX", names, re.I):
            tips.append((tr("dsp.vibrance_title"), tr("dsp.vibrance_text"), "NVIDIA App", NVIDIA_APP))
        if re.search(r"RTX\s*(40|50)\d\d", names, re.I):
            tips.append((tr("dsp.smooth_title"), tr("dsp.smooth_text"), "NVIDIA App", NVIDIA_APP))
        tips.append((tr("dsp.digital_vibrancy_title"), tr("dsp.digital_vibrancy_text"), None, None))
    if "1002" in vendors:
        if re.search(r"RX\s*(6|7|9)\d{3}", names, re.I):
            tips.append((tr("dsp.fmf_title"), tr("dsp.fmf_text"), "AMD Software", AMD_SOFTWARE))
        tips.append((tr("dsp.vivid_title"), tr("dsp.vivid_text"), "AMD Software", AMD_SOFTWARE))
    tips.append((tr("dsp.lossless_title"), tr("dsp.lossless_text"), "Steam", LOSSLESS_SCALING))
    tips.append((tr("dsp.magic_title"), tr("dsp.magic_text"), None, None))
    return tips


class ScreenTest:
    """Кольори на весь екран — так видно биті й «залиплі» пікселі. Клік / пробіл / → — далі, Esc — вийти."""

    def __init__(self, root):
        self.top = tk.Toplevel(root)
        self.top.attributes("-fullscreen", True)
        self.top.attributes("-topmost", True)
        self.top.configure(cursor="none")
        self.index = 0
        self.hint = tk.Label(self.top, text=tr("dsp.test_hint"), font=(w.FONT, 14),
                             fg="#ffffff", bg="#000000")
        self.hint.place(relx=0.5, rely=0.5, anchor="center")
        self.top.after(2500, self.hint.place_forget)
        for seq in ("<Button-1>", "<space>", "<Right>"):
            self.top.bind(seq, lambda e: self.next(1))
        self.top.bind("<Left>", lambda e: self.next(-1))
        self.top.bind("<Escape>", lambda e: self.top.destroy())
        self.top.focus_force()
        self.next(0)

    def next(self, step):
        self.index = (self.index + step) % len(TEST_COLORS)
        self.top.configure(bg=TEST_COLORS[self.index])


class DisplayPage(tk.Frame):
    def __init__(self, parent, app):
        super().__init__(parent, bg=w.BG)
        self.app = app
        self.loaded = False
        self.busy = False
        self.monitors = []
        self.eq_folder = None
        self.eq_staging = os.path.join(DATA_DIR, "eq")

        actions = w.page_header(self, "Екран і звук", "Частота монітора, кольори, генерація кадрів і звук",
                                "monitor", "pink", page="display")
        self.spinner = w.Spinner(actions)
        self.spinner.pack(side="left", padx=(0, S(10)))
        w.Button(actions, tr("dp.rescan"), self.refresh, icon="refresh").pack(side="left")

        scroll = w.ScrollFrame(self)
        scroll.pack(fill="both", expand=True)
        body = scroll.inner

        self.mon_card = w.Card(body, tr("dsp.monitors"), "monitor", "pink", subtitle=tr("dsp.monitors_sub"))
        self.mon_card.pack(fill="x", pady=(0, S(16)))
        self.mon_box = tk.Frame(self.mon_card.content, bg=w.CARD)
        self.mon_box.pack(fill="x")
        w.Skeleton(self.mon_box, rows=2).pack(fill="x")

        games = w.Card(body, tr("dsp.games"), "game", "violet", subtitle=tr("dsp.games_sub"))
        games.pack(fill="x", pady=(0, S(16)))
        self.game_tweaks = TweakList(games.content, app, ["windowed_opt"])
        self.game_tweaks.pack(fill="x")
        w.separator(games.content, pady=S(8))
        self.tips_box = tk.Frame(games.content, bg=w.CARD)
        self.tips_box.pack(fill="x")
        w.Skeleton(self.tips_box, rows=2).pack(fill="x")

        test = w.Card(body, tr("dsp.test"), "eye", "cyan", subtitle=tr("dsp.test_sub"))
        test.pack(fill="x", pady=(0, S(16)))
        row = tk.Frame(test.content, bg=w.CARD)
        row.pack(fill="x")
        w.Button(row, tr("dsp.dead_pixels"), lambda: ScreenTest(app.root), kind="primary", icon="color").pack(side="left")
        w.Button(row, tr("dsp.testufo"), lambda: shell_open(TESTUFO), icon="open").pack(
            side="left", padx=S(8))
        w.label(test.content, tr("dsp.test_note"), 9, w.FAINT, wrap=True).pack(
            fill="x", pady=(S(8), 0))

        sound = w.Card(body, tr("dsp.sound"), "play", "teal", subtitle=tr("dsp.sound_sub"))
        sound.pack(fill="x", pady=(0, S(16)))
        TweakList(sound.content, app, ["no_ducking"]).pack(fill="x")
        w.separator(sound.content, pady=S(8))
        self.sound_box = tk.Frame(sound.content, bg=w.CARD)
        self.sound_box.pack(fill="x")
        self._tip(self.sound_box, tr("dsp.spatial_title"),
                  tr("dsp.spatial_text"), tr("dsp.spatial_btn"), lambda: shell_open("ms-settings:sound"))
        self._tip(self.sound_box, tr("dsp.boot_title"),
                  tr("dsp.boot_text"), tr("dsp.boot_btn"), lambda: shell_open("control", "mmsys.cpl"))
        self._tip(self.sound_box, tr("dsp.crackle_title"),
                  tr("dsp.crackle_text"), tr("apps.cat.11"), lambda: app.show("apps"))

        self.eq = w.Card(body, tr("dsp.eq"), "speed", "orange", subtitle=tr("dsp.eq_sub"))
        self.eq.pack(fill="x", pady=(0, S(24)))
        self.eq_box = tk.Frame(self.eq.content, bg=w.CARD)
        self.eq_box.pack(fill="x")

    def _tip(self, box, title, text, button=None, command=None, bg=None):
        bg = bg or w.CARD
        row = tk.Frame(box, bg=bg, pady=S(6))
        row.pack(fill="x")
        if button:
            w.Button(row, button, command, small=True, kind="ghost", icon="open").pack(side="right", padx=(S(10), 0))
        textf = tk.Frame(row, bg=bg)
        textf.pack(side="left", fill="x", expand=True)
        w.label(textf, title, 10, bold=True).pack(anchor="w")
        w.label(textf, text, 9, w.MUTED, wrap=True).pack(fill="x")

    # ---------------------------------------------------------------- завантаження

    def on_show(self):
        if not self.loaded:
            self.refresh()

    def refresh(self):
        if self.busy:
            return
        self.loaded = True
        self.spinner.start()

        def work():
            report = drivers.scan()
            return display.monitors(), report.gpus if report else [], audio.config_dir(self.app.reg)
        self.app.bg(work, self._render)

    def _render(self, data):
        self.monitors, gpus, self.eq_folder = data
        self.spinner.stop()
        self._render_monitors()
        self._render_tips(gpus)
        self._render_eq()
        if any(re.search(r"RTX", g.name, re.I) for g in gpus) and not getattr(self, "broadcast", False):
            self.broadcast = True
            self._tip(self.sound_box, tr("dsp.broadcast_title"), tr("dsp.broadcast_text"),
                      "NVIDIA Broadcast", lambda: shell_open(NVIDIA_BROADCAST))

    # ---------------------------------------------------------------- монітори

    def _render_monitors(self):
        box = self.mon_box
        clear(box)
        if not self.monitors:
            w.label(box, tr("dsp.mon_failed"), 10, w.WARN_FG).pack(anchor="w")
            return
        for i, m in enumerate(self.monitors):
            if i:
                w.separator(box, pady=S(8))
            head = tk.Frame(box, bg=w.CARD)
            head.pack(fill="x")
            w.label(head, m.name, 11, bold=True).pack(side="left")
            for chip in filter(None, (m.connection, f"{m.bits} {tr('unit.bit')}" if m.bits else "")):
                w.Chip(head, chip, "cyan", 7).pack(side="left", padx=(S(6), 0))
            w.label(head, f"{m.width}×{m.height} · {m.hz} {tr('unit.hz')}", 11, bold=True).pack(side="right")
            problems = False
            if m.low_refresh:
                problems = True
                self._issue(box, tr("dsp.low_refresh_title", hz=m.hz, max_hz=m.max_hz),
                            tr("dsp.low_refresh_text", hz=m.hz, seconds=KEEP_SECONDS),
                            tr("dsp.enable_hz", hz=m.max_hz),
                            lambda m=m: self.set_mode(m, m.width, m.height, m.max_hz))
            if m.not_native:
                problems = True
                nw, nh, hz = display.best_mode(m)
                self._issue(box, tr("dsp.not_native_title", w=m.width, h=m.height, nw=nw, nh=nh),
                            tr("dsp.not_native_text"),
                            tr("dsp.set_res", w=nw, h=nh), lambda m=m, mode=(nw, nh, hz): self.set_mode(m, *mode))
            if m.hdr_supported and not m.hdr_on:
                problems = True
                self._issue(box, tr("dsp.hdr_off_title"), tr("dsp.hdr_off_text"), tr("dsp.hdr_settings"),
                            lambda: shell_open("ms-settings:display-hdr"), kind="info")
            elif m.hdr_on:
                self._issue(box, tr("dsp.hdr_on_title"), tr("dsp.hdr_on_text"), tr("dsp.hdr_calibrate"),
                            lambda: shell_open(HDR_CALIBRATION), kind="info")
            if not problems:
                w.label(box, tr("dsp.all_good", bits=f" ({m.bits} {tr('unit.bit_per_color')})" if m.bits else ""),
                        9, w.OK_FG).pack(anchor="w", pady=(S(4), 0))
        row = tk.Frame(box, bg=w.CARD)
        row.pack(fill="x", pady=(S(10), 0))
        w.Button(row, tr("dsp.display_settings"), lambda: shell_open("ms-settings:display"), small=True,
                 kind="ghost", icon="open").pack(side="left")
        w.Button(row, tr("dsp.cleartype"), lambda: shell_open("cttune.exe"), small=True, kind="ghost",
                 icon="eye").pack(side="left", padx=S(6))

    def _issue(self, box, title, text, button, command, kind="warn"):
        card = w.Card(box, pad=12, fill=w.BANNER_BG if kind == "warn" else w.SUBTLE,
                      border=w.BANNER_BORDER if kind == "warn" else w.BORDER)
        card.pack(fill="x", pady=(S(8), 0))
        w.Button(card.body, button, command, small=True, kind="primary" if kind == "warn" else "secondary",
                 icon="bolt" if kind == "warn" else "open").pack(side="right", padx=(S(10), 0))
        textf = tk.Frame(card.body, bg=card.fill)
        textf.pack(side="left", fill="x", expand=True)
        w.label(textf, title, 10, w.WARN_FG if kind == "warn" else w.TEXT, bold=True).pack(anchor="w")
        w.label(textf, text, 9, w.MUTED, wrap=True).pack(fill="x")

    def set_mode(self, m, width, height, hz):
        if self.busy:
            return
        old = (m.width, m.height, m.hz)
        if not display.set_mode(m.device, width, height, hz):
            self.app.info(tr("dsp.mode_failed"), tr("dsp.mode_failed_body"), kind="warn")
            return
        self.busy = True
        self._confirm(m, old, f"{width}×{height} · {hz} {tr('unit.hz')}")

    def _confirm(self, m, old, text):
        """Як у Windows: якщо за 15 с не підтвердити (картинки не видно), режим повертається сам."""
        top = tk.Toplevel(self.app.root)
        top.title(tr("dsp.keep_title"))
        top.configure(bg=w.CARD)
        top.attributes("-topmost", True)
        top.resizable(False, False)
        body = tk.Frame(top, bg=w.CARD, padx=S(26), pady=S(22))
        body.pack(fill="both", expand=True)
        w.label(body, tr("dsp.keep_ask", text=text), 14, bold=True).pack(anchor="w")
        countdown = w.label(body, "", 10, w.MUTED)
        countdown.pack(anchor="w", pady=(S(6), S(16)))
        buttons = tk.Frame(body, bg=w.CARD)
        buttons.pack(fill="x")
        state = {"left": KEEP_SECONDS, "done": False}
        self._confirm_timer = None

        def stop_timer():
            """Скасовує відлік. Без цього tick() переживає знищення вікна й спрацьовує вже
            під час наступного модального вікна. Скасовуємо через after_cancel сторінки, а не
            діалогу: під час <Destroy> сам top уже зруйнований і after_cancel на ньому падає."""
            if self._confirm_timer is not None:
                try:
                    self.after_cancel(self._confirm_timer)
                except tk.TclError:
                    pass
                self._confirm_timer = None

        def finish(keep):
            if state["done"]:
                return
            state["done"] = True
            stop_timer()
            top.destroy()
            self.busy = False
            if keep:
                self.app.history.add("display", f"{m.name}: {text}", tr("dsp.mode_hist_detail"))
                self.app.toast(f"{m.name}: {text}")
            else:
                display.set_mode(m.device, *old)
                self.app.toast(tr("dsp.mode_reverted"), "info")
            self.refresh()

        def tick():
            if state["done"]:
                return
            if state["left"] <= 0:
                finish(False)
                return
            countdown.configure(text=tr("dsp.countdown", seconds=state["left"]))
            state["left"] -= 1
            self._confirm_timer = top.after(1000, tick)

        w.Button(buttons, tr("dsp.keep"), lambda: finish(True), kind="primary").pack(side="right")
        w.Button(buttons, tr("dsp.revert"), lambda: finish(False)).pack(side="right", padx=(0, S(8)))
        top.protocol("WM_DELETE_WINDOW", lambda: finish(False))
        top.bind("<Escape>", lambda e: finish(False))

        def on_destroy(event):
            if event.widget is not top:
                return
            stop_timer()  # відлік не має пережити вікно
            if not state["done"]:
                # знищили не через finish (напр., закриття всієї програми) — звільняємо прапорець,
                # інакше сторінка дисплеїв лишилася б назавжди заблокованою
                state["done"] = True
                self.busy = False

        top.bind("<Destroy>", on_destroy, add="+")
        top.update_idletasks()
        x = self.app.root.winfo_rootx() + (self.app.root.winfo_width() - top.winfo_reqwidth()) // 2
        y = self.app.root.winfo_rooty() + (self.app.root.winfo_height() - top.winfo_reqheight()) // 2
        top.geometry(f"+{x}+{y}")
        w.dark_titlebar(top, w.CARD)
        top.focus_force()
        tick()

    # ---------------------------------------------------------------- поради

    def _render_tips(self, gpus):
        clear(self.tips_box)
        for title, text, button, url in gpu_tips(gpus, self.monitors):
            self._tip(self.tips_box, title, text, button, (lambda u=url: shell_open(u)) if url else None)

    # ---------------------------------------------------------------- еквалайзер

    def _render_eq(self):
        box = self.eq_box
        clear(box)
        if not self.eq_folder:
            w.label(box, tr("dsp.eq_need"), 9, w.MUTED, wrap=True).pack(fill="x")
            row = tk.Frame(box, bg=w.CARD)
            row.pack(fill="x", pady=(S(10), 0))
            w.Button(row, tr("dsp.eq_download"), lambda: shell_open(audio.SITE), kind="primary",
                     icon="download").pack(side="left")
            w.Button(row, "Peace", lambda: shell_open(audio.PEACE_SITE), kind="ghost", icon="open").pack(
                side="left", padx=S(8))
            return
        active = audio.current(self.eq_folder)
        grid = tk.Frame(box, bg=w.CARD)
        grid.pack(fill="x")
        for i, (key, name, desc, _) in enumerate(audio.PRESETS):
            grid.columnconfigure(i, weight=1, uniform="eq")
            cell = w.Card(grid, pad=12, fill=w.SUBTLE, border=w.ACCENT if key == active else None)
            cell.grid(row=0, column=i, sticky="nsew", padx=(0 if i == 0 else S(5), 0 if i == len(audio.PRESETS) - 1
                                                                                   else S(5)))
            w.label(cell.body, tr(f"eq.{key}.name", name), 10, bold=True).pack(anchor="w")
            w.label(cell.body, tr(f"eq.{key}.desc", desc), 8, w.MUTED, wrap=True).pack(fill="x")
            if key == active:
                w.Chip(cell.body, tr("dsp.eq_active"), "ok", 7).pack(anchor="w", pady=(S(6), 0))
            cell.hover_border()
            w.clickable(cell, lambda e, key=key: self.set_preset(key))
        row = tk.Frame(box, bg=w.CARD)
        row.pack(fill="x", pady=(S(10), 0))
        if active:
            w.Button(row, tr("dsp.eq_disable"), self.disable_eq, small=True, kind="ghost",
                     icon="restore").pack(side="right")
        w.label(row, tr("dsp.eq_note"), 9, w.FAINT, wrap=True).pack(side="left", fill="x", expand=True)

    def set_preset(self, key):
        if self.busy:
            return
        self.busy = True
        name = audio.PRESET_BY_KEY[key][1]

        def done(ok):
            self.busy = False
            if ok is None:
                # відмова від UAC: без пояснення користувач гадає, що нічого не сталося
                self.app.toast(tr("dsp.eq_cancelled"), "info")
            elif ok:
                self.app.history.add("sound", tr("dsp.eq_hist", name=name), tr("dsp.eq_profile"))
                self.app.toast(tr("dsp.eq_toast", name=name))
            else:
                self.app.toast(tr("dsp.eq_write_failed"), "error")
            self._render_eq()
        self.app.bg(lambda: audio.apply(self.eq_folder, key, self.app.admin, self.eq_staging), done,
                   on_error=lambda: setattr(self, "busy", False))

    def disable_eq(self):
        if self.busy:
            return
        self.busy = True

        def done(ok):
            self.busy = False
            if ok is None:
                self.app.toast(tr("dsp.eq_off_cancelled"), "info")
            elif ok:
                self.app.history.add("sound", tr("dsp.eq_off_hist"), tr("dsp.eq_off_detail"))
                self.app.toast(tr("dsp.eq_off_toast"))
            else:
                self.app.toast(tr("dsp.eq_off_failed"), "error")
            self._render_eq()
        self.app.bg(lambda: audio.disable(self.eq_folder, self.app.admin, self.eq_staging), done,
                   on_error=lambda: setattr(self, "busy", False))
