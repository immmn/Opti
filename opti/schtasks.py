"""Завдання Планувальника сторонніх програм (оновлювачі, лаунчери тощо) — вмикання/вимикання."""

import json
from dataclasses import dataclass

from .common import log, run_ps, run_ps_elevated
from .i18n import t as tr

TRIGGERS = {
    "MSFT_TaskLogonTrigger": "task.logon", "MSFT_TaskBootTrigger": "task.boot",
    "MSFT_TaskDailyTrigger": "task.daily", "MSFT_TaskWeeklyTrigger": "task.weekly",
    "MSFT_TaskTimeTrigger": "task.time", "MSFT_TaskIdleTrigger": "task.idle",
    "MSFT_TaskEventTrigger": "task.event", "MSFT_TaskSessionStateChangeTrigger": "task.unlock",
    "MSFT_TaskRegistrationTrigger": "task.register",
}

LIST_PS = (
    "Get-ScheduledTask | Where-Object { $_.TaskPath -notlike '\\Microsoft\\*' -and $_.TaskPath -notlike '\\Opti\\*' } | "
    "ForEach-Object { [pscustomobject]@{ Name = $_.TaskName; Path = $_.TaskPath; State = [string]$_.State; "
    "Author = [string]$_.Author; Desc = [string]$_.Description; "
    "Exec = [string]($_.Actions | Select-Object -First 1).Execute; "
    "Triggers = @($_.Triggers | ForEach-Object { $_.CimClass.CimClassName }) } } | ConvertTo-Json -Depth 3")


@dataclass
class Task:
    name: str
    path: str
    enabled: bool
    author: str
    desc: str
    exe: str
    triggers: list

    @property
    def trigger_text(self):
        names = [tr(TRIGGERS.get(t, "task.other")) for t in self.triggers]
        return ", ".join(dict.fromkeys(names)) or tr("task.manual")

    @property
    def at_startup(self):
        return any(t in ("MSFT_TaskLogonTrigger", "MSFT_TaskBootTrigger") for t in self.triggers)


def parse(out):
    starts = [i for i in (out.find("["), out.find("{")) if i >= 0]
    if not starts:
        return []
    try:
        data = json.loads(out[min(starts):])
    except ValueError:
        return []
    if isinstance(data, dict):
        data = [data]
    tasks = []
    for d in data:
        triggers = d.get("Triggers") or []
        if isinstance(triggers, str):
            triggers = [triggers]
        tasks.append(Task(d.get("Name", ""), d.get("Path", "\\"), d.get("State") != "Disabled",
                          d.get("Author") or "", d.get("Desc") or "", d.get("Exec") or "", triggers))
    return sorted(tasks, key=lambda t: (not t.at_startup, t.name.lower()))


def list_tasks():
    _, out = run_ps(LIST_PS, timeout=60)
    return parse(out)


def _quote(text):
    return "'" + text.replace("'", "''") + "'"


def set_enabled(task, enabled, elevated=False):
    """Вмикає/вимикає завдання. Повертає True/False або None, якщо скасовано UAC."""
    verb = "Enable-ScheduledTask" if enabled else "Disable-ScheduledTask"
    script = (f"try {{ {verb} -TaskPath {_quote(task.path)} -TaskName {_quote(task.name)} -ErrorAction Stop "
              "| Out-Null; exit 0 } catch { exit 5 }")
    if elevated:
        code = run_ps_elevated(script)
        if code is None:
            return None
    else:
        code, _ = run_ps(script, timeout=30)
    if code == 0:
        task.enabled = enabled
        log(f"Завдання {'увімкнено' if enabled else 'вимкнено'}: {task.path}{task.name}")
    return code == 0
