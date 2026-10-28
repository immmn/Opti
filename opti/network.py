"""Мережа: адаптери, пінг (ICMP через WinAPI), тест і зміна DNS-серверів, тест швидкості."""

import ctypes
import json
import os
import random
import socket
import statistics
import struct
import threading
import time
import urllib.request

from .common import log, run_ps, run_ps_elevated
from .i18n import t as tr

DNS_PROVIDERS = {
    "Cloudflare": ["1.1.1.1", "1.0.0.1"],
    "Google": ["8.8.8.8", "8.8.4.4"],
    "Quad9": ["9.9.9.9", "149.112.112.112"],
    "AdGuard": ["94.140.14.14", "94.140.15.15"],
    "OpenDNS": ["208.67.222.222", "208.67.220.220"],
}
TEST_DOMAINS = ["google.com", "youtube.com", "wikipedia.org", "github.com", "microsoft.com", "steampowered.com"]
PING_TARGETS = [("Cloudflare", "1.1.1.1"), ("Google DNS", "8.8.8.8"), ("google.com", "google.com")]
BACKUP_KEY = "dns"


# ---------------------------------------------------------------- DNS

def build_query(domain, qid):
    header = struct.pack(">HHHHHH", qid, 0x0100, 1, 0, 0, 0)  # стандартний рекурсивний запит
    question = b"".join(bytes([len(p)]) + p.encode("ascii") for p in domain.strip(".").split("."))
    return header + question + b"\x00" + struct.pack(">HH", 1, 1)  # тип A, клас IN


def parse_response(data, qid):
    """Код відповіді (rcode) або None, якщо це не відповідь на наш запит."""
    if len(data) < 12:
        return None
    rid, flags = struct.unpack(">HH", data[:4])
    if rid != qid or not flags & 0x8000:
        return None
    return flags & 0x000F


def dns_time(server, domain, timeout=1.5):
    """Час відповіді DNS-сервера в мс або None."""
    qid = random.randint(0, 0xFFFF)
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
        s.settimeout(timeout)
        start = time.perf_counter()
        try:
            s.sendto(build_query(domain, qid), (server, 53))
            while True:
                data, _ = s.recvfrom(1024)
                rcode = parse_response(data, qid)
                if rcode is not None:
                    return (time.perf_counter() - start) * 1000 if rcode == 0 else None
        except OSError:
            return None


def benchmark(servers, rounds=2, progress=None):
    """{назва: медіана мс або None}. servers — {назва: [ip, ...]} (тестується перший ip)."""
    result = {}
    for i, (name, ips) in enumerate(servers.items()):
        times = [dns_time(ips[0], d) for _ in range(rounds) for d in TEST_DOMAINS]
        ok = [t for t in times if t is not None]
        result[name] = statistics.median(ok) if len(ok) >= len(times) // 2 else None
        if progress:
            progress(i + 1, len(servers), name, result[name])
    return result


# ---------------------------------------------------------------- пінг

class ICMP_ECHO_REPLY(ctypes.Structure):
    _fields_ = [("Address", ctypes.c_ulong), ("Status", ctypes.c_ulong), ("RoundTripTime", ctypes.c_ulong),
                ("DataSize", ctypes.c_ushort), ("Reserved", ctypes.c_ushort), ("Data", ctypes.c_void_p),
                ("Ttl", ctypes.c_ubyte), ("Tos", ctypes.c_ubyte), ("Flags", ctypes.c_ubyte),
                ("OptionsSize", ctypes.c_ubyte), ("OptionsData", ctypes.c_void_p)]


