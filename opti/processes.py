"""Процеси, згруповані за програмою: навантаження на процесор і пам'ять, завершення."""

import os
from dataclasses import dataclass, field

import psutil

from .common import log

# процеси, без яких Windows не працює, — їх завершувати не дозволяємо
PROTECTED = {
    "system", "system idle process", "idle", "registry", "memory compression", "secure system", "csrss.exe",
    "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe", "lsaiso.exe", "smss.exe", "svchost.exe",
    "dwm.exe", "explorer.exe", "fontdrvhost.exe", "sihost.exe", "ctfmon.exe", "audiodg.exe", "msmpeng.exe",
    "spoolsv.exe", "taskhostw.exe", "conhost.exe", "runtimebroker.exe", "searchhost.exe", "startmenuexperiencehost.exe",
    "shellexperiencehost.exe", "textinputhost.exe", "securityhealthservice.exe", "wudfhost.exe", "dllhost.exe",
}


@dataclass
class Group:
    name: str
    exe: str = ""
    cpu: float = 0.0     # % від усього процесора
    memory: int = 0      # байти (робочий набір)
    pids: list = field(default_factory=list)
    stamps: dict = field(default_factory=dict)  # pid -> create_time: PID перевикористовують

    @property
    def protected(self):
        return self.name.lower() in PROTECTED or os.getpid() in self.pids

    @property
    def title(self):
        return os.path.splitext(self.name)[0] if self.name.lower().endswith(".exe") else self.name


class ProcessTable:
    """Тримає об'єкти процесів між вимірами — psutil рахує процесор як різницю між викликами."""

    def __init__(self):
        self.procs = {}
        self.cores = psutil.cpu_count() or 1

    def snapshot(self):
        groups = {}
        alive = set()
        for p in psutil.process_iter(["name", "exe", "memory_info"]):
            pid = p.pid
            alive.add(pid)
            if pid not in self.procs:
                self.procs[pid] = p
                try:
                    p.cpu_percent(None)  # перший виклик лише запам'ятовує початок
                except psutil.Error:
                    pass
                cpu = 0.0
            else:
                try:
                    cpu = self.procs[pid].cpu_percent(None) / self.cores
                except (psutil.NoSuchProcess, psutil.ZombieProcess):
                    self.procs[pid] = p
                    try:
                        p.cpu_percent(None)
                    except psutil.Error:
                        pass
                    cpu = 0.0
                except psutil.Error:
                    cpu = 0.0
            name = p.info.get("name") or f"PID {pid}"
            mem = p.info.get("memory_info")
            g = groups.setdefault(name.lower(), Group(name))
            g.cpu += cpu
            g.memory += mem.rss if mem else 0
            g.pids.append(pid)
            try:
                g.stamps[pid] = p.create_time()
            except psutil.Error:
                pass
            if not g.exe and p.info.get("exe"):
                g.exe = p.info["exe"]
        for pid in list(self.procs):
            if pid not in alive:
                del self.procs[pid]
        groups.pop("system idle process", None)
        return list(groups.values())


def _is_same_process(proc, stamp):
    """Чи це той самий процес, що ми бачили під час сканування (PID міг перевикористатися)."""
    if stamp is None:
        return True
    try:
        return abs(proc.create_time() - stamp) < 0.01
    except psutil.Error:
        return False


def terminate(group, kill_timeout=2):
    """Завершує всі процеси групи. Повертає кількість справді завершених.

    Процеси, що вижили після terminate(), добиваємо kill(). Рахуємо лише ті, що зникли —
    щоб UI не писав «Завершено N», коли частина-group лишилась жити.
    """
    if group.protected:
        return 0
    victims = []
    for pid in group.pids:
        try:
            p = psutil.Process(pid)
        except psutil.Error:
            continue
        if not _is_same_process(p, getattr(group, "stamps", {}).get(pid)):
            continue  # цим PID уже встигли скористатися інші — не чіпаємо чужий процес
        try:
            p.terminate()
            victims.append(p)
        except psutil.Error:
            pass
    if not victims:
        return 0
    gone, alive = psutil.wait_procs(victims, timeout=3)
    if alive:
        for p in alive:
            try:
                p.kill()
            except psutil.Error:
                pass
        killed, _ = psutil.wait_procs(alive, timeout=kill_timeout)
        gone = list(gone) + list(killed)
    log(f"Завершено {group.name} ({len(gone)} процесів)")
    return len(gone)
