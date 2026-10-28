"""Стан системи: SSD (SMART), час завантаження, точки відновлення, оновлення Windows, Windows.old."""

import json
import os

from .common import log, run_ps, run_ps_elevated


def _json(out):
    starts = [i for i in (out.find("["), out.find("{")) if i >= 0]
    if not starts:
        return []
    try:
        data = json.loads(out[min(starts):])
    except ValueError:
        return []
    if isinstance(data, dict):
        return [data]
    return data if isinstance(data, list) else []  # null/число/рядок -> немає даних


def disks_health():
    """Фізичні диски; Wear/Temp/Hours — лише з правами адміністратора (інакше None)."""
    script = ("Get-PhysicalDisk | ForEach-Object { $r = $_ | Get-StorageReliabilityCounter -ErrorAction "
              "SilentlyContinue; [pscustomobject]@{ Name = $_.FriendlyName; Media = [string]$_.MediaType; "
              "Bus = [string]$_.BusType; Health = [string]$_.HealthStatus; Size = $_.Size; Wear = $r.Wear; "
              "Temp = $r.Temperature; Hours = $r.PowerOnHours; ReadErr = $r.ReadErrorsTotal; "
              "WriteErr = $r.WriteErrorsTotal } } | ConvertTo-Json")
    _, out = run_ps(script, timeout=40)
    return _json(out)


def boot_times(count=12):
    """Останні завантаження Windows: [{'time': iso, 'boot': мс}] (потрібні права адміністратора)."""
    script = (f"Get-WinEvent -FilterHashtable @{{LogName='Microsoft-Windows-Diagnostics-Performance/Operational';"
              f"Id=100}} -MaxEvents {count} -ErrorAction Stop | ForEach-Object {{ $x = [xml]$_.ToXml(); "
              "$d = @{}; $x.Event.EventData.Data | ForEach-Object { $d[$_.Name] = $_.'#text' }; "
              "[pscustomobject]@{ Time = $_.TimeCreated.ToString('s'); Boot = [int]$d['BootTime']; "
              "MainPath = [int]$d['MainPathBootTime']; PostBoot = [int]$d['BootPostBootTime'] } } | ConvertTo-Json")
    _, out = run_ps(script, timeout=40)
    data = _json(out)
    return [{"time": d["Time"], "boot": d["Boot"], "main": d.get("MainPath", 0), "post": d.get("PostBoot", 0)}
            for d in data if d.get("Boot")][::-1]


def restore_points():
    script = ("Get-ComputerRestorePoint -ErrorAction Stop | ForEach-Object { [pscustomobject]@{ "
              "Description = $_.Description; Sequence = $_.SequenceNumber; "
              "Time = $_.ConvertToDateTime($_.CreationTime).ToString('s') } } | ConvertTo-Json")
    _, out = run_ps(script, timeout=40)
    return sorted(_json(out), key=lambda p: p.get("Time", ""), reverse=True)


def create_restore_point(description="Opti"):
    code = run_ps_elevated(f'Checkpoint-Computer -Description "{description}" -RestorePointType MODIFY_SETTINGS',
                           timeout_ms=600_000)
    if code == 0:
        log("Створено точку відновлення")
    return code


def pending_updates():
    """Назви оновлень, що очікують встановлення (через Windows Update API, 10–60 с)."""
    script = ("$s = New-Object -ComObject Microsoft.Update.Session; $r = $s.CreateUpdateSearcher()."
              "Search('IsInstalled=0 and IsHidden=0'); "
              "ConvertTo-Json -InputObject @($r.Updates | ForEach-Object { $_.Title })")  # -InputObject: масив лишається масивом
    code, out = run_ps(script, timeout=180)
    if code != 0:
        return None
    return [str(x) for x in _json(out)]


def reboot_pending(reg):
    keys = [r"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired",
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending"]
    return any(reg.key_exists("HKLM", k) for k in keys)


def windows_old_exists():
    return os.path.isdir(os.path.join(os.environ.get("SystemDrive", "C:") + "\\", "Windows.old"))


def _is_reparse(p):
    try:
        return bool(getattr(os.lstat(p), "st_file_attributes", 0) & 0x400)
    except OSError:
        return True


def windows_old():
    """Розмір теки Windows.old або None, якщо її немає (повний розмір видно лише адміністратору)."""
    path = os.path.join(os.environ.get("SystemDrive", "C:") + "\\", "Windows.old")
    if not os.path.isdir(path):
        return None
    total = 0
    for dirpath, dirnames, files in os.walk(path):
        dirnames[:] = [d for d in dirnames if not _is_reparse(os.path.join(dirpath, d))]
        for f in files:
            try:
                st = os.lstat(os.path.join(dirpath, f))
                if not (getattr(st, "st_file_attributes", 0) & 0x400):
                    total += st.st_size
            except OSError:
                pass
    return total
