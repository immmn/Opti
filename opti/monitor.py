"""Живі показники: процесор, пам'ять, диск, мережа (psutil) та відеокарта NVIDIA (nvidia-smi)."""

import csv
import shutil
import threading
import time
from collections import deque

import psutil

from .common import run

HISTORY = 90  # секунд історії для графіків

NVIDIA_FIELDS = ["name", "driver_version", "temperature.gpu", "utilization.gpu", "memory.used",
                 "memory.total", "clocks.gr", "power.draw", "fan.speed"]


def parse_nvidia(output):
    """Розбирає CSV-рядок nvidia-smi у словник (перша відеокарта).

    Розбиваємо через csv, а не split(","): у назві відеокарти може бути кома
    («NVIDIA GeForce RTX 4070 Ti SUPER, DCH»), і звичайний split зсуває всі поля.
    """
    line = next((l for l in output.splitlines() if l.strip()), "")
    try:
        parts = [p.strip() for p in next(csv.reader([line]))]
    except (csv.Error, StopIteration):
        return None
    if len(parts) != len(NVIDIA_FIELDS):
        return None

    def num(v):
        try:
            return float(v)
        except ValueError:
            return None  # «[N/A]» тощо

    d = dict(zip(NVIDIA_FIELDS, parts))
    return {"name": d["name"], "driver": d["driver_version"], "temp": num(d["temperature.gpu"]),
            "util": num(d["utilization.gpu"]), "mem_used": num(d["memory.used"]),
            "mem_total": num(d["memory.total"]), "clock": num(d["clocks.gr"]),
            "power": num(d["power.draw"]), "fan": num(d["fan.speed"])}


def nvidia_query():
    if not shutil.which("nvidia-smi"):
        return None
    code, out = run(["nvidia-smi", f"--query-gpu={','.join(NVIDIA_FIELDS)}",
                     "--format=csv,noheader,nounits"], timeout=10)
    return parse_nvidia(out) if code == 0 else None


class Monitor:
    """Раз на секунду (через sample()) оновлює показники та історію для графіків."""

    def __init__(self):
        self.cpu = deque(maxlen=HISTORY)
        self.ram = deque(maxlen=HISTORY)
        self.disk = deque(maxlen=HISTORY)      # байт/с (читання + запис)
        self.net_down = deque(maxlen=HISTORY)  # байт/с
        self.net_up = deque(maxlen=HISTORY)
        self.gpu_util = deque(maxlen=HISTORY // 2)  # nvidia-smi опитується раз на 2 с
        self.gpu = None                        # останні дані nvidia-smi
        self.gpu_available = None              # None — ще невідомо
        self._want_gpu = False
        self._prev = None
        self._stopped = False
        psutil.cpu_percent(None)
        threading.Thread(target=self._gpu_loop, daemon=True).start()

    def stop(self):
        self._stopped = True

    @property
    def want_gpu(self):
        return self._want_gpu

    @want_gpu.setter
    def want_gpu(self, value):
        """Сторінка закрита -> чистимо історію GPU, щоб графік не склеював старі точки через розриви часу."""
        value = bool(value)
        if self._want_gpu and not value:
            self.gpu_util.clear()
        self._want_gpu = value

    def sample(self):
        now = time.perf_counter()
        disk = psutil.disk_io_counters()
        net = psutil.net_io_counters()
        cpu = psutil.cpu_percent(None)
        mem = psutil.virtual_memory()
        self.cpu.append(cpu)
        self.ram.append(mem.percent)
        self.mem = mem
        if self._prev:
            t0, d0, n0 = self._prev
            dt = max(now - t0, 1e-3)
            if disk and d0:
                self.disk.append(max(0, (disk.read_bytes + disk.write_bytes - d0.read_bytes - d0.write_bytes) / dt))
            self.net_down.append(max(0, (net.bytes_recv - n0.bytes_recv) / dt))
            self.net_up.append(max(0, (net.bytes_sent - n0.bytes_sent) / dt))
        self._prev = (now, disk, net)

    def _gpu_loop(self):
        while not getattr(self, "_stopped", False):
            if self.want_gpu and self.gpu_available is not False:
                data = nvidia_query()
                self.gpu_available = data is not None
                if data:
                    self.gpu = data
                    self.gpu_util.append(data["util"] or 0)
            time.sleep(2)

    @staticmethod
    def last(series, default=0.0):
        return series[-1] if series else default
