"""Перевірка безпеки: антивірус, брандмауер, UAC, Secure Boot, TPM. Лише читання, без прав адміністратора."""

import json

from .common import run_ps
from .i18n import t as tr

CHECK_PS = (
    "$ErrorActionPreference = 'SilentlyContinue'; "
    # AvOk/FwOk кажуть, чи запит вдався: інакше «антивіруса немає» не відрізнити від «запит упав»
    "$avOk = $true; try { $av = @(Get-CimInstance -Namespace root/SecurityCenter2 -ClassName AntiVirusProduct "
    "-ErrorAction Stop | ForEach-Object { [pscustomobject]@{ Name = [string]$_.displayName; "
    "State = [int]$_.productState } }) } catch { $avOk = $false; $av = @() }; "
    "$fwp = @(Get-CimInstance -Namespace root/SecurityCenter2 -ClassName FirewallProduct | ForEach-Object { "
    "[pscustomobject]@{ Name = [string]$_.displayName; State = [int]$_.productState } }); "
    "$fwOk = $true; try { $fw = @(Get-NetFirewallProfile -ErrorAction Stop | ForEach-Object { "
    "[pscustomobject]@{ Name = [string]$_.Name; Enabled = [bool]$_.Enabled } }) } catch { $fwOk = $false; $fw = @() }; "
    "$uac = Get-ItemProperty 'HKLM:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Policies\\System'; "
    "$sb = (Get-ItemProperty 'HKLM:\\SYSTEM\\CurrentControlSet\\Control\\SecureBoot\\State').UEFISecureBootEnabled; "
    "$tpm = @(Get-CimInstance Win32_PnPEntity -Filter \"PNPClass='SecurityDevices'\" | ForEach-Object { "
    "[string]$_.Name }); "
    "[pscustomobject]@{ Av = $av; AvOk = $avOk; FwProducts = $fwp; Firewall = $fw; FwOk = $fwOk; Lua = $uac.EnableLUA; "
    "Consent = $uac.ConsentPromptBehaviorAdmin; SecureBoot = $sb; Tpm = $tpm } | ConvertTo-Json -Compress -Depth 4")


class Check:
    def __init__(self, key, ok, title, text, button=None, target=None, severe=False,
                 title_key="", text_key="", button_key=""):
        self.key = key
        self.ok = ok              # True — гаразд, False — проблема, None — невідомо
        self.title = title
        self.text = text
        self.button = button      # підпис кнопки
        self.target = target      # що відкрити (ms-settings:, exe)
        self.severe = severe      # вимкнений захист — показати й на «Огляді»
        self.title_key = title_key
        self.text_key = text_key
        self.button_key = button_key

    @property
    def localized_title(self):
        return tr(self.title_key, self.title) if self.title_key else self.title

    @property
    def localized_text(self):
        return tr(self.text_key, self.text) if self.text_key else self.text

    @property
    def localized_button(self):
        return tr(self.button_key, self.button) if self.button_key else self.button


def _list(value):
    if value is None:
        return []
    return value if isinstance(value, list) else [value]


def product_on(state):
    """productState Центру безпеки: біт 0x1000 — увімкнено."""
    return bool(state & 0x1000)


def product_current(state):
    """Біт 0x10 — бази застарілі."""
    return not state & 0x10


