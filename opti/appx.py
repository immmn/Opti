"""Вбудовані програми Windows, які можна прибрати.

Видаляються лише для поточного користувача і лише з переліку нижче — усе повертається через Microsoft Store.
Магазин, Фото, Калькулятор, Термінал, Блокнот, Paint, «Ножиці», Edge, Xbox і системні компоненти не чіпаються.
"""

import fnmatch
import json

from .common import log, run_ps
from .i18n import t as tr

# (шаблон назви пакета, назва, опис, рекомендовано прибрати)
BUILTIN = [
    ("Clipchamp.Clipchamp", "Clipchamp", "Відеоредактор", True),
    ("Microsoft.BingNews", "Новини", "Стрічка новин Microsoft", True),
    ("Microsoft.BingWeather", "Погода", "", False),
    ("Microsoft.BingSearch", "Пошук Bing", "Окрема програма пошуку Bing", True),
    ("Microsoft.MicrosoftSolitaireCollection", "Solitaire Collection", "Пасьянси з рекламою", True),
    ("Microsoft.Getstarted", "Поради", "Підказки щодо Windows", True),
    ("Microsoft.MicrosoftOfficeHub", "Microsoft 365 (Office)", "Реклама підписки; сам Office не зачіпається", True),
    ("Microsoft.WindowsFeedbackHub", "Центр відгуків", "", True),
    ("Microsoft.ZuneVideo", "Кіно й ТБ", "", True),
    ("Microsoft.WindowsMaps", "Карти", "", False),
    ("Microsoft.People", "Люди", "", True),
    ("Microsoft.Todos", "Microsoft To Do", "Список справ", False),
    ("Microsoft.PowerAutomateDesktop", "Power Automate", "Автоматизація для бізнесу", True),
    ("Microsoft.MicrosoftStickyNotes", "Записки", "", False),
    ("Microsoft.WindowsSoundRecorder", "Звукозапис", "", False),
    ("Microsoft.YourPhone", "Зв'язок із телефоном", "Потрібен, якщо ви з'єднуєте ПК з телефоном", False),
    ("Microsoft.OutlookForWindows", "Outlook (новий)", "Безкоштовна пошта; класичний Outlook не зачіпається",
     False),
    ("MSTeams", "Teams (особистий)", "", False),
    ("MicrosoftTeams", "Teams (особистий)", "", False),
    ("Microsoft.Copilot", "Copilot", "Програма-помічник", False),
    ("Microsoft.Windows.DevHome", "Dev Home", "Інструменти для розробників", True),
    ("MicrosoftCorporationII.QuickAssist", "Швидка допомога", "Віддалений доступ — ним часто користуються "
                                                              "шахраї «з техпідтримки»", False),
    ("Microsoft.549981C3F5F10", "Cortana", "", True),
    # Програми партнерів, які Windows ставить сама
    ("king.com.*", "Ігри King (Candy Crush…)", "Реклама від партнерів", True),
    ("SpotifyAB.SpotifyMusic", "Spotify", "Встановлено Windows без вашого запиту", False),
    ("Disney.*", "Disney+", "Реклама від партнерів", True),
    ("BytedancePte.Ltd.TikTok", "TikTok", "Реклама від партнерів", True),
    ("Facebook.*", "Facebook / Instagram", "Реклама від партнерів", True),
    ("AmazonVideo.PrimeVideo", "Prime Video", "Реклама від партнерів", True),
]

# Захист від помилки в переліку: ці пакети не видаляються навіть якщо шаблон випадково їх зачепить.
PROTECTED = ["Microsoft.WindowsStore", "Microsoft.StorePurchaseApp", "Microsoft.Windows.Photos",
             "Microsoft.WindowsCalculator", "Microsoft.WindowsTerminal", "Microsoft.WindowsNotepad", "Microsoft.Paint",
             "Microsoft.ScreenSketch", "Microsoft.DesktopAppInstaller", "Microsoft.SecHealthUI",
             "Microsoft.MicrosoftEdge*", "Microsoft.VCLibs*", "Microsoft.UI.Xaml*", "Microsoft.NET*",
             "Microsoft.Xbox*", "Microsoft.GamingApp", "Microsoft.Winget*", "MicrosoftWindows.*",
             "Microsoft.Windows.*Experience*", "Microsoft.WindowsAppRuntime*"]

LIST_PS = ("Get-AppxPackage | Where-Object { -not $_.IsFramework -and -not $_.NonRemovable } | ForEach-Object { "
           "[pscustomobject]@{ Name = $_.Name; Full = $_.PackageFullName } } | ConvertTo-Json -Compress")


class App:
    def __init__(self, package, full_name, title, desc, recommended, index=0):
        self.package = package
        self.full_name = full_name
        self.title = title
        self.desc = desc
        self.recommended = recommended
        self.index = index          # позиція в BUILTIN — за нею шукаємо ключі словника

    @property
    def localized_title(self):
        """Назва вбудованої програми поточною мовою (ключ «appx.<i>.name»)."""
        return tr(f"appx.{self.index}.name", self.title)

    @property
    def localized_desc(self):
        """Опис вбудованої програми поточною мовою (ключ «appx.<i>.desc»)."""
        return tr(f"appx.{self.index}.desc", self.desc) if self.desc else ""


def is_protected(package):
    return any(fnmatch.fnmatch(package.lower(), p.lower()) for p in PROTECTED)


def match(packages):
    """[(Name, PackageFullName)] → [App] з переліку BUILTIN (у його порядку, без повторів назв)."""
    result, titles = [], set()
    for index, (pattern, title, desc, rec) in enumerate(BUILTIN):
        for name, full in packages:
            if fnmatch.fnmatch(name.lower(), pattern.lower()) and not is_protected(name):
                key = (title, name)
                if key not in titles:
                    titles.add(key)
                    result.append(App(name, full, title, desc, rec, index))
    return result


def parse_list(out):
    start = min([i for i in (out.find("["), out.find("{")) if i >= 0], default=-1)
    if start < 0:
        return []
    try:
        data = json.loads(out[start:])
    except ValueError:
        return []
    data = [data] if isinstance(data, dict) else data
    return [(d.get("Name", ""), d.get("Full", "")) for d in data if d.get("Name")]


def installed():
    """Вбудовані програми з переліку, що є в поточного користувача, або None, якщо список не прочитано."""
    code, out = run_ps(LIST_PS, timeout=60)
    if code != 0:
        return None
    return match(parse_list(out))


def remove_script(full_names):
    for n in full_names:
        if "'" in n or not n:
            raise ValueError("неправильна назва пакета")
    items = ", ".join(f"'{n}'" for n in full_names)
    return (f"foreach ($p in @({items})) {{ try {{ Remove-AppxPackage -Package $p -ErrorAction Stop; "
            "Write-Output \"OK $p\" } catch { Write-Output \"FAIL $p\" } }")


def remove(apps):
    """Видаляє для поточного користувача. Повертає [(App, успіх)]."""
    apps = [a for a in apps if not is_protected(a.package)]
    if not apps:
        return []
    _, out = run_ps(remove_script([a.full_name for a in apps]), timeout=600)
    done = {line[3:].strip() for line in out.splitlines() if line.startswith("OK ")}
    results = [(a, a.full_name in done) for a in apps]
    for a, ok in results:
        log(f"Видалення {a.package}: {'так' if ok else 'помилка'}")
    return results
