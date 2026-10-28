"""Звіт про систему в HTML: залізо, диски, автозапуск, оптимізації, оцінка, історія."""

import html
import os
import time

from . import APP_NAME, VERSION
from .common import duration, human

CSS = """
*{box-sizing:border-box}body{margin:0;font-family:'Segoe UI',system-ui,sans-serif;background:#0d111a;color:#e9edf5}
.wrap{max-width:960px;margin:0 auto;padding:40px 24px}
h1{font-size:28px;margin:0}h2{font-size:15px;text-transform:uppercase;letter-spacing:.08em;color:#8b94a7;margin:32px 0 12px}
.sub{color:#8b94a7;margin-top:4px}.card{background:#151a26;border:1px solid #232a3a;border-radius:14px;padding:18px 20px}
.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(260px,1fr));gap:12px}
.k{color:#8b94a7;font-size:12px;text-transform:uppercase;letter-spacing:.06em}.v{font-size:17px;font-weight:600;margin-top:4px}
table{width:100%;border-collapse:collapse}td,th{padding:9px 10px;border-bottom:1px solid #232a3a;text-align:left;font-size:14px}
th{color:#8b94a7;font-weight:600;font-size:12px;text-transform:uppercase}
.bar{height:8px;background:#252c3c;border-radius:4px;overflow:hidden;margin-top:6px}
.bar i{display:block;height:100%;background:linear-gradient(90deg,#4f7dff,#9b5cf6);border-radius:4px}
.on{color:#34d399}.off{color:#5c657a}.score{font-size:56px;font-weight:700;background:linear-gradient(90deg,#4f7dff,#9b5cf6);
-webkit-background-clip:text;color:transparent}.foot{color:#5c657a;font-size:12px;margin-top:40px}
"""


def _e(value):
    return html.escape(str(value))


def build(info, startup_items, tweak_states, score=None, parts=(), history=()):
    """tweak_states — [(назва, діє: bool)]; history — записи History.entries()."""
    when = time.strftime("%d.%m.%Y %H:%M")
    out = [f"<!doctype html><html lang='uk'><head><meta charset='utf-8'><title>{APP_NAME} — звіт {when}</title>"
           f"<meta name='viewport' content='width=device-width,initial-scale=1'><style>{CSS}</style></head><body>"
           f"<div class='wrap'><h1>Звіт про систему</h1><div class='sub'>Створено {APP_NAME} {VERSION} · {when}</div>"]
    if score is not None:
        out.append("<h2>Оцінка стану</h2><div class='card'><div class='score'>" + _e(score) + "</div><table>")
        for p in parts:
            pct = 100 * p.got / p.max if p.max else 0
            out.append(f"<tr><td>{_e(p.name)}</td><td>{_e(p.hint)}</td><td style='width:30%'>"
                       f"<div class='bar'><i style='width:{pct:.0f}%'></i></div></td><td>{p.got:.0f}/{p.max}</td></tr>")
        out.append("</table></div>")
    cards = [("Windows", info.windows), ("Процесор", f"{info.cpu} · {info.cores} потоків"),
             ("Відеокарта", ", ".join(info.gpus) or "—"), ("Пам'ять", f"{human(info.ram_total)}, зайнято {info.ram_used_pct}%"),
             ("Без перезавантаження", duration(info.uptime)), ("Схема живлення", info.power_plan or "—")]
    out.append("<h2>Залізо та система</h2><div class='grid'>")
    out += [f"<div class='card'><div class='k'>{_e(k)}</div><div class='v'>{_e(v)}</div></div>" for k, v in cards]
    out.append("</div><h2>Диски</h2><div class='card'><table><tr><th>Диск</th><th>Тип</th><th>Вільно</th>"
               "<th>Заповнено</th></tr>")
    for d in info.drives:
        out.append(f"<tr><td>{_e(d.letter)}: {_e(d.label)}</td><td>{_e(d.media or '—')}</td><td>{human(d.free)} з "
                   f"{human(d.total)}</td><td style='width:35%'><div class='bar'><i style='width:{d.used_pct:.0f}%'>"
                   "</i></div></td></tr>")
    out.append("</table></div><h2>Автозапуск</h2><div class='card'><table><tr><th>Програма</th><th>Видавець</th>"
               "<th>Стан</th></tr>")
    for i in startup_items:
        state = "<span class='on'>увімкнено</span>" if i.enabled else "<span class='off'>вимкнено</span>"
        out.append(f"<tr><td>{_e(i.title)}</td><td>{_e(i.company or '—')}</td><td>{state}</td></tr>")
    out.append("</table></div><h2>Оптимізації</h2><div class='card'><table>")
    for name, applied in tweak_states:
        state = "<span class='on'>діє</span>" if applied else "<span class='off'>—</span>"
        out.append(f"<tr><td>{_e(name)}</td><td>{state}</td></tr>")
    out.append("</table></div>")
    if history:
        out.append("<h2>Останні дії Opti</h2><div class='card'><table>")
        for e in list(history)[:25]:
            t = time.strftime("%d.%m %H:%M", time.localtime(e["t"]))
            out.append(f"<tr><td style='width:120px'>{t}</td><td>{_e(e['title'])}</td><td>{_e(e['detail'])}</td></tr>")
        out.append("</table></div>")
    out.append(f"<div class='foot'>{APP_NAME} {VERSION}</div></div></body></html>")
    return "".join(out)


def save(content, folder=None):
    folder = folder or os.path.join(os.path.expanduser("~"), "Desktop")
    if not os.path.isdir(folder):
        folder = os.path.expanduser("~")
    path = os.path.join(folder, f"Opti-звіт-{time.strftime('%Y-%m-%d_%H-%M')}.html")
    with open(path, "w", encoding="utf-8") as f:
        f.write(content)
    return path
