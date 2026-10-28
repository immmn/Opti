"""Сторінка «Аналіз диска»: карта зайнятого місця, найбільші файли, дублікати."""

import os
import tkinter as tk
from tkinter import filedialog

from .. import diskscan, sysinfo
from ..common import SYSTEM_DRIVE, ago, human, shell_open
from ..i18n import plural as iplural, t as tr
from . import gfx
from . import widgets as w
from .widgets import S


def files_phrase(n):
    """Українське правило множини для файлу; в іншій мові — просто «files»."""
    return iplural(n, "count.file.one", "count.file.few", "count.file.many")

COLORS = ["blue", "violet", "teal", "orange", "pink", "cyan", "green", "amber", "red", "slate"]


def short(path, limit=70):
    return path if len(path) <= limit else path[:limit // 2 - 2] + " … " + path[-(limit // 2 - 2):]


class DiskPage(tk.Frame):
    def __init__(self, parent, app):
        super().__init__(parent, bg=w.BG)
        self.app = app
        self.root_node = None
        self.node = None
        self.stats = None
        self.scanning = False
        self.cancel = False
        self.rects = []
        self.hover = None
        self.dups = []
        self.dup_vars = []

        actions = w.page_header(self, "Аналіз диска", "Що займає місце — наочно, з можливістю прибрати зайве",
                                "hdd", "teal", page="disk")
        self.tabs = w.Segmented(actions, [("map", tr("dk.map")), ("big", tr("dk.big")), ("old", tr("dk.old")),
                                          ("dups", tr("dk.dups"))], self.select_tab)
        self.tabs.pack()

        self.views = {}
        self.views["map"] = self._build_map()
        self.views["big"] = self._build_big()
        self.views["old"] = self._build_old()
        self.views["dups"] = self._build_dups()
        self.current_tab = None
        self.select_tab("map", animate_tab=False)

    def select_tab(self, key, animate_tab=True):
        if self.tabs.value != key:
            self.tabs.select(key, notify=False)
        for k, view in self.views.items():
            if k != key:
                view.pack_forget()
        view = self.views[key]
        view.pack(fill="both", expand=True)
        self.current_tab = key
        if key == "old" and not self.old_loaded:
            self.find_old()

    # ---------------------------------------------------------------- карта

    def _build_map(self):
        view = tk.Frame(self, bg=w.BG)
        bar = tk.Frame(view, bg=w.BG)
        bar.pack(fill="x", padx=S(28), pady=(0, S(12)))
        drives = [d.letter for d in sysinfo.fixed_drives()] or [SYSTEM_DRIVE[0]]
        self.drive = SYSTEM_DRIVE[0] if SYSTEM_DRIVE[0] in drives else drives[0]
        w.Segmented(bar, [(d, f"{d}:") for d in drives], self._set_drive).pack(side="left")
        w.Button(bar, tr("dk.other_folder"), self._pick_folder, icon="folder").pack(side="left", padx=S(8))
        self.scan_btn = w.Button(bar, tr("dk.scan"), self.scan, kind="primary", icon="search")
        self.scan_btn.pack(side="right")
        self.spinner = w.Spinner(bar)
        self.spinner.pack(side="right", padx=S(10))
        self.scan_status = w.label(bar, "", 9, w.MUTED)
        self.scan_status.pack(side="right")
        self.target = f"{self.drive}:\\"

        crumbs_row = tk.Frame(view, bg=w.BG)
        crumbs_row.pack(fill="x", padx=S(28), pady=(0, S(8)))
        self.up_btn = w.Button(crumbs_row, "", self.go_up, small=True, icon="back")
        self.up_btn.pack(side="left", padx=(0, S(8)))
        self.up_btn.set_enabled(False)
        self.crumbs = tk.Frame(crumbs_row, bg=w.BG)
        self.crumbs.pack(side="left", fill="x", expand=True)

        body = tk.Frame(view, bg=w.BG)
        body.pack(fill="both", expand=True, padx=S(28), pady=(0, S(18)))
        side = w.Card(body, pad=14)
        side.pack(side="right", fill="y", padx=(S(14), 0))
        side.configure(width=S(300))
        self.side = side
        self.side_title = w.label(side.body, tr("dk.contents"), 11, bold=True)
        self.side_title.pack(anchor="w")
        self.side_total = w.label(side.body, "", 9, w.MUTED)
        self.side_total.pack(anchor="w", pady=(0, S(8)))
        self.side_list = tk.Frame(side.body, bg=w.CARD, width=S(270))
        self.side_list.pack(fill="both", expand=True)

        map_card = w.Card(body, pad=10)
        map_card.pack(side="left", fill="both", expand=True)
        self.map_card = map_card
        self.canvas = tk.Canvas(map_card.body, bg=w.CARD, highlightthickness=0, height=S(440))
        self.canvas.pack(fill="both", expand=True)
        self.tip = w.label(map_card.body, tr("dk.scan_hint"), 9, w.MUTED)
        self.tip.pack(anchor="w", pady=(S(8), 0))
        self.canvas.bind("<Configure>", lambda e: self._draw_map(animate_from=None))
        self.canvas.bind("<Motion>", self._on_motion)
        self.canvas.bind("<Leave>", lambda e: self._set_hover(None))
        self.canvas.bind("<Button-1>", self._on_click)
        self.canvas.bind("<Button-3>", self._on_right_click)
        return view

    def _set_drive(self, letter):
        self.target = f"{letter}:\\"
        self.scan()

    def _pick_folder(self):
        folder = filedialog.askdirectory(parent=self.app.root, title=tr("dk.folder_for"))
        if folder:
            self.target = os.path.normpath(folder)
            self.scan()

    def on_show(self):
        pass

    def _scan_button(self, scanning):
        self.scan_btn.kind = "danger" if scanning else "primary"
        self.scan_btn.icon = "cancel" if scanning else "search"
        self.scan_btn.command = self.stop_scan if scanning else self.scan
        self.scan_btn.set_text(tr("dk.stop") if scanning else tr("dk.scan"))

    def stop_scan(self):
        self.cancel = True
        self.scan_status.configure(text=tr("dk.stopping"))

    def scan(self):
        if self.scanning:
            return
        self.scanning = True
        self.cancel = False
        self._scan_button(True)
        self.spinner.start()
        self.scan_status.configure(text=tr("dk.scanning"))
        target = self.target

        def progress(stats, path):
            self.app.post(self.scan_status.configure,
                          text=f"{stats.files:,} {files_phrase(stats.files)} · {short(path, 40)}".replace(",", " "))

        self.app.bg(lambda: diskscan.scan(target, progress, lambda: self.cancel), self._scanned,
                   on_error=self._scan_end)

    def _scan_end(self):
        """Скидає «сканування»: і після результату, і після помилки у фоні."""
        self.scanning = False
        self.spinner.stop()
        self._scan_button(False)

    def _scanned(self, result):
        self._scan_end()
        self.root_node, self.stats = result
        files = self.stats.files
        self.scan_status.configure(
            text=(tr("dk.stopped") if self.cancel else "")
            + f"{human(self.root_node.size)} · {files:,} {files_phrase(files)}".replace(",", " ")
            + (tr("dk.denied", count=self.stats.denied) if self.stats.denied else ""))
        self.open_node(self.root_node, None)
        self.tip.configure(text=tr("dk.click_hint"))
        self._render_big()

    def open_node(self, node, from_rect):
        self.node = node
        self.up_btn.set_enabled(node.parent is not None)
        self._render_crumbs()
        self._render_side()
        self._draw_map(animate_from=from_rect)

    def go_up(self):
        if self.node and self.node.parent:
            self.open_node(self.node.parent, None)

    def _render_crumbs(self):
        for child in self.crumbs.winfo_children():
            child.destroy()
        chain = []
        n = self.node
        while n is not None:
            chain.append(n)
            n = n.parent
        for i, n in enumerate(reversed(chain)):
            if i:
                w.glyph(self.crumbs, "chevron", 8, w.FAINT).pack(side="left", padx=S(6))
            last = n is self.node
            lbl = w.label(self.crumbs, n.name, 10, w.TEXT if last else w.ACCENT, bold=last)
            lbl.pack(side="left")
            if not last:
                w.clickable(lbl, lambda e, n=n: self.open_node(n, None))

    def _render_side(self):
        for child in self.side_list.winfo_children():
            child.destroy()
        node = self.node
        self.side_title.configure(text=node.name)
        self.side_total.configure(text=f"{human(node.size)} · {tr('dk.node_counts', dirs=len(node.dirs), files=node.file_count)}")
        for i, (name, size, child, path) in enumerate(node.items(12)):
            row = tk.Frame(self.side_list, bg=w.CARD, pady=S(4))
            row.pack(fill="x")
            head = tk.Frame(row, bg=w.CARD)
            head.pack(fill="x")
            w.glyph(head, "folder" if child else "copy", 9,
                    w.GRAD[COLORS[i % len(COLORS)]][0]).pack(side="left", padx=(0, S(6)))
            w.label(head, short(name, 26), 9, bold=bool(child)).pack(side="left")
            w.label(head, human(size), 9, w.MUTED).pack(side="right")
            bar = w.Bar(row, 4, w.GRAD[COLORS[i % len(COLORS)]])
            bar.pack(fill="x", pady=(S(3), 0))
            row.after(40 * i, lambda b=bar, v=100 * size / max(node.size, 1): b.set(v, 101, 101, 500))
            if child:
                w.clickable(row, lambda e, c=child: self.open_node(c, None))

    def _draw_map(self, animate_from=None):
        c = self.canvas
        c.delete("all")
        if not self.node:
            return
        W, H = c.winfo_width(), c.winfo_height()
        if W < 20:
            return
        items = self.node.items(40)
        rects = diskscan.squarify([s for _, s, _, _ in items], 0, 0, W, H)
        self.rects = []
        for i, (item, rect) in enumerate(zip(items, rects)):
            self.rects.append((rect, item, COLORS[i % len(COLORS)]))
        if animate_from is None:
            self._paint_rects(1.0, None)
        else:
            w.animate(c, "zoom", 380, lambda t: self._paint_rects(t, animate_from), ease=w.ease_in_out)

    def _paint_rects(self, t, origin):
        c = self.canvas
        c.delete("all")
        W, H = c.winfo_width(), c.winfo_height()
        gap = S(2)
        for (x, y, rw, rh), (name, size, child, path), color in self.rects:
            if origin is not None:  # прямокутник «виростає» з того, по якому клікнули
                ox, oy, ow, oh = origin
                sx, sy = ox + x * ow / W, oy + y * oh / H
                x, y = sx + (x - sx) * t, sy + (y - sy) * t
                rw, rh = rw * (ow / W + (1 - ow / W) * t), rh * (oh / H + (1 - oh / H) * t)
            if rw < 2 or rh < 2:
                continue
            base, second = w.GRAD[color]
            fill = gfx.lerp_color(base, second, 0.35) if child else gfx.lerp_color(base, w.CARD, 0.45)
            c.create_rectangle(x + gap, y + gap, x + rw - gap, y + rh - gap, fill=fill, outline="")
            c.create_rectangle(x + gap, y + gap, x + rw - gap, y + gap + S(3), fill=base, outline="")
            if rw > S(70) and rh > S(38):
                c.create_text(x + S(10), y + S(14), text=short(name, int(rw / S(7))), anchor="w", fill="#ffffff",
                              font=(w.DISPLAY, 9))
                c.create_text(x + S(10), y + S(30), text=human(size), anchor="w", fill="#e6ecff", font=(w.FONT, 8))
        if self.hover is not None and t >= 1:
            self._outline(self.hover)

    def _outline(self, index):
        (x, y, rw, rh), *_ = self.rects[index]
        self.canvas.delete("hover")
        self.canvas.create_rectangle(x + 2, y + 2, x + rw - 2, y + rh - 2, outline="#ffffff", width=2, tags="hover")

    def _rect_at(self, ex, ey):
        for i, ((x, y, rw, rh), *_rest) in enumerate(self.rects):
            if x <= ex < x + rw and y <= ey < y + rh:
                return i
        return None

    def _on_motion(self, e):
        self._set_hover(self._rect_at(e.x, e.y))

    def _set_hover(self, index):
        if index == self.hover:
            return
        self.hover = index
        self.canvas.delete("hover")
        if index is None:
            self.tip.configure(text=tr("dk.click_hint") if self.node else "")
            self.canvas.configure(cursor="")
            return
        self._outline(index)
        _, (name, size, child, path), _ = self.rects[index]
        share = 100 * size / max(self.node.size, 1)
        self.tip.configure(text=f"{path or name} — {human(size)} ({share:.1f}%)"
                               + (tr("dk.click_open") if child else ""))
        self.canvas.configure(cursor="hand2" if child else "")

    def _on_click(self, e):
        i = self._rect_at(e.x, e.y)
        if i is None:
            return
        rect, (_, _, child, _), _ = self.rects[i]
        if child and (child.dirs or child.files):
            self.hover = None
            self.open_node(child, rect)

    def _on_right_click(self, e):
        i = self._rect_at(e.x, e.y)
        if i is None:
            return
        _, (name, size, child, path), _ = self.rects[i]
        if not path:
            return
        menu = tk.Menu(self, tearoff=0, bg=w.CARD, fg=w.TEXT, activebackground=w.ACCENT, activeforeground="#fff",
                       font=(w.FONT, 10), bd=0)
        menu.add_command(label=tr("dk.show_in_explorer"), command=lambda: shell_open("explorer.exe", f'/select,"{path}"'))
        menu.add_command(label=tr("dk.move_to_bin", size=human(size)),
                         command=lambda: self._recycle([path], size, child))
        try:
            menu.tk_popup(e.x_root, e.y_root)
        finally:
            # без release меню лишає граб, а віджети накопичуються при кожному правому кліку
            try:
                menu.grab_release()
            except tk.TclError:
                pass
            menu.destroy()

    def _recycle(self, paths, size, node=None):
        names = [os.path.basename(p) for p in paths]
        if not self.app.ask(tr("dk.recycle_ask"), tr("dk.recycle_body", size=human(size)),
                            ok=tr("dk.to_bin"), kind="warn", details=names):
            return

        def done(ok):
            if not ok:
                self.app.toast(tr("dk.recycle_failed"), "error")
                return
            self.app.history.add("files", tr("dk.recycled"), tr("dk.recycled_detail", count=len(paths),
                                                                           size=human(size)),
                                 bytes=size)
            self.app.toast(tr("dk.recycled_toast", size=human(size)))
            self._forget(paths, size, node)
        self.app.bg(lambda: diskscan.to_recycle_bin(paths), done)

    def _forget(self, paths, size, node):
        """Прибирає видалене з дерева, щоб карта одразу оновилась без повторного сканування."""
        current = self.node
        if current is None:
            return
        for p in paths:
            if node is not None and node in current.dirs:
                current.dirs.remove(node)
            else:
                current.files = [(s, n) for s, n in current.files if os.path.join(current.path, n) != p]
        n = current
        while n is not None:
            n.size -= size
            n = n.parent
        self.open_node(current, None)
        if self.stats:
            self.stats.top = [(s, p) for s, p in self.stats.top if p not in paths]
            self._render_big()

    # ---------------------------------------------------------------- найбільші файли

    def _build_big(self):
        view = tk.Frame(self, bg=w.BG)
        scroll = w.ScrollFrame(view)
        scroll.pack(fill="both", expand=True)
        self.big_card = w.Card(scroll.inner, tr("dk.big"), "photo", "orange", subtitle=tr("dk.big_sub"))
        self.big_card.pack(fill="x", pady=(0, S(16)))
        return view

    def _render_big(self):
        box = self.big_card.content
        for child in box.winfo_children():
            child.destroy()
        top = self.stats.top[:40] if self.stats else []
        self.big_card.subtitle.configure(text=tr("dk.big_sub2", count=len(top), target=self.target))
        biggest = top[0][0] if top else 1
        for i, (size, path) in enumerate(top):
            if i:
                w.reveal(tk.Frame(box, bg=w.BORDER, height=1), i, fill="x", padx=S(6))
            row = tk.Frame(box, bg=w.CARD, padx=S(6), pady=S(7))
            w.reveal(row, i, fill="x")
            ext = os.path.splitext(path)[1].lower().lstrip(".")[:4] or "?"
            w.Tile(row, None, COLORS[i % len(COLORS)], 34, letter=ext.upper()[:3]).pack(side="left", padx=(0, S(12)))
            w.Button(row, "", lambda p=path, s=size: self._recycle([p], s), kind="ghost", small=True,
                     icon="delete").pack(side="right")
            w.Button(row, "", lambda p=path: shell_open("explorer.exe", f'/select,"{p}"'), kind="ghost", small=True,
                     icon="folder").pack(side="right")
            right = tk.Frame(row, bg=w.CARD, width=S(160), height=S(34))
            right.pack(side="right", padx=S(10))
            right.pack_propagate(False)
            w.label(right, human(size), 10, bold=True, anchor="e").pack(fill="x")
            bar = w.Bar(right, 4, w.GRAD[COLORS[i % len(COLORS)]])
            bar.pack(fill="x", pady=(S(4), 0))
            row.after(30 * i, lambda b=bar, v=100 * size / biggest: b.set(v, 101, 101, 500))
            text = tk.Frame(row, bg=w.CARD)
            text.pack(side="left", fill="x", expand=True)
            w.label(text, os.path.basename(path), 10, bold=True).pack(anchor="w")
            w.label(text, short(os.path.dirname(path), 90), 8, w.FAINT).pack(anchor="w")
            w.hoverable(row)

    # ---------------------------------------------------------------- старі файли

    def _build_old(self):
        view = tk.Frame(self, bg=w.BG)
        self.old_loaded = False
        self.old_vars = []
        self.old_days = 90
        bar = tk.Frame(view, bg=w.BG)
        bar.pack(fill="x", padx=S(28), pady=(0, S(12)))
        self.old_folder = os.path.join(os.path.expanduser("~"), "Downloads")
        self.old_label = w.label(bar, tr("dk.folder", path=short(self.old_folder, 50)), 10)
        self.old_label.pack(side="left")
        w.Button(bar, tr("common.change"), self._pick_old_folder, small=True, icon="folder").pack(side="left", padx=S(8))
        w.Segmented(bar, [(30, tr("dk.d30")), (90, tr("dk.d90")), (180, tr("dk.d180")), (365, tr("dk.d365"))],
                    self._set_old_days, 90).pack(side="right")
        w.label(bar, tr("dk.untouched"), 9, w.MUTED).pack(side="right", padx=S(10))
        self.old_spinner = w.Spinner(bar)
        self.old_spinner.pack(side="right")

        footer = w.Card(view, pad=14)
        footer.pack(side="bottom", fill="x", padx=S(28), pady=(S(8), S(18)))
        self.old_summary = w.label(footer.body, "", 11, bold=True)
        self.old_summary.pack(side="left")
        self.old_delete = w.Button(footer.body, tr("dk.to_bin"), self._delete_old, kind="danger", icon="delete")
        self.old_delete.pack(side="right")
        self.old_delete.set_enabled(False)
        w.Button(footer.body, tr("su.off"), lambda: self._toggle_old(False), kind="ghost", small=True).pack(
            side="right", padx=S(8))
        w.Button(footer.body, tr("dk.check_all"), lambda: self._toggle_old(True), kind="ghost", small=True).pack(side="right")

        scroll = w.ScrollFrame(view)
        scroll.pack(fill="both", expand=True)
        self.old_box = scroll.inner
        return view

    def _pick_old_folder(self):
        folder = filedialog.askdirectory(parent=self.app.root, title=tr("dk.where_old"), initialdir=self.old_folder)
        if folder:
            self.old_folder = os.path.normpath(folder)
            self.old_label.configure(text=tr("dk.folder", path=short(self.old_folder, 50)))
            self.find_old()

    def _set_old_days(self, days):
        self.old_days = days
        self.find_old()

    def find_old(self):
        self.old_loaded = True
        self.old_spinner.start()
        for child in self.old_box.winfo_children():
            child.destroy()
        card = w.Card(self.old_box, pad=16)
        card.pack(fill="x")
        w.Skeleton(card.body, rows=5, height=22, gap=16, widths=(0.9, 0.75, 0.85)).pack(fill="x")
        folder, days = self.old_folder, self.old_days
        self.app.bg(lambda: diskscan.find_old_files(folder, days), self._render_old)

    def _render_old(self, files):
        self.old_spinner.stop()
        for child in self.old_box.winfo_children():
            child.destroy()
        self.old_vars = []
        if not files:
            card = w.Card(self.old_box, pad=22)
            card.pack(fill="x")
            w.Tile(card.body, "ok", "green", 40).pack(side="left", padx=(0, S(14)))
            w.label(card.body, tr("dk.old_none"), 12, bold=True).pack(side="left")
            self._update_old_summary()
            return
        total = sum(size for size, _, _ in files)
        shown = tr("dk.shown_200") if len(files) > 200 else ""
        w.label(self.old_box, tr("dk.old_found", count=len(files), files=files_phrase(len(files)),
                                               size=human(total), shown=shown),
                10, w.MUTED).pack(anchor="w", pady=(0, S(10)))
        card = w.Card(self.old_box, pad=6)
        card.pack(fill="x", pady=(0, S(16)))
        biggest = files[0][0] or 1
        for i, (size, path, age) in enumerate(files[:200]):
            if i:
                w.reveal(tk.Frame(card.body, bg=w.BORDER, height=1), i, fill="x", padx=S(8))
            row = tk.Frame(card.body, bg=w.CARD, padx=S(8), pady=S(7))
            w.reveal(row, i, fill="x")
            var = tk.BooleanVar(value=False)
            var.trace_add("write", lambda *_: self._update_old_summary())
            w.Toggle(row, var, width=36, height=20).pack(side="left", padx=(0, S(12)))
            ext = os.path.splitext(path)[1].lower().lstrip(".")[:3] or "?"
            w.Tile(row, None, COLORS[i % len(COLORS)], 32, letter=ext.upper()).pack(side="left", padx=(0, S(12)))
            w.Button(row, "", lambda p=path: shell_open("explorer.exe", f'/select,"{p}"'), kind="ghost", small=True,
                     icon="folder").pack(side="right")
            right = tk.Frame(row, bg=w.CARD, width=S(130), height=S(32))
            right.pack(side="right", padx=S(10))
            right.pack_propagate(False)
            w.label(right, human(size), 10, bold=True, anchor="e").pack(fill="x")
            bar = w.Bar(right, 4, w.GRAD[COLORS[i % len(COLORS)]])
            bar.pack(fill="x", pady=(S(4), 0))
            row.after(30 * min(i, 24), lambda b=bar, v=100 * size / biggest: b.set(v, 101, 101, 500))
            text = tk.Frame(row, bg=w.CARD)
            text.pack(side="left", fill="x", expand=True)
            head = tk.Frame(text, bg=w.CARD)
            head.pack(fill="x")
            w.label(head, short(os.path.basename(path), 60), 10, bold=True).pack(side="left")
            w.Chip(head, ago(age), "warn" if age >= 365 else "neutral", 7).pack(side="left", padx=S(8))
            rel = os.path.relpath(os.path.dirname(path), self.old_folder)
            if rel != ".":
                w.label(text, short(rel, 80), 8, w.FAINT).pack(anchor="w")
            w.hoverable(row)
            self.old_vars.append((var, path, size))
        self._update_old_summary()

    def _toggle_old(self, value):
        for var, _, _ in self.old_vars:
            var.set(value)

    def _update_old_summary(self):
        chosen = [(p, s) for var, p, s in self.old_vars if var.get()]
        total = sum(s for _, s in chosen)
        self.old_summary.configure(text=tr("dk.marked", count=len(chosen), files=files_phrase(len(chosen)),
                                              size=human(total)) if chosen else tr("dk.mark_hint"))
        self.old_delete.set_text(tr("dk.to_bin_size", size=human(total)) if total else tr("dk.to_bin"))
        self.old_delete.set_enabled(bool(chosen))

    def _delete_old(self):
        chosen = [(p, s) for var, p, s in self.old_vars if var.get()]
        if not chosen:
            return
        paths = [p for p, _ in chosen]
        total = sum(s for _, s in chosen)
        if not self.app.ask(tr("dk.old_ask"), tr("dk.bin_body", count=len(paths), files=files_phrase(len(paths)),
                                                      size=human(total)),
                            ok=tr("dk.to_bin"), kind="warn",
                            details=[os.path.basename(p) for p in paths]):
            return

        def done(ok):
            if ok:
                self.app.history.add("files", tr("dk.old_hist"), tr("dk.bin_detail", count=len(paths),
                                                                            files=files_phrase(len(paths)),
                                                                            size=human(total)), bytes=total)
                self.app.toast(tr("dk.freed", size=human(total)))
                w.confetti(self.app.root, 90)
            else:
                self.app.toast(tr("dk.partial_failed"), "error")
            self.find_old()
        self.app.bg(lambda: diskscan.to_recycle_bin(paths), done)

    # ---------------------------------------------------------------- дублікати

    def _build_dups(self):
        view = tk.Frame(self, bg=w.BG)
        bar = tk.Frame(view, bg=w.BG)
        bar.pack(fill="x", padx=S(28), pady=(0, S(12)))
        self.dup_folder = os.path.join(os.path.expanduser("~"), "Downloads")
        self.dup_label = w.label(bar, tr("dk.folder", path=self.dup_folder), 10)
        self.dup_label.pack(side="left")
        w.Button(bar, tr("common.change"), self._pick_dup_folder, small=True, icon="folder").pack(side="left", padx=S(8))
        self.dup_btn = w.Button(bar, tr("dk.find_dups"), self.find_dups, kind="primary", icon="search")
        self.dup_btn.pack(side="right")
        self.dup_spinner = w.Spinner(bar)
        self.dup_spinner.pack(side="right", padx=S(10))
        self.dup_status = w.label(bar, tr("dk.dup_hint"), 9, w.MUTED)
        self.dup_status.pack(side="right")

        footer = w.Card(view, pad=14)
        footer.pack(side="bottom", fill="x", padx=S(28), pady=(S(8), S(18)))
        self.dup_summary = w.label(footer.body, tr("dk.dup_marked_hint"), 11, bold=True)
        self.dup_summary.pack(side="left")
        self.dup_delete = w.Button(footer.body, tr("dk.to_bin"), self._delete_dups, kind="danger", icon="delete")
        self.dup_delete.pack(side="right")
        self.dup_delete.set_enabled(False)

        scroll = w.ScrollFrame(view)
        scroll.pack(fill="both", expand=True)
        self.dup_box = scroll.inner
        return view

    def _pick_dup_folder(self):
        folder = filedialog.askdirectory(parent=self.app.root, title=tr("dk.where_dups"), initialdir=self.dup_folder)
        if folder:
            self.dup_folder = os.path.normpath(folder)
            self.dup_label.configure(text=tr("dk.folder", path=self.dup_folder))

    def _dup_button(self, running):
        self.dup_btn.kind = "danger" if running else "primary"
        self.dup_btn.icon = "cancel" if running else "search"
        self.dup_btn.command = self.stop_dups if running else self.find_dups
        self.dup_btn.set_text(tr("dk.stop") if running else tr("dk.find_dups"))

    def stop_dups(self):
        self.dup_cancel = True
        self.dup_status.configure(text=tr("dk.stopping"))

    def find_dups(self):
        self.dup_cancel = False
        self._dup_button(True)
        self.dup_spinner.start()
        folder = self.dup_folder

        def progress(stage, a, b=None):
            text = f"{stage}: {a}" + (f" {tr('dk.of')} {b}" if b else "")
            self.app.post(self.dup_status.configure, text=text)

        self.app.bg(lambda: diskscan.find_duplicates(folder, progress=progress, cancel=lambda: self.dup_cancel),
                    self._render_dups)

    def _render_dups(self, groups):
        self._dup_button(False)
        self.dup_spinner.stop()
        if self.dup_cancel:
            self.dup_status.configure(text=tr("dk.search_stopped"))
            return
        self.dups = groups[:60]
        for child in self.dup_box.winfo_children():
            child.destroy()
        self.dup_vars = []
        waste = sum(size * (len(paths) - 1) for size, paths in groups)
        self.dup_status.configure(text=tr("dk.dup_found", count=len(groups), waste=human(waste)))
        if not groups:
            card = w.Card(self.dup_box, pad=22)
            card.pack(fill="x")
            w.Tile(card.body, "ok", "green", 40).pack(side="left", padx=(0, S(14)))
            w.label(card.body, tr("dk.dup_none"), 12, bold=True).pack(side="left")
        for gi, (size, paths) in enumerate(self.dups):
            card = w.Card(self.dup_box, tr("dk.copies", count=len(paths), size=human(size)),
                          "copy", COLORS[gi % len(COLORS)],
                          subtitle=tr("dk.can_free", size=human(size * (len(paths) - 1))), pad=14)
            w.reveal(card, gi, fill="x", pady=(0, S(12)))
            for i, path in enumerate(paths):
                row = tk.Frame(card.content, bg=w.CARD, pady=S(3))
                row.pack(fill="x")
                var = tk.BooleanVar(value=i > 0)  # першу копію лишаємо
                var.trace_add("write", lambda *_: self._update_dup_summary())
                w.Toggle(row, var, width=36, height=20).pack(side="left", padx=(0, S(10)))
                w.label(row, short(path, 95), 9).pack(side="left")
                if i == 0:
                    w.Chip(row, tr("dk.keep"), "ok", 7).pack(side="left", padx=S(8))
                w.Button(row, "", lambda p=path: shell_open("explorer.exe", f'/select,"{p}"'), kind="ghost",
                         small=True, icon="folder").pack(side="right")
                self.dup_vars.append((var, path, size))
        self._update_dup_summary()

    def _update_dup_summary(self):
        chosen = [(p, s) for var, p, s in self.dup_vars if var.get()]
        total = sum(s for _, s in chosen)
        self.dup_summary.configure(text=tr("dk.marked", count=len(chosen), files=files_phrase(len(chosen)),
                                              size=human(total)))
        self.dup_delete.set_text(tr("dk.to_bin_size", size=human(total)) if total else tr("dk.to_bin"))
        self.dup_delete.set_enabled(bool(chosen))

    def _delete_dups(self):
        chosen = [(p, s) for var, p, s in self.dup_vars if var.get()]
        if not chosen:
            return
        paths = [p for p, _ in chosen]
        total = sum(s for _, s in chosen)
        if not self.app.ask(tr("dk.dup_ask"), tr("dk.bin_body", count=len(paths), files=files_phrase(len(paths)),
                                                     size=human(total)),
                            ok=tr("dk.to_bin"), kind="warn",
                            details=[os.path.basename(p) for p in paths]):
            return

        def done(ok):
            if ok:
                self.app.history.add("files", tr("dk.dup_hist"), tr("dk.bin_detail", count=len(paths),
                                                                          files=files_phrase(len(paths)),
                                                                          size=human(total)), bytes=total)
                self.app.toast(tr("dk.freed", size=human(total)))
                w.confetti(self.app.root, 90)
                self.find_dups()
            else:
                self.app.toast(tr("dk.dup_failed"), "error")
        self.app.bg(lambda: diskscan.to_recycle_bin(paths), done)
