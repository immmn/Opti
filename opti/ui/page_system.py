"""Сторінка «Система»: ліцензія, безпека, відеокарта, охолодження, стан SSD, час завантаження, точки відновлення,
оновлення Windows."""

import tkinter as tk

from .. import drivers, licensing, security, systools
from ..common import human, shell_open
from ..i18n import t as tr
from ..workers import run_parallel
from . import widgets as w
from .widgets import S


class SystemPage(tk.Frame):
    def __init__(self, parent, app):
        super().__init__(parent, bg=w.BG)
        self.app = app
        self.loaded = False

        actions = w.page_header(self, "Система", "Залізо, стан дисків, завантаження Windows і відновлення",
                                "chip", "blue", page="system")
        self.spinner = w.Spinner(actions)
        self.spinner.pack(side="left", padx=(0, S(10)))
        w.Button(actions, tr("ov.refresh"), self._refresh_active, icon="refresh").pack(side="left")

        self._tabs = w.Segmented(self, [("main", tr("nav.system")), ("drivers", tr("nav.drivers"))],
                                 self._switch_tab, "main")
        self._tabs.pack(fill="x", padx=S(28), pady=(S(8), S(w.SPACE_LG)))
        self._tab_host = tk.Frame(self, bg=w.BG)
        self._tab_host.pack(fill="both", expand=True)
        self._main_frame = tk.Frame(self._tab_host, bg=w.BG)
        self._main_frame.pack(fill="both", expand=True)
        scroll = w.ScrollFrame(self._main_frame)
        scroll.pack(fill="both", expand=True)
        body = scroll.inner
        self._tab_pages = {}
        self._current_tab = "main"

        self.license = w.Card(body, tr("sys.license"), "shield", "brand", subtitle=tr("sys.license_sub"))
        self.license.pack(fill="x", pady=(0, S(16)))
        w.Button(self.license.actions, tr("sys.activation_settings"), lambda: shell_open("ms-settings:activation"),
                 small=True, kind="ghost", icon="open").pack(side="right")
        w.Button(self.license.actions, tr("sys.enter_key"), self.enter_key, small=True, icon="lock").pack(
            side="right", padx=S(6))

        self.security = w.Card(body, tr("sys.security"), "shield", "teal", subtitle=tr("sys.security_sub"))
        self.security.pack(fill="x", pady=(0, S(16)))
        self.security.chip = w.Chip(self.security.actions, "", "neutral")
        self.security.chip.pack(side="right")

        self.gpu = w.Card(body, tr("ov.gpu"), "monitor", "green", subtitle=tr("sys.detecting"))
        self.gpu_url = drivers.GPU_VENDORS["10de"][2]
        self.gpu_cells = {}
        self.gpu.pack(fill="x", pady=(0, S(16)))
        self.gpu_stats = {}
        row = tk.Frame(self.gpu.content, bg=w.CARD)
        row.pack(fill="x")
        for key, title in (("driver", "sys.g_driver"), ("temp", "ov.g_temp"), ("util", "ov.g_util"),
                           ("mem", "ov.g_mem"), ("fan", "ov.g_fan")):
            cell = tk.Frame(row, bg=w.CARD)
            cell.pack(side="left", fill="x", expand=True)
            w.label(cell, tr(title).upper(), 7, w.FAINT, bold=True).pack(anchor="w")
            value = w.label(cell, "—", 13, bold=True)
            value.pack(anchor="w")
            self.gpu_stats[key] = value
            self.gpu_cells[key] = cell
        buttons = tk.Frame(self.gpu.content, bg=w.CARD)
        buttons.pack(fill="x", pady=(S(12), 0))
        w.Button(buttons, tr("sys.find_driver"), lambda: shell_open(self.gpu_url),
                 small=True, icon="download").pack(side="left")
        w.Button(buttons, tr("sys.restart_driver"), lambda: app.show("tools"), small=True, kind="ghost",
                 icon="sync").pack(side="left", padx=S(8))

        self._build_cooling(body, app)

        self.disks = w.Card(body, tr("sys.disks"), "hdd", "teal", subtitle=tr("sys.disks_sub"))
        self.disks.pack(fill="x", pady=(0, S(16)))

        self.boot = w.Card(body, tr("sys.boot"), "clock", "orange", subtitle=tr("sys.boot_sub"))
        self.boot.pack(fill="x", pady=(0, S(16)))

        self.points = w.Card(body, tr("sys.points"), "restore", "violet", subtitle=tr("sys.points_sub"))
        self.points.pack(fill="x", pady=(0, S(16)))
        w.Button(self.points.actions, tr("sys.open_restore"), lambda: shell_open("rstrui.exe"), small=True,
                 kind="ghost", icon="open").pack(side="right")
        w.Button(self.points.actions, tr("sys.create_point"), self.create_point, small=True,
                 icon="shield").pack(side="right", padx=S(6))

        for card in (self.license, self.security, self.disks, self.boot, self.points):
            w.Skeleton(card.content, rows=2).pack(fill="x")

        self.updates = w.Card(body, tr("sys.updates"), "download", "cyan", subtitle=tr("sys.updates_sub"))
        self.updates.pack(fill="x", pady=(0, S(24)))
        w.Button(self.updates.actions, tr("sys.open_wu"), lambda: shell_open("ms-settings:windowsupdate"),
                 small=True, kind="ghost", icon="open").pack(side="right")
        self.upd_btn = w.Button(self.updates.actions, tr("sys.check"), self.check_updates, small=True, icon="search")
        self.upd_btn.pack(side="right", padx=S(6))
        self.upd_box = tk.Frame(self.updates.content, bg=w.CARD)
        self.upd_box.pack(fill="x")
        w.label(self.upd_box, tr("sys.check_hint"), 9, w.MUTED).pack(anchor="w")

    def on_show(self):
        if not self.loaded:
            self.refresh()

    def on_tick(self):
        g = self.app.monitor.gpu
        if self.app.monitor.gpu_available is False:
            return  # не NVIDIA — картку заповнює _render_gpus з даних драйвера
        if not g:
            return
        self.gpu.subtitle.configure(text=g["name"])
        if g["temp"] is not None:
            hot = g["temp"] >= 83
            self.gpu_temp.configure(text=tr("sys.gpu_now", temp=f"{g['temp']:.0f}",
                                                tail=tr("sys.gpu_hot") if hot else tr("sys.gpu_ok")),
                fg=w.WARN_FG if hot else w.OK_FG)
        self.gpu_stats["driver"].configure(text=g["driver"])
        self.gpu_stats["temp"].configure(text=f"{g['temp']:.0f}°C" if g["temp"] is not None else "—")
        self.gpu_stats["util"].configure(text=f"{g['util']:.0f}%" if g["util"] is not None else "—")
        if g["mem_total"]:
            self.gpu_stats["mem"].configure(
                text=f"{(g['mem_used'] or 0) / 1024:.1f}/{g['mem_total'] / 1024:.0f} {tr('unit.gb')}")
        self.gpu_stats["fan"].configure(text=f"{g['fan']:.0f}%" if g["fan"] is not None else "—")

    def _refresh_active(self):
        if self._current_tab == "drivers" and "drivers" in self._tab_pages:
            self._tab_pages["drivers"].refresh()
        else:
            self.refresh()

    def _switch_tab(self, value):
        if value == self._current_tab:
            return
        for child in self._tab_host.winfo_children():
            child.pack_forget()
        if value == "main":
            self._main_frame.pack(fill="both", expand=True)
        else:
            if value not in self._tab_pages:
                from . import page_drivers
                self._tab_pages[value] = page_drivers.DriversPage(self._tab_host, self.app, embedded=True)
                if hasattr(self._tab_pages[value], "on_show"):
                    self._tab_pages[value].on_show()
            self._tab_pages[value].pack(fill="both", expand=True)
        self._current_tab = value

    def activate_tab(self, tab):
        if tab == "drivers":
            self._tabs.value = tab
            self._tabs.x = self._tabs._x_of(tab)
            self._tabs.pw = self._tabs.widths[self._tabs._index(tab)]
            self._tabs._draw()
            self._switch_tab(tab)

    def refresh(self):
        self.loaded = True
        self.spinner.start()
        admin = self.app.admin
        reg = self.app.reg

        def work():
            # Усі запити незалежні (жоден не читає результат іншого), тож виконуються
            # паралельно: 5,1 с послідовно проти ~2,4 с паралельно. Кількість потоків
            # визначає pick_workers() — за реально вільною пам'яттю на цю мить.
            # Кожне завдання має свій запасний варіант на випадок збою: збій одного
            # запиту не заважає іншим — так само, як і при послідовному виконанні.
            jobs = [
                (licensing.status, None),
                (systools.disks_health, []),
                (lambda: systools.boot_times() if admin else None, []),
                (lambda: systools.restore_points() if admin else None, []),
                (lambda: systools.reboot_pending(reg), False),
                (drivers.scan, None),
                (security.check, None),
            ]
            results = run_parallel([job for job, _ in jobs])
            return tuple(fallback if isinstance(r, Exception) else r
                         for r, (_, fallback) in zip(results, jobs))

        self.app.bg(work, self._render)

    def _render(self, data):
        lic, disks, boots, points, reboot, report, checks = data
        self.spinner.stop()
        self._render_license(lic)
        self._render_security(checks)
        self._render_gpus(report)
        self._render_disks(disks)
        self._render_boot(boots)
        self._render_points(points)
        if reboot:
            for child in self.upd_box.winfo_children():
                child.destroy()
            w.Chip(self.upd_box, tr("dp.needs_reboot"), "warn", 9).pack(anchor="w")

    def _build_cooling(self, body, app):
        card = w.Card(body, tr("sys.cooling"), "speed", "cyan", subtitle=tr("sys.cooling_sub"))
        card.pack(fill="x", pady=(0, S(16)))
        self.gpu_temp = w.label(card.content, tr("sys.cooling_note"), 10, w.MUTED, wrap=True)
        self.gpu_temp.pack(fill="x", pady=(0, S(8)))
        tips = [("sys.tip_fans_case_t", "sys.tip_fans_case_x"),
                ("sys.tip_fans_gpu_t", "sys.tip_fans_gpu_x"),
                ("sys.tip_dust_t", "sys.tip_dust_x")]
        for title_key, text_key in tips:
            row = tk.Frame(card.content, bg=w.CARD, pady=S(5))
            row.pack(fill="x")
            w.label(row, tr(title_key), 10, bold=True).pack(anchor="w")
            w.label(row, tr(text_key), 9, w.MUTED, wrap=True).pack(fill="x")
        w.Button(card.content, tr("sys.cooling_btn"), lambda: app.show("apps"),
                 small=True, kind="ghost", icon="download").pack(anchor="w", pady=(S(6), 0))

    def _render_security(self, checks):
        box = self.security.content
        for child in box.winfo_children():
            child.destroy()
        if checks is None:
            w.label(box, tr("sys.security_failed"), 10, w.WARN_FG).pack(anchor="w")
            self.security.chip.set(tr("sys.unknown"), "neutral")
            return
        for c in checks:
            row = tk.Frame(box, bg=w.CARD, pady=S(5))
            row.pack(fill="x")
            icon, color = ("ok", w.OK_FG) if c.ok else ("info", w.MUTED) if c.ok is None else ("warn", w.WARN_FG)
            w.glyph(row, icon, 12, color).pack(side="left", padx=(0, S(10)), anchor="n")
            if c.button and not c.ok:
                w.Button(row, c.localized_button, lambda t=c.target: shell_open(t), small=True,
                         icon="open").pack(side="right", padx=(S(10), 0))
            text = tk.Frame(row, bg=w.CARD)
            text.pack(side="left", fill="x", expand=True)
            w.label(text, c.localized_title, 10, bold=True).pack(anchor="w")
            w.label(text, c.localized_text, 9, w.MUTED, wrap=True).pack(fill="x")
        bad = [c for c in checks if c.ok is False]
        self.security.chip.set(tr("sys.sec_all_ok") if not bad else tr("sys.sec_needs", count=len(bad)),
                               "ok" if not bad else "warn")

    def _show_gpu_card(self, show):
        """Показує/ховає картку відеокарти. Раніше pack_forget() не мав зворотного pack() —
        одного рендеру без NVIDIA вистачало, щоб картка зникла назавжди."""
        if show and not self.gpu.winfo_manager():
            self.gpu.pack(fill="x", pady=(0, S(16)))
        elif not show and self.gpu.winfo_manager():
            self.gpu.pack_forget()

    def _render_gpus(self, report):
        """Відеокарта без живих даних NVIDIA (AMD, Intel): назва й версія драйвера з Windows."""
        gpus = [g for g in (report.gpus if report else []) if not g.basic] or (report.gpus if report else [])
        if not gpus:
            if self.app.monitor.gpu_available is False:
                self._show_gpu_card(False)
            return
        main = next((g for g in gpus if g.vendor_id in ("10de", "1002")), gpus[0])  # дискретна важливіша
        if main.vendor_id in drivers.GPU_VENDORS:
            self.gpu_url = drivers.GPU_VENDORS[main.vendor_id][2]
        self._show_gpu_card(True)
        if self.app.monitor.gpu_available:  # NVIDIA — живі дані щосекунди дає on_tick
            for key in ("temp", "util", "mem", "fan"):
                cell = self.gpu_cells.get(key)
                if cell is not None and not cell.winfo_manager():
                    cell.pack(side="left", fill="x", expand=True, padx=(S(8), 0))
            return
        self.gpu.subtitle.configure(text=" · ".join(g.name for g in gpus))
        self.gpu_stats["driver"].configure(text=main.friendly_version or "—")
        for key in ("temp", "util", "mem", "fan"):  # для AMD та Intel Windows цих даних не дає
            cell = self.gpu_cells.get(key)
            if cell is not None and cell.winfo_manager():
                cell.pack_forget()
        if main.date and "date" not in self.gpu_cells:
            cell = tk.Frame(self.gpu_cells["driver"].master, bg=w.CARD)
            cell.pack(side="left", fill="x", expand=True)
            w.label(cell, tr("sys.driver_date"), 7, w.FAINT, bold=True).pack(anchor="w")
            w.label(cell, main.date, 13, bold=True).pack(anchor="w")
            self.gpu_cells["date"] = cell

    # ---------------------------------------------------------------- ліцензія

    def _product_row(self, box, product, icon):
        row = tk.Frame(box, bg=w.CARD)
        row.pack(fill="x")
        w.glyph(row, icon, 12, w.OK_FG if product.activated else w.WARN_FG).pack(side="left", padx=(0, S(10)))
        w.label(row, product.name, 11, bold=True).pack(side="left")
        w.Chip(row, ("✓ " if product.activated else "") + product.status_text,
               "ok" if product.activated else "warn", 8).pack(side="left", padx=S(8))
        if product.channel:
            w.Chip(row, licensing.channel_text(product.channel), "cyan", 7).pack(side="left")
        if product.partial_key:
            w.label(row, tr("sys.key", partial=product.partial_key), 9, w.MUTED).pack(side="right")

    def _render_license(self, lic):
        box = self.license.content
        for child in box.winfo_children():
            child.destroy()
        self.lic = lic
        if lic is None:
            w.label(box, tr("sys.lic_failed"), 10, w.WARN_FG).pack(anchor="w")
            return
        if lic.windows:
            self._product_row(box, lic.windows, "system")
        else:
            w.label(box, tr("sys.lic_no_key"), 10, w.WARN_FG).pack(anchor="w")
        win_ok = lic.windows is not None and lic.windows.activated
        if lic.bios_key:
            note = tk.Frame(box, bg=w.CARD)
            note.pack(fill="x", pady=(S(8), 0))
            if not win_ok:
                w.Button(note, tr("sys.bios_apply"), lambda: self._activate(None), small=True,
                         icon="bolt").pack(side="right", padx=(S(10), 0))
            w.label(note, tr("sys.bios_note", partial=lic.bios_key,
                                   desc=f" ({lic.bios_key_desc})" if lic.bios_key_desc else "",
                                   hint="" if win_ok else tr("sys.bios_hint")),
                    9, w.MUTED, wrap=True).pack(side="left", fill="x", expand=True)
        elif not win_ok:
            w.label(box, tr("sys.lic_auto_hint"), 9, w.MUTED,
                    wrap=True).pack(fill="x", pady=(S(8), 0))

        if lic.office or lic.m365 or lic.office_c2r:
            w.separator(box, pady=S(10))
        for i, product in enumerate(lic.office):
            if i:
                tk.Frame(box, bg=w.CARD, height=S(6)).pack()
            self._product_row(box, product, "apps")
        if lic.m365:
            w.label(box, tr("sys.m365_note"), 9, w.MUTED, wrap=True).pack(fill="x", pady=(S(6), 0))
        elif lic.office_c2r and not lic.office:
            w.label(box, tr("sys.office_c2r", edition=lic.office_c2r), 9, w.MUTED, wrap=True).pack(fill="x")
        inactive = [p for p in lic.office if not p.activated]
        if inactive and not lic.m365:
            hint = tk.Frame(box, bg=w.CARD)
            hint.pack(fill="x", pady=(S(8), 0))
            if any(p.volume for p in inactive):
                text = tr("sys.office_volume")
            else:
                text = tr("sys.office_inactive")
            w.Button(hint, "setup.office.com", lambda: shell_open("https://setup.office.com"), small=True,
                     kind="ghost", icon="open").pack(side="right", padx=(S(10), 0))
            w.label(hint, text, 9, w.MUTED, wrap=True).pack(side="left", fill="x", expand=True)

    def enter_key(self):
        text = self.app.prompt(tr("sys.key_title"), tr("sys.key_body"), ok=tr("sys.activate"))
        if text is None:
            return
        key = licensing.normalize_key(text)
        if not key:
            self.app.toast(tr("sys.key_bad"), "error")
            return
        self._activate(key)

    def _activate(self, key):
        self.spinner.start()

        def done(code):
            self.spinner.stop()
            if code is None:
                # відмова від UAC: без повідомлення користувач гадає, що нічого не сталося
                self.app.toast(tr("sys.activation_cancelled"), "info")
                return
            text = licensing.result_text(code)
            if code == 0:
                self.app.history.add("license", tr("lic.r0"), tr("sys.bios_src" if key is None else "sys.own_src"))
                self.app.toast(text)
            else:
                self.app.info(tr("sys.activation_failed"), text, kind="warn")
            self.refresh()
        self.app.bg(lambda: licensing.activate(key), done)

    def _render_disks(self, disks):
        box = self.disks.content
        for child in box.winfo_children():
            child.destroy()
        for i, d in enumerate(disks):
            if i:
                w.separator(box, pady=S(8))
            row = tk.Frame(box, bg=w.CARD)
            row.pack(fill="x")
            ring = w.Ring(row, 76, 7, w.OK_FG, "", font_size=12)
            ring.pack(side="left", padx=(0, S(14)))
            wear = d.get("Wear")
            if wear is not None:
                life = max(0, 100 - wear)
                ring.set(life, color=w.OK_FG if life > 50 else w.WARN_FG if life > 20 else w.ERR_FG)
            else:
                ring.set(100 if d.get("Health") == "Healthy" else 30, label="OK" if d.get("Health") == "Healthy" else "!")
            text = tk.Frame(row, bg=w.CARD)
            text.pack(side="left", fill="x", expand=True)
            head = tk.Frame(text, bg=w.CARD)
            head.pack(fill="x")
            w.label(head, d.get("Name") or tr("sys.drive"), 11, bold=True).pack(side="left")
            for chip in (d.get("Bus"), d.get("Media")):
                if chip and chip != "Unspecified":
                    w.Chip(head, chip, "cyan", 7).pack(side="left", padx=(S(6), 0))
            health = d.get("Health") or "Unknown"
            w.Chip(head, tr({"Healthy": "sys.h_ok", "Warning": "sys.h_warn",
                                        "Unhealthy": "sys.h_bad"}.get(health, ""), health),
                   {"Healthy": "ok", "Warning": "warn"}.get(health, "err"), 8).pack(side="left", padx=S(8))
            facts = [human(d.get("Size") or 0)]
            if wear is not None:
                facts.append(tr("sys.resource", value=max(0, 100 - wear)))
            if d.get("Temp"):
                facts.append(f"{d['Temp']}°C")
            if d.get("Hours"):
                facts.append(tr("sys.hours", value=f"{d['Hours']:,}".replace(",", " ")))
            if d.get("ReadErr") or d.get("WriteErr"):
                facts.append(tr("sys.errors", read=d.get("ReadErr") or 0, write=d.get("WriteErr") or 0))
            w.label(text, "  ·  ".join(facts), 9, w.MUTED).pack(anchor="w", pady=(S(4), 0))
        if not self.app.admin:
            w.admin_note(box, self.app, tr("sys.disks_admin")).pack(fill="x", pady=(S(12), 0))

    def _render_boot(self, boots):
        box = self.boot.content
        for child in box.winfo_children():
            child.destroy()
        if boots is None:
            w.admin_note(box, self.app, tr("sys.boot_admin")).pack(fill="x")
            return
        if not boots:
            w.label(box, tr("sys.boot_empty"), 10, w.MUTED).pack(anchor="w")
            return
        secs = [b["boot"] / 1000 for b in boots]
        stats = tk.Frame(box, bg=w.CARD)
        stats.pack(fill="x", pady=(0, S(8)))
        for value, caption in ((f"{secs[-1]:.0f} {tr('unit.sec')}", "sys.b_last"),
                               (f"{sum(secs) / len(secs):.0f} {tr('unit.sec')}", "sys.b_avg"),
                               (f"{min(secs):.0f} {tr('unit.sec')}", "sys.b_best")):
            cell = tk.Frame(stats, bg=w.CARD)
            cell.pack(side="left", padx=(0, S(30)))
            w.label(cell, value, 18, bold=True).pack(anchor="w")
            w.label(cell, caption, 9, w.MUTED).pack(anchor="w")
        chart = w.BarChart(box, 160, fmt=lambda v: f"{v:.0f}")
        chart.pack(fill="x")
        chart.set([(b["time"][5:10].replace("-", "."), b["boot"] / 1000) for b in boots])

    def _render_points(self, points):
        box = self.points.content
        for child in box.winfo_children():
            child.destroy()
        if points is None:
            w.admin_note(box, self.app, tr("sys.points_admin")).pack(fill="x")
            return
        if not points:
            w.label(box, tr("sys.points_empty"), 10, w.MUTED).pack(anchor="w")
        for i, p in enumerate(points[:8]):
            row = tk.Frame(box, bg=w.CARD, pady=S(4))
            row.pack(fill="x")
            w.glyph(row, "restore", 10, w.VIOLET).pack(side="left", padx=(0, S(10)))
            w.label(row, p.get("Description") or tr("sys.untitled"), 10, bold=True).pack(side="left")
            w.label(row, (p.get("Time") or "").replace("T", "  "), 9, w.MUTED).pack(side="right")

    def create_point(self):
        self.spinner.start()

        def done(code):
            self.spinner.stop()
            if code == 0:
                self.app.history.add("restore", tr("ov.restore_point"))
                self.app.toast(tr("ov.restore_toast"))
                self.refresh()
            elif code is not None:
                self.app.toast(tr("ov.restore_failed"), "error")
        self.app.bg(lambda: systools.create_restore_point(tr("sys.point_name")), done)

    def check_updates(self):
        self.upd_btn.set_enabled(False)
        self.spinner.start()
        for child in self.upd_box.winfo_children():
            child.destroy()
        w.label(self.upd_box, tr("sys.searching"), 9, w.MUTED).pack(anchor="w")

        def done(titles):
            self.upd_btn.set_enabled(True)
            self.spinner.stop()
            for child in self.upd_box.winfo_children():
                child.destroy()
            if titles is None:
                w.label(self.upd_box, tr("sys.wu_failed"), 10, w.WARN_FG).pack(anchor="w")
            elif not titles:
                w.Chip(self.upd_box, tr("sys.wu_all"), "ok", 9).pack(anchor="w")
            else:
                w.Chip(self.upd_box, tr("sys.wu_pending", count=len(titles)), "warn", 9).pack(anchor="w",
                                                                                              pady=(0, S(6)))
                for t in titles[:10]:
                    w.label(self.upd_box, "•  " + t, 9, wrap=True).pack(fill="x")
        self.app.bg(systools.pending_updates, done)