def ping(host, timeout_ms=1000):
    """Час відгуку в мс (ICMP, без прав адміністратора) або None."""
    try:
        ip = socket.gethostbyname(host)
    except OSError:
        return None
    iphlp = ctypes.windll.iphlpapi
    iphlp.IcmpCreateFile.restype = ctypes.c_void_p
    iphlp.IcmpSendEcho.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_void_p, ctypes.c_ushort,
                                   ctypes.c_void_p, ctypes.c_void_p, ctypes.c_ulong, ctypes.c_ulong]
    iphlp.IcmpCloseHandle.argtypes = [ctypes.c_void_p]
    handle = iphlp.IcmpCreateFile()
    if not handle:
        return None
    try:
        payload = b"opti-ping-32bytes-of-data-here!!"
        size = ctypes.sizeof(ICMP_ECHO_REPLY) + len(payload) + 8
        reply = ctypes.create_string_buffer(size)
        addr = struct.unpack("<I", socket.inet_aton(ip))[0]
        if iphlp.IcmpSendEcho(handle, addr, payload, len(payload), None, reply, size, timeout_ms) == 0:
            return None
        echo = ICMP_ECHO_REPLY.from_buffer(reply)
        return float(echo.RoundTripTime) if echo.Status == 0 else None
    finally:
        iphlp.IcmpCloseHandle(handle)


# ---------------------------------------------------------------- адаптери

ADAPTERS_PS = (
    "Get-NetIPConfiguration | Where-Object { $_.IPv4DefaultGateway -ne $null -and $_.NetAdapter.Status -eq 'Up' } | "
    "ForEach-Object { [pscustomobject]@{ Index = $_.InterfaceIndex; Alias = $_.InterfaceAlias; "
    "Desc = $_.InterfaceDescription; IPv4 = [string]($_.IPv4Address | Select-Object -First 1).IPAddress; "
    "Gateway = [string]($_.IPv4DefaultGateway | Select-Object -First 1).NextHop; "
    "DNS = @($_.DNSServer | Where-Object AddressFamily -eq 2 | ForEach-Object { $_.ServerAddresses }); "
    "Guid = [string]$_.NetAdapter.InterfaceGuid; Speed = [string]$_.NetAdapter.LinkSpeed } } | "
    "ConvertTo-Json -Depth 4")


def adapters():
    code, out = run_ps(ADAPTERS_PS, timeout=30)
    start = min([i for i in (out.find("["), out.find("{")) if i >= 0], default=-1)
    if start < 0:
        return []
    try:
        data = json.loads(out[start:])
    except ValueError:
        return []
    return [data] if isinstance(data, dict) else data


def link_warnings(nics):
    """Підказки про швидкість з'єднання: гігабітна карта на 100 Мбіт/с — майже завжди кабель."""
    tips = []
    for n in nics:
        speed, desc = str(n.get("Speed", "")), str(n.get("Desc", "")).lower()
        fast_card = any(k in desc for k in ("gbe", "gigabit", "2.5g", "2.5 g", "10g", "killer"))
        if speed.startswith("100 Mbps") and fast_card:
            tips.append(tr("net.link_warning", desc=n.get("Desc")))
    return tips


def static_dns(reg, guid):
    """Чи DNS задані вручну (а не отримані від роутера автоматично)."""
    r = reg.read("HKLM", rf"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces\{guid}", "NameServer")
    return bool(r and str(r[1]).strip())


def provider_of(servers):
    for name, ips in DNS_PROVIDERS.items():
        if servers and servers[0] in ips:
            return name
    return None


def _ps_list(items):
    """Список рядків для PowerShell. Апостроф екранується подвоєнням — інакше значення
    з лапкою (наприклад, назва мережі) розірве команду."""
    return "@(" + ",".join("'" + i.replace("'", "''") + "'" for i in items) + ")"


def apply_dns(reg, backup, nics, servers):
    """Встановлює DNS на адаптерах. Початковий стан зберігається для відкату. Повертає код або None."""
    if not backup.has(BACKUP_KEY):
        backup.set(BACKUP_KEY, {str(n["Index"]): {"static": static_dns(reg, n["Guid"]), "servers": n["DNS"] or []}
                                for n in nics})
    script = "; ".join(f"Set-DnsClientServerAddress -InterfaceIndex {n['Index']} -ServerAddresses {_ps_list(servers)}"
                       for n in nics) + "; Clear-DnsClientCache"
    code = run_ps_elevated(script)
    if code == 0:
        log(f"DNS змінено на {', '.join(servers)}")
    return code


