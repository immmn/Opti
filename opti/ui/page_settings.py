"""Сторінка «Налаштування»: оформлення, трей, автоматизація, встановлення, звіт, про програму."""

import os
import shutil
import sys
import time
import tkinter as tk

from .. import APP_NAME, VERSION, gpu, i18n, installer, network, report, score, settings, startup, sysinfo
from ..common import DATA_DIR, LOG_PATH, SYSTEM_DRIVE, SYSTEM_ROOT, shell_open
from ..i18n import t as tr
from ..tweaks import TWEAKS, applied_by_opti, apply_changes
from . import gfx
from . import widgets as w
from .widgets import S


class SettingsPage(tk.Frame):
    def __init__(self, parent, app):
        super().__init__(parent, bg=w.BG)
        self.app = app
        s = app.settings
        w.page_header(self, "Налаштування", "Оформлення, трей, автоматизація, встановлення та звіти", "settings", "slate", page="settings")
        self._tabs = w.Segmented(self, [("main", tr("nav.settings")), ("history", tr("nav.history")),
                                        ("look", tr("nav.look"))], self._switch_tab, "main")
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

        look = w.Card(body, tr("set.appearance"), "color", "pink")
        look.pack(fill="x", pady=(0, S(16)))
        self._row(look.content, tr("set.language"), tr("set.language_hint"),
                  lambda r: w.Segmented(r, [("uk", tr("set.lang.uk")), ("en", tr("set.lang.en"))],
                                        self._set_language, i18n.get_language()))
        self._row(look.content, tr("set.theme"), tr("set.theme_hint"),
                  lambda r: w.Segmented(r, [("dark", tr("set.dark")), ("light", tr("set.light")),
                                            ("system", tr("set.system"))],
                                        self._set_theme, s["theme"]))
        swatches = self._row(look.content, tr("set.accent"), tr("set.accent_hint"),
                             lambda r: tk.Frame(r, bg=w.CARD))
        for key, (name, colors) in w.ACCENTS.items():
            selected = key == s["accent"]
            img = gfx.circle(S(30), colors, w.TEXT if selected else None)
            lbl = tk.Label(swatches, image=img, bg=w.CARD, cursor="hand2")
            lbl.img = img
            lbl.pack(side="left", padx=(0, S(6)))
            lbl.bind("<Button-1>", lambda e, k=key: self._set_accent(k))
        self.anim_var = tk.BooleanVar(value=s["animations"])
        self._row(look.content, tr("set.animations"), tr("set.animations_hint"),
                  lambda r: w.Toggle(r, self.anim_var, self._set_animations))

        tray = w.Card(body, tr("set.tray"), "apps", "blue")
        tray.pack(fill="x", pady=(0, S(16)))
        self.tray_var = tk.BooleanVar(value=s["tray"])
        self._row(tray.content, tr("set.tray_icon"), tr("set.tray_icon_hint"),
                  lambda r: w.Toggle(r, self.tray_var, self._set_tray))
        self.min_var = tk.BooleanVar(value=s["minimize_to_tray"])
        self._row(tray.content, tr("set.minimize"), tr("set.minimize_hint"),
                  lambda r: w.Toggle(r, self.min_var, lambda v: self._set("minimize_to_tray", v)))
        self.auto_var = tk.BooleanVar(value=settings.autostart_enabled(app.reg, s))
        self._row(tray.content, tr("set.autostart"), tr("set.autostart_hint"),
                  lambda r: w.Toggle(r, self.auto_var, self._set_autostart))
        self.admin_var = tk.BooleanVar(value=s["run_as_admin"])
        self._row(tray.content, tr("set.admin"), tr("set.admin_hint"),
                  lambda r: w.Toggle(r, self.admin_var, self._set_run_as_admin))

        auto = w.Card(body, tr("set.automation"), "clock", "teal")
        auto.pack(fill="x", pady=(0, S(16)))
        last = s["last_auto_clean"]
        hint = tr("set.auto_clean_hint") + (
            tr("set.auto_clean_last", when=time.strftime("%d.%m %H:%M", time.localtime(last))) if last else "")
        self._row(auto.content, tr("set.auto_clean"), hint,
                  lambda r: w.Segmented(r, [("off", tr("set.clean_off")), ("daily", tr("set.clean_daily")),
                                            ("weekly", tr("set.clean_weekly"))],
                                        lambda v: self._set("auto_clean", v), s["auto_clean"]))
        self.disk_var = tk.BooleanVar(value=s["low_disk_alert"])
        self._row(auto.content, tr("set.low_disk"), tr("set.low_disk_hint", drive=SYSTEM_DRIVE),
                  lambda r: w.Toggle(r, self.disk_var, lambda v: self._set("low_disk_alert", v)))

        setup = w.Card(body, tr("set.install"), "download", "green", subtitle=tr("set.install_sub"))
        setup.pack(fill="x", pady=(0, S(16)))
        self._build_install(setup.content)

        data = w.Card(body, tr("set.data"), "report", "violet")
        data.pack(fill="x", pady=(0, S(16)))
        buttons = tk.Frame(data.content, bg=w.CARD)
        buttons.pack(fill="x")
        self.report_btn = w.Button(buttons, tr("set.report"), self.make_report, kind="primary", icon="report")
        self.report_btn.pack(side="left")
        w.Button(buttons, tr("set.log"), lambda: shell_open(LOG_PATH) if os.path.exists(LOG_PATH) else None,
                 icon="history").pack(side="left", padx=S(8))
        w.Button(buttons, tr("set.data_dir"),
                 lambda: shell_open(DATA_DIR) if os.path.isdir(DATA_DIR) else None,
                 icon="folder").pack(side="left")

        about = w.Card(body, f"{APP_NAME} {VERSION}", "bolt", "brand", subtitle=tr("set.about_sub"))
        about.pack(fill="x", pady=(0, S(24)))
        for keys, what in (("Ctrl+K", tr("set.sc_search")), ("Ctrl+1…9", tr("set.sc_goto")),
                           ("F5", tr("set.sc_refresh"))):
            row = tk.Frame(about.content, bg=w.CARD, pady=S(2))
            row.pack(fill="x")
            w.Chip(row, keys, "neutral", 8).pack(side="left")
            w.label(row, what, 9, w.MUTED).pack(side="left", padx=S(10))
        w.label(about.content, tr("set.data_path", path=DATA_DIR), 9, w.FAINT).pack(
            anchor="w", pady=(S(10), 0))

    def _switch_tab(self, value):
        if value == self._current_tab:
            return
        for child in self._tab_host.winfo_children():
            child.pack_forget()
        if value == "main":
            self._main_frame.pack(fill="both", expand=True)
        else:
            if value not in self._tab_pages:
                if value == "history":
                    from . import page_history
                    self._tab_pages[value] = page_history.HistoryPage(self._tab_host, self.app, embedded=True)
                elif value == "look":
                    from . import page_look
                    self._tab_pages[value] = page_look.LookPage(self._tab_host, self.app, embedded=True)
                if hasattr(self._tab_pages[value], "on_show"):
                    self._tab_pages[value].on_show()
            self._tab_pages[value].pack(fill="both", expand=True)
        self._current_tab = value

    def activate_tab(self, tab):
        if tab in ("history", "look"):
            self._tabs.value = tab
            self._tabs.x = self._tabs._x_of(tab)
            self._tabs.pw = self._tabs.widths[self._tabs._index(tab)]
            self._tabs._draw()
            self._switch_tab(tab)

    def _row(self, parent, title, hint, make_control):
        """Рядок «назва + підказка | елемент керування»; повертає створений елемент."""
        row = tk.Frame(parent, bg=w.CARD, pady=S(8))
        row.pack(fill="x")
        control = make_control(row)
        control.pack(side="right")
        text = tk.Frame(row, bg=w.CARD)
        text.pack(side="left", fill="x", expand=True)
        w.label(text, title, 10, bold=True).pack(anchor="w")
        w.label(text, hint, 9, w.MUTED).pack(anchor="w")
        return control

    def _set(self, key, value):
        self.app.settings[key] = value

    def _set_theme(self, value):
        self._set("theme", value)
        self.after(260, self.app.apply_appearance)  # спершу дати доїхати «капсулі» перемикача

    def _set_language(self, value):
        """Мова змінюється миттєво: вікно перебудовується під новий текст."""
        self.app.apply_language(value)

    def _set_accent(self, key):
        self._set("accent", key)
        self.app.apply_appearance()

    def _set_animations(self, value):
        self._set("animations", value)
        w.ANIMATIONS = value

    def _set_tray(self, value):
        self._set("tray", value)
        if value:
            self.app.start_tray()
        else:
            self.app.stop_tray()

    def _apply_autostart(self, enabled, elevated, done):
        """Перереєстровує автозапуск у фоні (може знадобитися запит UAC)."""
        s = self.app.settings
        had_task = s["autostart"] and s["run_as_admin"]

        def work():
            return settings.set_autostart(self.app.reg, enabled, elevated, had_task)
        self.app.bg(work, done)

    def _set_autostart(self, value):
        def done(ok):
            if not ok:
                self.auto_var.set(not value)
                self.app.toast("Не вдалося змінити автозапуск", "error")
                return
            self._set("autostart", value)
            self._set("autostart_cmd", settings.launch_command() if value else "")
            if value and not self.app.settings["tray"]:
                self.tray_var.set(True)
                self._set_tray(True)
            self.app.toast("Opti запускатиметься разом з Windows" if value else "Автозапуск Opti вимкнено")
        self._apply_autostart(value, self.app.settings["run_as_admin"], done)

    def _set_run_as_admin(self, value):
        s = self.app.settings

        def finish(ok=True):
            if not ok:
                self.admin_var.set(not value)
                self.app.toast("Не вдалося змінити автозапуск", "error")
                return
            self._set("run_as_admin", value)
            if value and not self.app.admin:
                if self.app.ask("Перезапустити як адміністратор?", "Налаштування збережено. Перезапустити Opti "
                                "з правами адміністратора просто зараз?", ok="Перезапустити"):
                    self.app.elevate()
            else:
                self.app.toast("Збережено")

        if s["autostart"]:  # автозапуск переносимо між реєстром і Планувальником
            self._apply_autostart(True, value, finish)
        else:
            finish()

    # ---------------------------------------------------------------- встановлення

    def _build_install(self, box):
        if not installer.can_install():
            w.label(box, tr("set.install_source"), 9, w.MUTED).pack(anchor="w")
            return
        if installer.running_installed():
            self._row(box, tr("set.installed"), tr("set.installed_hint", path=installer.INSTALL_DIR),
                      lambda r: w.Button(r, tr("set.uninstall"), self.uninstall, kind="danger", icon="delete"))
            return
        installed = installer.is_installed(self.app.reg)
        self.desk_var = tk.BooleanVar(value=True)
        self._row(box, tr("set.dev_short"), tr("set.dev_short_hint"),
                  lambda r: w.Toggle(r, self.desk_var))
        here = os.path.dirname(sys.executable)
        self._row(box, tr("set.update_btn") if installed else tr("set.install_btn"),
                  tr("set.install_update_hint") if installed else tr("set.install_dev_hint", path=here),
                  lambda r: w.Button(r, tr("set.update_btn") if installed else tr("set.install_btn"), self.install,
                                     kind="primary", icon="download"))

    def install(self):
        def done(result):
            ok, text = result
            if not ok:
                self.app.info("Встановлено частково", text, kind="warn")
                return
            self.app.history.add("install", "Opti встановлено", installer.INSTALL_DIR)
            if self.app.ask("Opti встановлено", text + ". Відкрити встановлену копію? Ця закриється.",
                            ok="Відкрити", kind="ok"):
                self.app.launch_installed()
        self.app.bg(lambda: installer.install(self.app.reg, self.desk_var.get()), done)

    def uninstall(self):
        ctx = self.app.ctx

        def check():
            return (applied_by_opti(ctx, self.app.history.entries(newest_first=False)),
                    ctx.backup.has(network.BACKUP_KEY))
        self.app.bg(check, self._confirm_uninstall)

    def _confirm_uninstall(self, state):
        to_revert, dns = state
        lines = ["↶  " + t.name for t in to_revert] + (["↶  DNS-сервери"] if dns else [])
        message = "Буде прибрано програму, ярлики, запис у «Програмах» і автозапуск Opti."
        if lines:
            message += " Зміни, які зробив Opti, можна відкотити до початкового стану (список нижче)."
            buttons = (("Видалити й відкотити", "revert", "danger"), ("Лише видалити", "keep", "secondary"),
                       ("Скасувати", None, "ghost"))
        else:
            buttons = (("Видалити", "keep", "danger"), ("Скасувати", None, "ghost"))
        choice = w.dialog(self.app.root, "Видалити Opti?", message, "warn", buttons, details=lines or None)
        if choice is None:
            return
        revert = choice == "revert"
        if revert and any(t.admin for t in to_revert) and not self.app.admin:
            if self.app.ask("Потрібні права адміністратора", "Частина змін (служби, системні налаштування) "
                            "відкочується лише з правами адміністратора. Перезапустити Opti як адміністратор і "
                            "продовжити видалення?", ok="Перезапустити", kind="warn"):
                self.app.elevate(["--uninstall"])
            return
        self._run_uninstall(to_revert if revert else [], revert and dns)

    def _run_uninstall(self, to_revert, dns):
        app, s = self.app, self.app.settings
        had_task = s["autostart"] and s["run_as_admin"]

        def work():
            failed = []
            try:
                failed = [t.name for t, _, err in apply_changes(app.ctx, [(t, False) for t in to_revert]) if err]
                if dns and network.revert_dns(app.ctx.backup) != 0:
                    failed.append("DNS-сервери")
                settings.set_autostart(app.reg, False, had_task=had_task)
                if gpu.read_state():
                    gpu.remove_autorestart()
                installer.uninstall(app.reg, remove_files=installer.running_installed())
            except Exception as e:
                # без цього done не викликався б — програма лишилася б живою без жодного повідомлення
                failed.append(f"помилка видалення: {e}")
            # резервну копію лишаємо, якщо відкат не вибрали або щось не відкотилося — щоб відкотити пізніше
            keep_data = bool(failed) or not (to_revert or dns)
            if not keep_data:
                installer.schedule_delete(DATA_DIR)
            return failed, keep_data

        def done(result):
            failed, keep_data = result
            s["autostart"] = False
            details = [f"✗  не відкочено: {name}" for name in failed]
            if keep_data:
                details.append(f"Налаштування й резервна копія лишилися в {DATA_DIR}")
            app.info("Opti видалено", "Дякуємо, що користувалися Opti!", details=details or None)
            app.quit()
        app.bg(work, done)

    def make_report(self):
        self.report_btn.set_enabled(False)
        app = self.app

        def work():
            info = sysinfo.collect(app.reg)
            items = startup.list_items(app.reg)
            states = [(t.name, t.is_applied(app.ctx)) for t in TWEAKS]
            rec = [t for t in TWEAKS if t.is_recommended(app.ctx) and t.available(app.ctx)[0]]
            usage = shutil.disk_usage(SYSTEM_ROOT)
            value, parts = score.compute(usage.free, usage.total, sum(i.enabled for i in items),
                                         sum(1 for t in rec if t.is_applied(app.ctx)), len(rec), info.uptime,
                                         info.ram_used_pct, app.junk_bytes)
            html = report.build(info, items, states, value, parts, app.history.entries())
            return report.save(html)

        def done(path):
            self.report_btn.set_enabled(True)
            app.toast("Звіт збережено на робочий стіл")
            shell_open(path)
        app.bg(work, done, on_error=lambda: self.report_btn.set_enabled(True))

    def on_hide(self):
        # Скасовуємо будь-які заплановані after-виклики (наприклад, відкладений apply_appearance)
        pass