def evaluate(data):
    """[Check] з розібраного JSON CHECK_PS."""
    checks = []
    av = _list(data.get("Av"))
    active = [a for a in av if product_on(a.get("State", 0))]
    if not data.get("AvOk", True):
        # запит у центр безпеки не вдався — не можемо стверджувати, що захисту немає
        checks.append(Check("av", None, "Антивірус: не вдалося перевірити",
                            "Windows не віддала відомості про антивірус (немає SecurityCenter2 або доступу "
                            "до WMI). Перевірте «Безпеку Windows» вручну.",
                            title_key="sec.av_unknown_t", text_key="sec.av_unknown_x"))
    elif active:
        stale = [a["Name"] for a in active if not product_current(a.get("State", 0))]
        names = ", ".join(a["Name"] for a in active)
        checks.append(Check("av", not stale, f"Антивірус: {names}",
                            "Бази застаріли — запустіть оновлення в антивірусі." if stale else "Увімкнено, бази актуальні.",
                            "Безпека Windows", "windowsdefender:", severe=bool(stale),
                            title_key="sec.av_title", text_key="sec.av_stale_x" if stale else "sec.av_ok_x",
                            button_key="sec.win_security"))
    else:
        checks.append(Check("av", False, "Антивірус вимкнено",
                            "Захисту від вірусів немає. Увімкніть «Захист у реальному часі» в «Безпеці Windows» — "
                            "його часто вимикають «оптимізатори» й піратські активатори.",
                            "Безпека Windows", "windowsdefender:", severe=True,
                            title_key="sec.av_off_t", text_key="sec.av_off_x", button_key="sec.win_security"))

    profiles = _list(data.get("Firewall"))
    third = [f["Name"] for f in _list(data.get("FwProducts")) if product_on(f.get("State", 0))]
    off = [p["Name"] for p in profiles if not p.get("Enabled")]
    if third:
        checks.append(Check("fw", True, f"Брандмауер: {', '.join(third)}", "Увімкнено.",
                            title_key="sec.fw_title", text_key="sec.fw_on_x"))
    elif not profiles:
        # профілів немає або запит упав — «перевірка не виконана», а не «все гаразд»
        checks.append(Check("fw", None, "Брандмауер: не вдалося перевірити",
                            "Список профілів брандмауера порожній — cmdlet недоступний або запит упав. "
                            "Перевірте «Брандмауэр Windows у режимі підвищеної безпеки».",
                            title_key="sec.fw_unknown_t", text_key="sec.fw_unknown_x"))
    else:
        # назви профілів перекладаємо, щоб у англійському режимі не залишилося кирилиці
        profile_names = {"Domain": "sec.p_domain", "Private": "sec.p_private", "Public": "sec.p_public"}
        listed = ", ".join(tr(profile_names[n], n) if n in profile_names else n for n in off)
        checks.append(Check("fw", not off, "Брандмауер Windows",
                            "Увімкнено для всіх мереж." if not off else tr("sec.fw_off_x", profiles=listed),
                            "Брандмауер", "firewall.cpl", severe=bool(off),
                            title_key="sec.fw_win_t",
                            text_key="sec.fw_all_x" if not off else "sec.fw_off_x",
                            button_key="sec.firewall"))

    lua, consent = data.get("Lua"), data.get("Consent")
    if lua == 0:
        checks.append(Check("uac", False, "Контроль облікових записів (UAC) вимкнено",
                            "Будь-яка програма отримує повні права без вашого відома. Поверніть повзунок хоча б на "
                            "третю позицію.", "Налаштувати UAC", "UserAccountControlSettings.exe", severe=True,
                            title_key="sec.uac_off_t", text_key="sec.uac_off_x", button_key="sec.uac_btn"))
    elif consent == 0:
        checks.append(Check("uac", False, "UAC ніколи не питає підтвердження",
                            "Програми отримують права адміністратора мовчки — так зручніше, але шкідлива програма "
                            "теж зможе. Рекомендований рівень — «Сповіщати, коли програми змінюють комп'ютер».",
                            "Налаштувати UAC", "UserAccountControlSettings.exe",
                            title_key="sec.uac_silent_t", text_key="sec.uac_silent_x", button_key="sec.uac_btn"))
    elif lua is None and consent is None:
        # ключ не прочитався — «невідомо», а не «усе гаразд» (як для Secure Boot нижче)
        checks.append(Check("uac", None, "Контроль облікових записів (UAC): не вдалося перевірити",
                            "Параметри UAC не прочиталися з реєстру. Перевірте їх у "
                            "«UserAccountControlSettings.exe».",
                            title_key="sec.uac_unknown_t", text_key="sec.uac_unknown_x"))
    else:
        checks.append(Check("uac", True, "Контроль облікових записів (UAC)", "Питає підтвердження перед змінами.",
                            title_key="sec.uac_title", text_key="sec.uac_ok_x"))

    sb = data.get("SecureBoot")
    if sb is None:
        checks.append(Check("sb", None, "Secure Boot", "Не підтримується (старий режим BIOS) або невідомо.",
                            title_key="sec.sb_title", text_key="sec.sb_unknown_x"))
    else:
        checks.append(Check("sb", bool(sb), "Secure Boot", "Увімкнено: шкідливе ПЗ не завантажиться раніше за Windows."
                            if sb else "Вимкнено. Вмикається в BIOS/UEFI (розділ Boot або Security). Потрібен "
                            "для Windows 11 і античитів (Valorant, FACEIT).",
                            title_key="sec.sb_title", text_key="sec.sb_on_x" if sb else "sec.sb_off_x"))

    tpm = [t for t in _list(data.get("Tpm")) if "trusted platform" in t.lower() or "tpm" in t.lower()]
    if tpm:
        checks.append(Check("tpm", True, "TPM", tpm[0] + " — є.", text_key="sec.tpm_ok_x"))
    else:
        checks.append(Check("tpm", False, "TPM не знайдено",
                            "Вмикається в BIOS/UEFI: Intel PTT або AMD fTPM. Потрібен для Windows 11 і BitLocker.",
                            title_key="sec.tpm_missing_t", text_key="sec.tpm_missing_x"))
    return checks


def check():
    """[Check] або None, якщо PowerShell не відповів."""
    code, out = run_ps(CHECK_PS, timeout=60)
    start = out.find("{")
    if start < 0:
        return None
    try:
        return evaluate(json.loads(out[start:]))
    except ValueError:
        return None