def revert_dns(backup):
    saved = backup.get(BACKUP_KEY)
    if not saved:
        return 0
    parts = []
    for index, state in saved.items():
        if state["static"] and state["servers"]:
            parts.append(f"Set-DnsClientServerAddress -InterfaceIndex {int(index)} "
                         f"-ServerAddresses {_ps_list(state['servers'])}")
        else:
            parts.append(f"Set-DnsClientServerAddress -InterfaceIndex {int(index)} -ResetServerAddresses")
    code = run_ps_elevated("; ".join(parts) + "; Clear-DnsClientCache")
    if code == 0:
        backup.remove(BACKUP_KEY)
        log("DNS повернуто як було")
    return code


# ---------------------------------------------------------------- тест швидкості

SPEED_DOWN = "https://speed.cloudflare.com/__down?bytes={}"
SPEED_UP = "https://speed.cloudflare.com/__up"
SPEED_HEADERS = {"User-Agent": "Opti", "Content-Type": "application/octet-stream"}


def mbps(nbytes, seconds):
    return nbytes * 8 / seconds / 1e6 if seconds > 0 else 0.0


def _measure(worker, seconds, streams, warmup, progress, phase):
    """Запускає streams потоків worker(add, deadline) і рахує швидкість без перших warmup секунд
    (поки TCP розганяється). progress(phase, Мбіт/с) — приблизно 4 рази на секунду."""
    lock = threading.Lock()
    total = [0]
    errors = []
    start = time.perf_counter()
    deadline = start + seconds

    def add(n):
        with lock:
            total[0] += n

    def run_worker():
        try:
            worker(add, deadline)
        except Exception as e:  # обрив зв'язку, таймаут, блокування сервера
            errors.append(e)

    threads = [threading.Thread(target=run_worker, daemon=True) for _ in range(streams)]
    for t in threads:
        t.start()
    mark_time, mark_bytes = None, 0
    while any(t.is_alive() for t in threads):
        time.sleep(0.25)
        now = time.perf_counter()
        if mark_time is None and now - start >= warmup:
            with lock:
                mark_time, mark_bytes = now, total[0]
        if progress and mark_time is not None and now > mark_time:
            progress(phase, mbps(total[0] - mark_bytes, now - mark_time))
    end = time.perf_counter()
    if mark_time is None or end - mark_time < 0.5:  # тест обірвався ще під час розгону
        mark_time, mark_bytes = start, 0
    if total[0] == 0 and errors:
        raise errors[0]
    return mbps(total[0] - mark_bytes, end - mark_time), total[0]


def _download(add, deadline, chunk=25_000_000):
    while time.perf_counter() < deadline:
        req = urllib.request.Request(SPEED_DOWN.format(chunk), headers=SPEED_HEADERS)
        with urllib.request.urlopen(req, timeout=10) as r:
            while time.perf_counter() < deadline:
                block = r.read(65536)
                if not block:
                    break
                add(len(block))


def _upload(add, deadline, chunk=2_000_000):
    data = os.urandom(chunk)
    while time.perf_counter() < deadline:
        req = urllib.request.Request(SPEED_UP, data=data, headers=SPEED_HEADERS)
        with urllib.request.urlopen(req, timeout=15) as r:
            r.read()
        add(chunk)


def speed_test(progress=None, seconds=8, streams=4):
    """Швидкість завантаження й відвантаження до найближчого сервера Cloudflare, Мбіт/с.

    Повертає {"down": …, "up": …, "traffic": байт}. Витрачає приблизно (швидкість × 2 × seconds) трафіку.
    """
    down, got = _measure(_download, seconds, streams, 2, progress, "down")
    up, sent = _measure(_upload, seconds, streams, 2, progress, "up")
    log(f"Тест швидкості: {down:.0f} / {up:.0f} Мбіт/с")
    return {"down": down, "up": up, "traffic": got + sent}
