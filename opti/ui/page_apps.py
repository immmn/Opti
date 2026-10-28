"""Сторінка «Програми»: набори, каталог (winget), «Мої програми» і вбудоване зайве з Windows."""

import os
import socket
import tkinter as tk
from tkinter import filedialog

from .. import apps, appx
from ..common import shell_open
from ..i18n import t as tr
from . import widgets as w
from .widgets import S

APP_INSTALLER = "ms-windows-store://pdp/?productid=9NBLGGH4NNS1"
WINGET_GITHUB = "https://aka.ms/getwinget"  # офіційне посилання Microsoft — для Windows без Store (LTSC)


def clear(frame):
    for child in frame.winfo_children():
        child.destroy()


def app_title(app):
    """Назва вбудованої програми поточною мовою; для голих об'єктів — звичайний title."""
    return getattr(app, "localized_title", None) or getattr(app, "title", "")


def app_desc(app):
    """Опис вбудованої програми поточною мовою; для голих об'єктів — звичайний desc."""
    return getattr(app, "localized_desc", None) or getattr(app, "desc", "")


class AppsPage(tk.Frame):
    def __init__(self, parent, app):
        super().__init__(parent, bg=w.BG)
        self.app = app
        self.loaded = False
        self.busy = False
        self.loading = 0
        self.app_vars = {}       # id → BooleanVar (лише не встановлені)
        self.installed_ids = set()
        self.extra_ids = []      # з файлу «Мої програми», але не з каталогу
        self.appx_vars = []
        self.install_btn = self.clear_btn = self.status = None  # створюються разом із каталогом
        self._search_after = None

        actions = w.page_header(self, "Програми", "Набори, каталог і зайве з Windows — тихо, з офіційних джерел",
                                "download", "violet", page="apps")
        self.spinner = w.Spinner(actions)
        self.spinner.pack(side="left", padx=(0, S(10)))
        w.Button(actions, tr("ov.refresh"), self.refresh, icon="refresh").pack(side="left")
        w.Button(actions, tr("ap.install_dir_change"), self._choose_install_dir, small=True, icon="folder").pack(side="left", padx=S(8))

        scroll = w.ScrollFrame(self)
        scroll.pack(fill="both", expand=True)
        body = scroll.inner

        self.sets = w.Card(body, tr("ap.sets"), "star", "brand", subtitle=tr("ap.sets_sub"))
        self.sets.pack(fill="x", pady=(0, S(16)))
        self._build_sets()

        self.catalog = w.Card(body, tr("ap.catalog"), "apps", "violet", subtitle=tr("ap.catalog_sub"))
        self.catalog.pack(fill="x", pady=(0, S(16)))
        self.catalog.chip = w.Chip(self.catalog.actions, "", "neutral")
        self.catalog.chip.pack(side="right")
        self.catalog_box = tk.Frame(self.catalog.content, bg=w.CARD)
        self.catalog_box.pack(fill="x")
        w.Skeleton(self.catalog_box, rows=4).pack(fill="x")

        mine = w.Card(body, tr("ap.mine"), "sync", "teal", subtitle=tr("ap.mine_sub"))
        mine.pack(fill="x", pady=(0, S(16)))
        row = tk.Frame(mine.content, bg=w.CARD)
        row.pack(fill="x")
        w.Button(row, tr("ap.save_list"), self.save_list, icon="upload").pack(side="left")
        w.Button(row, tr("ap.open_list"), self.open_list, icon="folder").pack(side="left", padx=S(8))
        self.mine_hint = w.label(mine.content, tr("ap.mine_hint"), 9, w.FAINT, wrap=True)
        self.mine_hint.pack(fill="x", pady=(S(8), 0))

        self.extra = w.Card(body, tr("ap.extra"), "apps", "pink", subtitle=tr("ap.extra_sub"))
        self.extra.pack(fill="x", pady=(0, S(24)))
        self.extra.chip = w.Chip(self.extra.actions, "", "neutral")
        self.extra.chip.pack(side="right")
        self.extra_box = tk.Frame(self.extra.content, bg=w.CARD)
        self.extra_box.pack(fill="x")
        w.Skeleton(self.extra_box, rows=2).pack(fill="x")

        # Панель вибору директорії встановлення (після створення self.sets)
        self._build_install_dir_bar(actions)

        # Панель керування каталогом
        self._build_catalog_controls()

    def _build_install_dir_bar(self, actions):
        """Панель вибору директорії встановлення програм (під заголовком сторінки)."""
        # Отримуємо збережену директорію з налаштувань
        saved_dir = self.app.settings.get("apps.install_dir", "")
        self.install_dir_var = tk.StringVar(value=saved_dir)

        bar = w.Card(self, pad=12, fill=w.SUBTLE)
        bar.pack(fill="x", pady=(0, S(12)), before=self.sets)  # перед карткою "Набори"
        row = tk.Frame(bar.body, bg=w.SUBTLE)
        row.pack(fill="x")
        w.label(row, tr("ap.install_dir_title"), 9, w.FAINT, bold=True).pack(side="left")
        self.install_dir_entry = w.label(row, saved_dir or tr("ap.install_dir_default"), 10, w.TEXT if saved_dir else w.MUTED, wrap=True)
        self.install_dir_entry.pack(side="left", fill="x", expand=True, padx=(S(8), 0))
        w.Button(row, tr("ap.install_dir_change"), self._choose_install_dir, small=True, icon="folder").pack(side="left", padx=(S(8), 0))
        self.reset_dir_btn = w.Button(row, tr("ap.install_dir_reset"), self._reset_install_dir, small=True, kind="ghost", icon="restore")
        self.reset_dir_btn.pack(side="left", padx=(S(4), 0))
        if not saved_dir:
            self.reset_dir_btn.set_enabled(False)

    def _choose_install_dir(self):
        """Відкриває діалог вибору папки для встановлення програм."""
        initial = self.install_dir_var.get()
        if not initial:
            initial = os.path.expanduser("~")
        path = filedialog.askdirectory(parent=self, title=tr("ap.install_dir_title"), initialdir=initial)
        if not path:
            return
        self.install_dir_var.set(path)
        self.install_dir_entry.configure(text=path, fg=w.TEXT)
        self.app.settings["apps.install_dir"] = path
        self.reset_dir_btn.set_enabled(True)
        self.app.toast(tr("ap.install_dir_saved", path=path))

    def _reset_install_dir(self):
        """Скидає директорію встановлення до за замовчуванням (порожня = стандартна папка winget)."""
        self.install_dir_var.set("")
        self.install_dir_entry.configure(text=tr("ap.install_dir_default"), fg=w.MUTED)
        if "apps.install_dir" in self.app.settings:
            del self.app.settings["apps.install_dir"]
        self.reset_dir_btn.set_enabled(False)
        self.app.toast(tr("ap.install_dir_reset_toast"))

    def _build_catalog_controls(self):
        """Панель керування каталогом: кнопки Встановити / Зняти позначки / статус."""
        self.catalog.chip = w.Chip(self.catalog.actions, "", "neutral")
        self.catalog.chip.pack(side="right")
        footer = tk.Frame(self.catalog.content, bg=w.CARD)
        footer.pack(fill="x", pady=(S(12), 0))
        self.install_btn = w.Button(footer, tr("ap.install"), self.install, kind="primary", icon="download")
        self.install_btn.pack(side="right")
        self.clear_btn = w.Button(footer, tr("ap.clear_marks"), self.clear_selection, kind="ghost", small=True)
        self.clear_btn.pack(side="right", padx=S(8))
        self.status = w.label(footer, "", 10, w.MUTED)
        self.status.pack(side="left")

    # ---------------------------------------------------------------- завантаження

    def on_show(self):
        if not self.loaded:
            self.refresh()

    def on_hide(self):
        if self._search_after is not None:
            try:
                self.after_cancel(self._search_after)
            except tk.TclError:
                pass
            self._search_after = None

    def refresh(self):
        if self.busy:
            return
        self.loaded = True
        self.spinner.start()
        self.loading = 2

        def finished(render):
            def done(result):
                render(result)
                self.loading -= 1
                if not self.loading:
                    self.spinner.stop()
            return done
        self.app.bg(apps.installed, finished(self._render_catalog), on_error=self._loading_failed)
        self.app.bg(appx.installed, finished(self._render_extra), on_error=self._loading_failed)

    def _loading_failed(self):
        """winget або Store не відповіли: спинер зупиняємо, щоб сторінка не лишилась «вантажною»."""
        self.loading = 0
        self.spinner.stop()

    # ---------------------------------------------------------------- набори

    def _build_sets(self):
        grid = tk.Frame(self.sets.content, bg=w.CARD)
        grid.pack(fill="x")
        for i, (key, name, icon, grad, desc, _) in enumerate(apps.SETS):
            grid.columnconfigure(i, weight=1, uniform="sets")
            cell = w.Card(grid, pad=12, fill=w.SUBTLE)
            cell.grid(row=0, column=i, sticky="nsew", padx=(0 if i == 0 else S(5), 0 if i == len(apps.SETS) - 1
                                                                                    else S(5)))
            w.Tile(cell.body, icon, grad, 32).pack(anchor="w")
            w.label(cell.body, tr(f"apps.set.{key}.name", name), 11, bold=True).pack(anchor="w", pady=(S(6), 0))
            w.label(cell.body, tr(f"apps.set.{key}.desc", desc), 8, w.MUTED, wrap=True).pack(fill="x")
            cell.hover_border()
            w.clickable(cell, lambda e, key=key: self.select_set(key))

    def select_set(self, key):
        if not self.app_vars and not self.installed_ids:
            self.app.toast(tr("ap.wait"), "info")
            return
        name, ids = next((s[1], s[5]) for s in apps.SETS if s[0] == key)
        new = [pid for pid in ids if pid in self.app_vars]
        for pid in new:
            self.app_vars[pid].set(True)
        have = len(ids) - len(new)
        self.app.toast(tr("ap.set_toast", name=tr(f"apps.set.{key}.name", name), count=len(new),
                          have=tr("ap.set_have", count=have) if have else "",
                          hint=tr("ap.set_hint") if new else ""), "info")

    # ---------------------------------------------------------------- каталог

    def _render_catalog(self, installed):
        box = self.catalog_box
        clear(box)
        self.install_btn = self.clear_btn = self.status = None  # старі віджети знищено
        self.app_vars = {}
        self.render_id = getattr(self, "render_id", 0) + 1  # новіший рендер скасовує старий
        if installed is None:
            # winget недоступний: скидаємо стан каталогу, бо clear(box) уже знищив кнопки й status
            self.installed_ids = set()
            self._no_winget(box)
            return
        self.installed_ids = installed
        grid = tk.Frame(box, bg=w.CARD)
        grid.pack(fill="x")
        for c in range(3):
            grid.columnconfigure(c, weight=1, uniform="apps")
        footer = tk.Frame(box, bg=w.CARD)
        footer.pack(fill="x", pady=(S(12), 0))
        self.install_btn = w.Button(footer, tr("ap.install"), self.install, kind="primary", icon="download")
        self.install_btn.pack(side="right")
        self.clear_btn = w.Button(footer, tr("ap.clear_marks"), self.clear_selection, kind="ghost", small=True)
        self.clear_btn.pack(side="right", padx=S(8))
        self.status = w.label(footer, "", 10, w.MUTED)
        self.status.pack(side="left")
        self._update_catalog()
        # Каталог — сотні елементів: будуємо по одній категорії, щоб вікно між кроками встигало відповідати
        self._render_category(grid, installed, 0, self.render_id)

    def _render_category(self, grid, installed, i, render_id):
        if render_id != self.render_id or i >= len(apps.CATALOG) or not grid.winfo_exists():
            return
        category, icon, grad, items = apps.CATALOG[i]
        cell = w.Card(grid, pad=12, fill=w.SUBTLE)
        cell.grid(row=i // 3, column=i % 3, sticky="nsew", padx=S(5), pady=S(5))
        head = tk.Frame(cell.body, bg=cell.fill)
        head.pack(fill="x", pady=(0, S(6)))
        w.Tile(head, icon, grad, 24).pack(side="left", padx=(0, S(8)))
        w.label(head, apps.category_title(i, category), 10, bold=True).pack(side="left")
        for pid, name, desc in items:
            row = tk.Frame(cell.body, bg=cell.fill, pady=S(3))
            row.pack(fill="x")
            have = pid.lower() in installed
            var = tk.BooleanVar(value=False)
            var.trace_add("write", lambda *_: self._update_catalog())
            toggle = w.Toggle(row, var, width=34, height=18)
            toggle.pack(side="left", padx=(0, S(8)))
            if have:
                toggle.set_enabled(False)
            else:
                self.app_vars[pid] = var
            text = tk.Frame(row, bg=cell.fill)
            text.pack(side="left", fill="x", expand=True)
            line = tk.Frame(text, bg=cell.fill)
            line.pack(fill="x")
            w.label(line, name, 9, w.MUTED if have else w.TEXT, bold=not have).pack(side="left")
            if have:
                w.Chip(line, tr("ap.have_chip"), "ok", 7).pack(side="left", padx=(S(6), 0))
            if desc:
                w.label(text, apps.app_desc(pid, desc), 8, w.FAINT, wrap=True).pack(fill="x")
        self.after(1, lambda: self._render_category(grid, installed, i + 1, render_id))

    def _no_winget(self, box):
        w.label(box, tr("ap.no_winget"), 10, w.WARN_FG, wrap=True).pack(fill="x")
        row = tk.Frame(box, bg=w.CARD)
        row.pack(fill="x", pady=(S(10), 0))
        w.Button(row, "Microsoft Store", lambda: shell_open(APP_INSTALLER), icon="open").pack(side="left")
        w.Button(row, tr("ap.no_store"), lambda: shell_open(WINGET_GITHUB), kind="ghost",
                 icon="download").pack(side="left", padx=S(8))
        self.catalog.chip.set(tr("ap.no_winget_chip"), "warn")

    def selected(self):
        return [pid for pid, var in self.app_vars.items() if var.get()] + self.extra_ids

    def _update_catalog(self):
        if getattr(self, "status", None) is None:
            return  # каталог недоступний (winget не знайдено) — кнопок уже немає
        chosen = self.selected()
        if not self.busy:
            self.status.configure(text=tr("ap.chosen", count=len(chosen)) if chosen else tr("ap.mark_hint"))
        self.install_btn.set_enabled(bool(chosen) and not self.busy)
        self.clear_btn.set_enabled(bool(chosen) and not self.busy)
        have = sum(1 for pid in apps.APP_BY_ID if pid in self.installed_ids)
        self.catalog.chip.set(tr("ap.installed_chip", have=have, total=len(apps.APP_BY_ID)),
                              "info" if have else "neutral")

    def clear_selection(self):
        self.extra_ids = []
        for var in self.app_vars.values():
            var.set(False)
        self._update_catalog()

    @staticmethod
    def title_of(pid):
        return apps.APP_BY_ID.get(pid.lower(), (pid, pid))[1]

    def install(self):
        chosen = self.selected()
        if not chosen or self.busy:
            return
        if not self.app.ask(tr("ap.ask"), tr("ap.ask_body"), ok=tr("ap.install"),
                            details=["•  " + self.title_of(p) for p in chosen]):
            return
        self.busy = True
        self.spinner.start()
        self._update_catalog()

        def progress(i, pid):
            if self.status is None:
                return
            self.app.post(self.status.configure, {"text": tr("ap.installing", done=i + 1, total=len(chosen),
                                                              name=self.title_of(pid))})
        # Отримуємо збережену директорію встановлення
        install_dir = self.install_dir_var.get() or None
        self.app.bg(lambda: apps.install_many(chosen, progress, install_dir=install_dir), self._installed,
                    on_error=self._not_busy)

    def _not_busy(self):
        self.busy = False
        self.spinner.stop()

    def _installed(self, results):
        self._not_busy()
        self.extra_ids = []
        ok = [(pid, text) for pid, success, text in results if success]
        failed = [(pid, text) for pid, success, text in results if not success]
        for pid, text in ok:
            self.app.history.add("install", tr("ap.history_added", name=self.title_of(pid)), text)
        details = [f"✓  {self.title_of(p)}" for p, _ in ok] + [f"✗  {self.title_of(p)}: {t}" for p, t in failed]
        if failed:
            self.app.info(tr("ap.partial_title"), tr("ap.partial_body", ok=len(ok), failed=len(failed)),
                          kind="warn", details=details)
        else:
            w.confetti(self.app.root, 80)
            self.app.info(tr("ap.done_title"), tr("ap.done_body", count=len(ok)), details=details)
        self.refresh()

    # ---------------------------------------------------------------- «Мої програми»

    def save_list(self):
        if not self.installed_ids and not self.loaded:
            self.app.toast(tr("ap.wait"), "info")
            return
        path = filedialog.asksaveasfilename(
            parent=self, title=tr("ap.save_title"), defaultextension=".json",
            initialdir=os.path.join(os.path.expanduser("~"), "Desktop"),
            initialfile=tr("ap.save_initial"), filetypes=[(tr("ap.filetype_list"), "*.json")])
        if not path:
            return
        # усе, що winget зіставив, плюс знайдене Opti в «Програмах» Windows (Chrome, Discord з сайту тощо)
        n = apps.export_list(self.installed_ids, path, socket.gethostname())
        self.mine_hint.configure(text=tr("ap.saved_hint", count=n, path=path))
        self.app.toast(tr("ap.saved_toast", count=n))

    def open_list(self):
        path = filedialog.askopenfilename(parent=self, title=tr("ap.open_title"),
                                          filetypes=[(tr("ap.filetype_list"), "*.json"),
                                                     (tr("ap.filetype_all"), "*.*")])
        if not path:
            return
        try:
            ids = apps.import_list(path)
        except (OSError, ValueError):
            self.app.info(tr("ap.open_failed"), tr("ap.open_failed_body"), kind="warn")
            return
        if not self.app_vars and not self.installed_ids:
            self.app.toast(tr("ap.wait"), "info")
            return
        marked, extra = 0, []
        for pid in ids:
            key = next((k for k in self.app_vars if k.lower() == pid.lower()), None)
            if key:
                self.app_vars[key].set(True)
                marked += 1
            elif pid.lower() not in self.installed_ids and pid.lower() not in apps.APP_BY_ID:
                extra.append(pid)
        self.extra_ids = extra
        self._update_catalog()
        have = len(ids) - marked - len(extra)
        self.mine_hint.configure(text=tr("ap.marked_hint", marked=marked,
                                                  extra=tr("ap.marked_extra", count=len(extra)) if extra else "",
                                                  have=tr("ap.marked_have", count=have) if have else ""))
        self.app.toast(tr("ap.marked_toast", count=marked + len(extra)), "info")

    # ---------------------------------------------------------------- зайве з Windows

    def _render_extra(self, found):
        box = self.extra_box
        clear(box)
        self.appx_vars = []
        if found is None:
            w.label(box, tr("ap.appx_failed"), 10, w.WARN_FG).pack(anchor="w")
            self.extra.chip.set(tr("ap.appx_needs_attention"), "warn")
            return
        if not found:
            w.label(box, tr("ap.appx_clean"), 10, w.MUTED).pack(anchor="w")
            self.extra.chip.set(tr("ap.appx_chip_clean"), "ok")
            return
        grid = tk.Frame(box, bg=w.CARD)
        grid.pack(fill="x")
        for c in range(2):
            grid.columnconfigure(c, weight=1, uniform="appx")
        for i, a in enumerate(found):
            row = tk.Frame(grid, bg=w.CARD, pady=S(5))
            row.grid(row=i // 2, column=i % 2, sticky="ew", padx=(0 if i % 2 == 0 else S(12), 0))
            var = tk.BooleanVar(value=a.recommended)
            var.trace_add("write", lambda *_: self._update_extra())
            w.Toggle(row, var, width=34, height=18).pack(side="left", padx=(0, S(10)))
            text = tk.Frame(row, bg=w.CARD)
            text.pack(side="left", fill="x", expand=True)
            w.label(text, app_title(a), 10, bold=True).pack(anchor="w")
            if app_desc(a):
                w.label(text, app_desc(a), 8, w.FAINT, wrap=True).pack(fill="x")
            self.appx_vars.append((a, var))
        footer = tk.Frame(box, bg=w.CARD)
        footer.pack(fill="x", pady=(S(12), 0))
        self.remove_btn = w.Button(footer, tr("ap.remove"), self.remove_extra, kind="primary", icon="delete")
        self.remove_btn.pack(side="right")
        w.label(footer, tr("ap.appx_note"), 9, w.FAINT).pack(side="left")
        self._update_extra()

    def _update_extra(self):
        chosen = [a for a, var in self.appx_vars if var.get()]
        self.remove_btn.set_enabled(bool(chosen) and not self.busy)
        self.extra.chip.set(tr("ap.appx_found", count=len(self.appx_vars)), "info")

    def remove_extra(self):
        chosen = [a for a, var in self.appx_vars if var.get()]
        if not chosen or self.busy:
            return
        if not self.app.ask(tr("ap.remove_ask"), tr("ap.remove_ask_body"), ok=tr("tl.remove"),
                            details=["•  " + app_title(a) for a in chosen]):
            return
        self.busy = True
        self.spinner.start()
        self._update_extra()

        def done(results):
            self._not_busy()
            ok = [a for a, success in results if success]
            failed = [a for a, success in results if not success]
            for a in ok:
                self.app.history.add("appx", tr("ap.appx_history", name=app_title(a)),
                                     tr("ap.appx_history_detail"))
            if failed:
                self.app.info(tr("ap.appx_partial_title"), tr("ap.partial_body", ok=len(ok), failed=len(failed)),
                              kind="warn", details=[f"✗  {app_title(a)}" for a in failed])
            else:
                self.app.toast(tr("ap.appx_removed", count=len(ok)))
            self.spinner.start()
            self.app.bg(appx.installed, lambda result: (self.spinner.stop(), self._render_extra(result)))
        self.app.bg(lambda: appx.remove(chosen), done, on_error=self._not_busy)


if __name__ == "__main__":
    # Простий тест віджета
    import sys
    sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    from opti.ui import widgets as w
    w.apply_theme(w.DARK)
    root = tk.Tk()
    root.withdraw()
    from opti import apps
    class FakeApp:
        def __init__(self):
            self.settings = {"apps.install_dir": ""}
            self.history = _StubHistory()
            self.toasts = []
            self.background_jobs = []
            self.posted = []
            self.pending = []
            self.worker_threads = []
            self._results = []
            self._errors = []
        def bg(self, work, done=None, on_error=None):
            import threading
            self.background_jobs.append(work)
            def runner():
                try:
                    result = work()
                except Exception:
                    if on_error:
                        self.post(on_error)
                    return
                if done:
                    self.posted.append(done)
                    done(result)
            thread = threading.Thread(target=runner)
            self.worker_threads.append(thread)
            thread.start()
            thread.join(5)
        def post(self, fn, *args, **kwargs):
            self.posted.append(fn)
            fn(*args, **kwargs)
        def toast(self, text, kind=""):
            self.toasts.append(text)
        def info(self, title, body="", **kw):
            self.toasts.append(title)
        def ask(self, title, message="", **kw):
            return True
        def require_admin(self, what):
            return True
        def show(self, page):
            pass
        def quick_optimize(self):
            pass
    class _StubHistory:
        def __init__(self):
            self.entries_added = []
        def add(self, kind, title, detail="", **kw):
            self.entries_added.append((kind, title, detail))
    app = FakeApp()
    page = AppsPage(root, app)
    page.pack(fill="both", expand=True)
    root.mainloop()