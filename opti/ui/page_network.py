"""Сторінка «Мережа»: швидкість наживо, підключення, пінг, тест швидкості, тест і зміна DNS."""

import tkinter as tk

from .. import network
from ..common import human
from ..i18n import t as tr
from . import widgets as w
from .widgets import S

CURRENT_DNS = "__current__"  # службовий ключ псевдогрупи «поточні сервери» у списку DNS


def dns_label(key):
    """Назва рядка DNS: убудована назва сервісу або підпис «Поточний» поточною мовою."""
    return tr("net.dns_current") if key == CURRENT_DNS else key


def speed(n):
    return f"{human(n)}{tr('unit.per_sec')}"


class NetworkPage(tk.Frame):
    def __init__(self, parent, app):
        super().__init__(parent, bg=w.BG)
        self.app = app
        self.loaded = False
        self.nics = []
        self.dns_rows = {}
        self.testing = False

        actions = w.page_header(self, "Мережа", "Швидкість, пінг і найшвидший DNS-сервер", "globe", "cyan", page="network")
        self.spinner = w.Spinner(actions)
        self.spinner.pack(side="left", padx=(0, S(10)))
        w.Button(actions, tr("net.ping"), self.run_ping, icon="speed").pack(side="left", padx=(0, S(8)))
        w.Button(actions, tr("net.dns_test"), self.run_dns_test, kind="primary", icon="globe").pack(side="left")

        scroll = w.ScrollFrame(self)
        scroll.pack(fill="both", expand=True)
        body = scroll.inner

        self.warn_box = tk.Frame(body, bg=w.BG)
        self.warn_box.pack(fill="x")

        top = tk.Frame(body, bg=w.BG)
        top.pack(fill="x", pady=(0, S(16)))
        top.columnconfigure(0, weight=3, uniform="net")
        top.columnconfigure(1, weight=2, uniform="net")

        live = w.Card(top, tr("net.live"), "download", "cyan", subtitle=tr("net.live_sub"))
        live.grid(row=0, column=0, sticky="nsew", padx=(0, S(8)))
        self.speed = {}
        for key, title, color in (("down", tr("net.down"), w.CYAN), ("up", tr("net.up"), w.VIOLET)):
            head = tk.Frame(live.content, bg=w.CARD)
            head.pack(fill="x")
            w.label(head, title, 9, w.MUTED).pack(side="left")
            value = w.label(head, "—", 13, bold=True, anchor="e")
            value.pack(side="right")
            spark = w.Sparkline(live.content, 58, color)
            spark.pack(fill="x", pady=(S(2), S(10)))
            self.speed[key] = (value, spark)

        self.conn = w.Card(top, tr("net.conn"), "wifi", "blue")
        self.conn.grid(row=0, column=1, sticky="nsew", padx=(S(8), 0))
        w.Skeleton(self.conn.content, rows=5, height=12).pack(fill="x")

        self.ping_card = w.Card(body, tr("net.ping_card"), "speed", "green", subtitle=tr("net.ping_sub"))
        self.ping_card.pack(fill="x", pady=(0, S(16)))
        self.ping_rows = {}
        for name, host in network.PING_TARGETS:
            row = tk.Frame(self.ping_card.content, bg=w.CARD, pady=S(4))
            row.pack(fill="x")
            w.label(row, name, 10, bold=True, width=14).pack(side="left")
            w.label(row, host, 9, w.FAINT, width=14).pack(side="left")
            value = w.label(row, "—", 10, bold=True, anchor="e", width=8)
            value.pack(side="right")
            bar = w.Bar(row, 6, w.GRAD["green"])
            bar.pack(side="left", fill="x", expand=True, padx=S(12))
            self.ping_rows[host] = (value, bar)

        self.speed_card = w.Card(body, tr("net.speed_card"), "download", "blue", subtitle=tr("net.speed_sub"))
        self.speed_card.pack(fill="x", pady=(0, S(16)))
        self.speed_btn = w.Button(self.speed_card.actions, tr("net.speed_start"), self.run_speed_test, small=True,
                                  icon="play")
        self.speed_btn.pack(side="right")
        self.speedtest = {}
        cells = tk.Frame(self.speed_card.content, bg=w.CARD)
        cells.pack(fill="x")
        for i, (key, title, grad) in enumerate((("down", tr("net.down"), "cyan"), ("up", tr("net.up"), "violet"))):
            cells.columnconfigure(i, weight=1, uniform="speedtest")
            cell = tk.Frame(cells, bg=w.CARD)
            cell.grid(row=0, column=i, sticky="ew", padx=(0 if i == 0 else S(12), 0 if i else S(12)))
            w.label(cell, title.upper(), 7, w.FAINT, bold=True).pack(anchor="w")
            value = w.label(cell, "—", 18, bold=True)
            value.pack(anchor="w")
            bar = w.Bar(cell, 6, w.GRAD[grad])
            bar.pack(fill="x", pady=(S(4), 0))
            self.speedtest[key] = (value, bar)
        self.speed_hint = w.label(self.speed_card.content, tr("net.speed_warn"), 9, w.FAINT, wrap=True)
        self.speed_hint.pack(fill="x", pady=(S(10), 0))

        self.dns_card = w.Card(body, tr("net.dns_card"), "globe", "violet", subtitle=tr("net.dns_sub"))
        self.dns_card.pack(fill="x", pady=(0, S(24)))
        self.revert_btn = w.Button(self.dns_card.actions, tr("net.revert"), self.revert_dns, small=True,
                                   icon="restore")
        self.dns_list = tk.Frame(self.dns_card.content, bg=w.CARD)
        self.dns_list.pack(fill="x")
        self.dns_hint = w.label(self.dns_card.content, tr("net.dns_hint"), 9, w.FAINT)
        self.dns_hint.pack(anchor="w", pady=(S(8), 0))

    # ---------------------------------------------------------------- дані

    def on_show(self):
        if not self.loaded:
            self.refresh()

    def on_tick(self):
        m = self.app.monitor
        self.speed["down"][0].configure(text=speed(m.last(m.net_down)))
        self.speed["down"][1].set(m.net_down, max(max(m.net_down, default=0), 64 * 1024))
        self.speed["up"][0].configure(text=speed(m.last(m.net_up)))
        self.speed["up"][1].set(m.net_up, max(max(m.net_up, default=0), 64 * 1024))

    def refresh(self):
        self.loaded = True
        self.spinner.start()
        self.app.bg(network.adapters, self._render_conn)
        self.run_ping()

    def _servers(self):
        current = sorted({ip for n in self.nics for ip in n.get("DNS", [])})
        servers = dict(network.DNS_PROVIDERS)
        if current and not network.provider_of(current):
            servers = {CURRENT_DNS: current, **servers}
        return servers, current

    def _render_conn(self, nics):
        self.spinner.stop()
        self.nics = nics
        box = self.conn.content
        for child in box.winfo_children():
            child.destroy()
        for child in self.warn_box.winfo_children():
            child.destroy()
        for tip in network.link_warnings(nics):
            card = w.Card(self.warn_box, pad=12, fill=w.BANNER_BG, border=w.BANNER_BORDER)
            card.pack(fill="x", pady=(0, S(14)))
            w.Tile(card.body, "warn", "amber", 30).pack(side="left", padx=(0, S(12)))
            w.label(card.body, tip, 10, w.BANNER_FG, wrap=True).pack(side="left", fill="x", expand=True)
        if not nics:
            w.label(box, tr("net.no_conn"), 10, w.MUTED).pack(anchor="w")
        for n in nics:
            w.label(box, n.get("Alias", ""), 13, bold=True).pack(anchor="w")
            w.label(box, n.get("Desc", ""), 9, w.MUTED, wrap=True).pack(fill="x")
            grid = tk.Frame(box, bg=w.CARD)
            grid.pack(fill="x", pady=(S(10), 0))
            dns = n.get("DNS") or []
            provider = network.provider_of(dns)
            rows = [(tr("net.ip"), n.get("IPv4") or "—"), (tr("net.router"), n.get("Gateway") or "—"),
                    (tr("net.line_speed"), n.get("Speed") or "—"),
                    ("DNS", ", ".join(dns) + (f"  ({provider})" if provider else "") if dns else tr("net.auto_dns"))]
            for r, (k, v) in enumerate(rows):
                w.label(grid, k, 9, w.MUTED).grid(row=r, column=0, sticky="w", pady=S(2))
                w.label(grid, v, 9, bold=True).grid(row=r, column=1, sticky="w", padx=(S(14), 0), pady=S(2))
        self._render_dns({})

    def _render_dns(self, results, best=None):
        for child in self.dns_list.winfo_children():
            child.destroy()
        servers, current = self._servers()
        times = [t for t in results.values() if t]
        slowest = max(times) if times else 1
        current_provider = network.provider_of(current) or (CURRENT_DNS if current else None)
        for i, (name, ips) in enumerate(servers.items()):
            if i:
                w.separator(self.dns_list, padx=S(4))
            row = tk.Frame(self.dns_list, bg=w.CARD, padx=S(4), pady=S(7))
            row.pack(fill="x")
            head = tk.Frame(row, bg=w.CARD, width=S(250), height=S(36))
            head.pack(side="left")
            head.pack_propagate(False)
            title = tk.Frame(head, bg=w.CARD)
            title.pack(fill="x")
            w.label(title, dns_label(name), 10, bold=True).pack(side="left")
            if name == current_provider:
                w.Chip(title, tr("net.now"), "cyan", 7).pack(side="left", padx=S(6))
            if name == best:
                w.Chip(title, tr("net.fastest"), "ok", 7).pack(side="left", padx=S(6))
            w.label(head, "  ·  ".join(ips), 8, w.FAINT).pack(anchor="w")
            if name not in (CURRENT_DNS, current_provider):
                w.Button(row, tr("net.apply"), lambda n=name: self.apply_dns(n), small=True,
                         kind="primary" if name == best else "secondary").pack(side="right")
            value = w.label(row, "—" if name not in results else (f"{results[name]:.0f} {tr('unit.ms')}"
                                                                     if results[name] else tr("net.no_answer")),
                            10, bold=True, anchor="e", width=12)
            value.pack(side="right", padx=S(10))
            bar = w.Bar(row, 6, w.GRAD["green"] if name == best else w.GRAD["brand"])
            bar.pack(side="left", fill="x", expand=True, padx=S(12))
            if results.get(name):
                row.after(80 * i, lambda b=bar, v=100 * results[name] / slowest: b.set(v, 101, 101, 700))
        if self.app.backup.has(network.BACKUP_KEY):
            self.revert_btn.pack(side="right")
        else:
            self.revert_btn.pack_forget()

    # ---------------------------------------------------------------- дії

    def run_ping(self):
        def work():
            return {host: network.ping(host) for _, host in network.PING_TARGETS}

        def done(result):
            worst = max([v for v in result.values() if v] + [1])
            for host, ms in result.items():
                value, bar = self.ping_rows[host]
                value.configure(text=f"{ms:.0f} {tr('unit.ms')}" if ms is not None else tr("net.no_ping"),
                                fg=w.OK_FG if ms is not None and ms < 40 else w.WARN_FG if ms else w.ERR_FG)
                bar.colors = w.GRAD["green" if ms is not None and ms < 40 else "amber"]
                bar.set(100 * (ms or 0) / max(worst, 50), 101, 101, 700)
        self.app.bg(work, done)

    def _show_speed(self, key, value, scale):
        label, bar = self.speedtest[key]
        unit = tr("unit.mbit")
        label.configure(text=f"{value:.0f} {unit}" if value >= 10 else f"{value:.1f} {unit}")
        bar.set(min(100, 100 * value / scale), 101, 101, 250)

    def run_speed_test(self):
        if self.testing:
            return
        self.testing = True
        self.speed_btn.set_enabled(False)
        self.spinner.start()
        for label, bar in self.speedtest.values():
            label.configure(text="—")
            bar.set(0, 101, 101, 250)
        self.speed_hint.configure(text=tr("net.measuring_down"))
        top = {"value": 100.0}  # шкала смуг: 100 Мбіт/с або більше, якщо швидкість вища

        def progress(phase, value):
            top["value"] = max(top["value"], value * 1.2)
            self.app.post(self._show_speed, phase, value, top["value"])
            if phase == "up":
                self.app.post(self.speed_hint.configure, {"text": tr("net.measuring_up")})

        def work():
            try:
                return network.speed_test(progress)
            except Exception as e:
                return e

        def done(result):
            self._test_end()
            if isinstance(result, Exception):
                self.speed_hint.configure(text=tr("net.measure_failed"))
                return
            scale = max(100.0, result["down"] * 1.2, result["up"] * 1.2)
            self._show_speed("down", result["down"], scale)
            self._show_speed("up", result["up"], scale)
            self.speed_hint.configure(text=tr("net.speed_done", traffic=human(result["traffic"])))
            self.app.history.add("network", tr("net.speed_hist"),
                                 f"{result['down']:.0f} / {result['up']:.0f} {tr('unit.mbit')}")
        self.app.bg(work, done, on_error=self._test_end)

    def _test_end(self):
        """Кінець вимірювання швидкості — і за результатом, і за помилкою."""
        self.testing = False
        self.speed_btn.set_enabled(True)
        self.spinner.stop()

    def run_dns_test(self):
        if self.testing:
            return
        self.testing = True
        self.spinner.start()
        servers, _ = self._servers()
        partial = {}

        def progress(i, total, name, ms):
            partial[name] = ms
            self.app.post(self.dns_hint.configure, text=tr("net.dns_checking", name=dns_label(name),
                                                                     done=i, total=total))

        def done(results):
            self._testing_failed()
            ok = {k: v for k, v in results.items() if v}
            best = min(ok, key=ok.get) if ok else None
            self._render_dns(results, best)
            if best:
                self.dns_hint.configure(text=tr("net.dns_best", name=dns_label(best), ms=f"{ok[best]:.0f}",
                                                          queries=len(network.TEST_DOMAINS) * 2))
        self.app.bg(lambda: network.benchmark(servers, progress=progress), done,
                   on_error=self._testing_failed)

    def _testing_failed(self):
        """Тест DNS упав у фоні: повертаємо сторінку в робочий стан."""
        self.testing = False
        self.spinner.stop()

    def apply_dns(self, name):
        if not self.nics:
            return
        servers = network.DNS_PROVIDERS[name]
        if not self.app.ask(tr("net.dns_ask", name=dns_label(name)),
                            tr("net.dns_ask_body", servers=", ".join(servers),
                               nics=", ".join(n["Alias"] for n in self.nics)),
                            ok=tr("net.apply")):
            return

        def done(code):
            if code == 0:
                self.app.history.add("dns", tr("net.dns_hist", name=dns_label(name)), ", ".join(servers))
                self.app.toast(tr("net.dns_changed", name=dns_label(name)))
                self.refresh()
            elif code is not None:
                self.app.toast(tr("net.dns_failed", code=code), "error")
        self.app.bg(lambda: network.apply_dns(self.app.reg, self.app.backup, self.nics, servers), done)

    def revert_dns(self):
        def done(code):
            if code == 0:
                self.app.history.add("dns", tr("net.dns_reverted"))
                self.app.toast(tr("net.dns_reverted"))
                self.refresh()
            elif code is not None:
                self.app.toast(tr("net.failed_code", code=code), "error")
        self.app.bg(lambda: network.revert_dns(self.app.backup), done)
