"""Оцінка стану системи 0–100 з прозорою розбивкою (з чого складається кожен бал)."""

from dataclasses import dataclass

from .common import SYSTEM_DRIVE, duration, human
from .i18n import t as tr

GB = 1024 ** 3


@dataclass
class Part:
    name: str
    got: float
    max: int
    hint: str
    page: str = None


def _scale(value, good, bad):
    """1.0, якщо value не гірше за good; 0.0, якщо не краще за bad; між ними — лінійно."""
    if good == bad:
        return 1.0
    t = (value - bad) / (good - bad)
    return max(0.0, min(1.0, t))


def compute(free_bytes, total_bytes, startup_enabled, tweaks_applied, tweaks_recommended,
            uptime_seconds, ram_percent, junk_bytes=None):
    """Повертає (оцінка 0–100, [Part])."""
    parts = []
    free_pct = 100 * free_bytes / total_bytes if total_bytes else 0
    k = min(_scale(free_pct, 25, 5), _scale(free_bytes / GB, 50, 10))
    parts.append(Part(tr("score.disk", drive=SYSTEM_DRIVE), 25 * k, 25,
                      f"{human(free_bytes)} ({free_pct:.0f}%)", "cleaner"))

    k = _scale(startup_enabled, 5, 15)
    parts.append(Part(tr("score.startup"), 20 * k, 20, tr("score.startup_hint", count=startup_enabled), "startup"))

    k = tweaks_applied / tweaks_recommended if tweaks_recommended else 1.0
    parts.append(Part(tr("score.tweaks"), 25 * k, 25,
                      tr("score.tweaks_hint", done=tweaks_applied, total=tweaks_recommended), "tweaks"))

    k = _scale(uptime_seconds / 86400, 3, 14)
    parts.append(Part(tr("score.uptime"), 10 * k, 10, duration(uptime_seconds)))

    k = _scale(ram_percent, 60, 92)
    parts.append(Part(tr("score.ram"), 10 * k, 10, f"{ram_percent:.0f}%", "processes"))

    if junk_bytes is not None:
        k = _scale(junk_bytes / GB, 0.5, 5)
        parts.append(Part(tr("score.junk"), 10 * k, 10, human(junk_bytes), "cleaner"))
    total_max = sum(p.max for p in parts)
    score = round(100 * sum(p.got for p in parts) / total_max) if total_max else 0
    return score, parts


def verdict(score):
    """Короткий висновок поточною мовою та колір: 85+ зелений, 45+ жовтий, інакше червоний."""
    if score >= 85:
        return tr("score.v_great"), "green"
    if score >= 65:
        return tr("score.v_good"), "blue"
    if score >= 45:
        return tr("score.v_fair"), "amber"
    return tr("score.v_bad"), "red"
