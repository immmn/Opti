//! Перелік оптимізацій і профілів — ті самі, що в Python-версії Opti 2.5.

use super::{Hive, Want};

pub const WIN11: u32 = 22_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Perf,
    Games,
    Av,
    Clean,
    Services,
    Updates,
    Conv,
    Disk,
}

impl Category {
    pub const ORDER: [Category; 8] = [
        Category::Perf,
        Category::Games,
        Category::Av,
        Category::Clean,
        Category::Services,
        Category::Updates,
        Category::Conv,
        Category::Disk,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Category::Perf => "tcat.perf",
            Category::Games => "tcat.games",
            Category::Av => "tcat.av",
            Category::Clean => "tcat.clean",
            Category::Services => "tcat.services",
            Category::Updates => "tcat.updates",
            Category::Conv => "tcat.conv",
            Category::Disk => "tcat.disk",
        }
    }
}

/// Коли зміна з'являється.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Note {
    Logoff,
    Explorer,
    Reboot,
}

impl Note {
    pub fn key(self) -> &'static str {
        match self {
            Note::Logoff => "note.logoff",
            Note::Explorer => "note.explorer",
            Note::Reboot => "note.reboot",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rec {
    Yes,
    No,
    /// Рекомендовано, лише якщо немає батареї (стаціонарний ПК).
    NotOnBattery,
}

/// Обладнання, без якого служба не потрібна.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Needs {
    Printer,
    Bluetooth,
    Biometric,
}

/// Значення реєстру: де, яке ставить оптимізація, яке — стандарт Windows (`None` — значення немає).
#[derive(Debug, Clone, Copy)]
pub struct V {
    pub hive: Hive,
    pub key: &'static str,
    pub name: &'static str,
    pub on: Want,
    pub default: Option<Want>,
    /// Без значення Windows поводиться так, ніби `on` уже стоїть.
    pub on_when_missing: bool,
}

const fn cu(key: &'static str, name: &'static str, on: Want, default: Option<Want>) -> V {
    V { hive: Hive::CurrentUser, key, name, on, default, on_when_missing: false }
}

const fn lm(key: &'static str, name: &'static str, on: Want, default: Option<Want>) -> V {
    V { hive: Hive::LocalMachine, key, name, on, default, on_when_missing: false }
}

/// Режим запуску служби, до якого повертати, якщо в журналі запису немає.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartMode {
    Auto,
    DelayedAuto,
    Demand,
}

#[derive(Debug, Clone, Copy)]
pub enum Kind {
    Reg(&'static [V]),
    /// Як `Reg`, але значення захищене драйвером UCPD: при відмові пишеться через secedit.
    Ucpd(&'static [V]),
    PowerPlan,
    Services(&'static [(&'static str, StartMode)], Option<Needs>),
    Hibernate,
    /// Один параметр у рядку `DirectXUserGlobalSettings`.
    DxSetting(&'static str),
    ClassicMenu,
}

#[derive(Debug, Clone, Copy)]
pub struct Tweak {
    pub id: &'static str,
    pub category: Category,
    pub admin: bool,
    pub rec: Rec,
    pub note: Option<Note>,
    pub min_build: u32,
    /// Від цієї збірки Windows зміна вже нічого не дає.
    pub obsolete_from: u32,
    pub kind: Kind,
}

impl Tweak {
    pub fn name_key(&self) -> String {
        format!("tweak.{}.name", self.id)
    }
    pub fn desc_key(&self) -> String {
        format!("tweak.{}.desc", self.id)
    }
}

const CDM: &str = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
const SERIALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Serialize";
const ADVANCED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const SYSTEM: &str = r"SOFTWARE\Policies\Microsoft\Windows\System";
const WU: &str = r"SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate";

use Want::{ClearBits, Dword as D, Sz as S};

/// «Комбінація клавіш увімкнена» у прапорцях залипання, перемикачів і фільтрації клавіш.
const HOTKEY_ACTIVE: u32 = 0x4;

const fn t(id: &'static str, category: Category, kind: Kind) -> Tweak {
    Tweak { id, category, admin: false, rec: Rec::No, note: None, min_build: 0, obsolete_from: u32::MAX, kind }
}

const fn rec(mut tw: Tweak) -> Tweak {
    tw.rec = Rec::Yes;
    tw
}

const fn admin(mut tw: Tweak) -> Tweak {
    tw.admin = true;
    tw
}

const fn note(mut tw: Tweak, n: Note) -> Tweak {
    tw.note = Some(n);
    tw
}

const fn build(mut tw: Tweak, b: u32) -> Tweak {
    tw.min_build = b;
    tw
}

pub const TWEAKS: &[Tweak] = &[
    // powercfg -duplicatescheme створює нову схему — це потребує прав адміністратора.
    Tweak { rec: Rec::NotOnBattery, ..admin(t("power_plan", Category::Perf, Kind::PowerPlan)) },
    rec(t(
        "startup_delay",
        Category::Perf,
        Kind::Reg(&[
            cu(SERIALIZE, "StartupDelayInMSec", D(0), None),
            // Windows 11: не чекати, поки ПК «заспокоїться» після входу.
            cu(SERIALIZE, "WaitForIdleState", D(0), None),
        ]),
    )),
    note(
        rec(t(
            "menu_delay",
            Category::Perf,
            Kind::Reg(&[cu(r"Control Panel\Desktop", "MenuShowDelay", S("100"), Some(S("400")))]),
        )),
        Note::Logoff,
    ),
    // `HKCU\Software\Policies` користувач може лише читати: пише туди виконавець з правами.
    note(
        rec(admin(t(
            "web_search",
            Category::Perf,
            Kind::Reg(&[
                cu(r"Software\Policies\Microsoft\Windows\Explorer", "DisableSearchBoxSuggestions", D(1), None),
                cu(r"Software\Microsoft\Windows\CurrentVersion\Search", "BingSearchEnabled", D(0), None),
            ]),
        ))),
        Note::Explorer,
    ),
    note(
        t(
            "animations",
            Category::Perf,
            Kind::Reg(&[
                cu(r"Control Panel\Desktop\WindowMetrics", "MinAnimate", S("0"), Some(S("1"))),
                cu(
                    r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
                    "TaskbarAnimations",
                    D(0),
                    Some(D(1)),
                ),
            ]),
        ),
        Note::Logoff,
    ),
    t("transparency", Category::Perf, Kind::Reg(&[cu(PERSONALIZE, "EnableTransparency", D(0), Some(D(1)))])),
    rec(t(
        "game_dvr",
        Category::Games,
        Kind::Reg(&[
            cu(r"System\GameConfigStore", "GameDVR_Enabled", D(0), Some(D(1))),
            cu(r"Software\Microsoft\Windows\CurrentVersion\GameDVR", "AppCaptureEnabled", D(0), None),
        ]),
    )),
    rec(t(
        "game_mode",
        Category::Games,
        Kind::Reg(&[V {
            on_when_missing: true,
            ..cu(r"Software\Microsoft\GameBar", "AutoGameModeEnabled", D(1), Some(D(0)))
        }]),
    )),
    note(
        t(
            "mouse_accel",
            Category::Games,
            Kind::Reg(&[
                cu(r"Control Panel\Mouse", "MouseSpeed", S("0"), Some(S("1"))),
                cu(r"Control Panel\Mouse", "MouseThreshold1", S("0"), Some(S("6"))),
                cu(r"Control Panel\Mouse", "MouseThreshold2", S("0"), Some(S("10"))),
            ]),
        ),
        Note::Logoff,
    ),
    build(
        note(
            admin(t(
                "gpu_scheduling",
                Category::Games,
                Kind::Reg(&[lm(r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers", "HwSchMode", D(2), None)]),
            )),
            Note::Reboot,
        ),
        19_041,
    ),
    rec(t(
        "ads",
        Category::Clean,
        Kind::Reg(&[
            cu(CDM, "SilentInstalledAppsEnabled", D(0), Some(D(1))),
            cu(CDM, "SystemPaneSuggestionsEnabled", D(0), Some(D(1))),
            cu(CDM, "SoftLandingEnabled", D(0), Some(D(1))),
            cu(CDM, "SubscribedContent-338388Enabled", D(0), Some(D(1))),
            cu(CDM, "SubscribedContent-338389Enabled", D(0), Some(D(1))),
            cu(CDM, "SubscribedContent-353694Enabled", D(0), Some(D(1))),
            cu(CDM, "SubscribedContent-353696Enabled", D(0), Some(D(1))),
            cu(CDM, "SubscribedContent-338393Enabled", D(0), Some(D(1))),
            cu(CDM, "SubscribedContent-310093Enabled", D(0), Some(D(1))),
            cu(ADVANCED, "Start_IrisRecommendations", D(0), None),
            cu(ADVANCED, "ShowSyncProviderNotifications", D(0), None),
            cu(
                r"Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement",
                "ScoobeSystemSettingEnabled",
                D(0),
                None,
            ),
        ]),
    )),
    rec(t(
        "ad_id",
        Category::Clean,
        Kind::Reg(&[cu(r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo", "Enabled", D(0), Some(D(1)))]),
    )),
    // Значення, які Microsoft називає для кожного перемикача конфіденційності: «Manage connections from Windows
    // operating system components to Microsoft services».
    rec(t(
        "tailored",
        Category::Clean,
        Kind::Reg(&[cu(
            r"Software\Microsoft\Windows\CurrentVersion\Privacy",
            "TailoredExperiencesWithDiagnosticDataEnabled",
            D(0),
            Some(D(1)),
        )]),
    )),
    rec(admin(t(
        "activity",
        Category::Clean,
        Kind::Reg(&[lm(SYSTEM, "PublishUserActivities", D(0), None), lm(SYSTEM, "UploadUserActivities", D(0), None)]),
    ))),
    rec(t(
        "typing",
        Category::Clean,
        Kind::Reg(&[
            cu(r"Software\Microsoft\InputPersonalization", "RestrictImplicitTextCollection", D(1), Some(D(0))),
            cu(r"Software\Microsoft\InputPersonalization", "RestrictImplicitInkCollection", D(1), Some(D(0))),
            cu(r"Software\Microsoft\InputPersonalization\TrainedDataStore", "HarvestContacts", D(0), Some(D(1))),
        ]),
    )),
    rec(t(
        "web_langs",
        Category::Clean,
        Kind::Reg(&[cu(r"Control Panel\International\User Profile", "HttpAcceptLanguageOptOut", D(1), None)]),
    )),
    rec(t(
        "feedback",
        Category::Clean,
        Kind::Reg(&[
            cu(r"Software\Microsoft\Siuf\Rules", "NumberOfSIUFInPeriod", D(0), None),
            cu(r"Software\Microsoft\Siuf\Rules", "PeriodInNanoSeconds", D(0), None),
        ]),
    )),
    note(
        t("app_launches", Category::Clean, Kind::Reg(&[cu(ADVANCED, "Start_TrackProgs", D(0), Some(D(1)))])),
        Note::Explorer,
    ),
    admin(t(
        "location",
        Category::Clean,
        Kind::Reg(&[lm(r"SOFTWARE\Policies\Microsoft\Windows\LocationAndSensors", "DisableLocation", D(1), None)]),
    )),
    t(
        "online_speech",
        Category::Clean,
        Kind::Reg(&[V {
            on_when_missing: true,
            ..cu(r"Software\Microsoft\Speech_OneCore\Settings\OnlineSpeechPrivacy", "HasAccepted", D(0), Some(D(1)))
        }]),
    ),
    admin(t(
        "error_reports",
        Category::Clean,
        Kind::Reg(&[lm(r"SOFTWARE\Microsoft\Windows\Windows Error Reporting", "Disabled", D(1), None)]),
    )),
    admin(t("cloud_clipboard", Category::Clean, Kind::Reg(&[lm(SYSTEM, "AllowCrossDeviceClipboard", D(0), None)]))),
    admin(t(
        "account_info",
        Category::Clean,
        Kind::Reg(&[lm(r"SOFTWARE\Policies\Microsoft\Windows\AppPrivacy", "LetAppsAccessAccountInfo", D(2), None)]),
    )),
    // Від 24H2 Copilot — окрема програма, і ця політика її не стосується.
    Tweak {
        obsolete_from: 26_100,
        ..note(
            rec(admin(t(
                "copilot",
                Category::Clean,
                Kind::Reg(&[cu(
                    r"Software\Policies\Microsoft\Windows\WindowsCopilot",
                    "TurnOffWindowsCopilot",
                    D(1),
                    None,
                )]),
            ))),
            Note::Explorer,
        )
    },
    build(
        rec(admin(t(
            "recall",
            Category::Clean,
            Kind::Reg(&[cu(r"Software\Policies\Microsoft\Windows\WindowsAI", "DisableAIDataAnalysis", D(1), None)]),
        ))),
        26_100,
    ),
    build(
        note(
            admin(t(
                "widgets",
                Category::Clean,
                Kind::Ucpd(&[lm(r"SOFTWARE\Policies\Microsoft\Dsh", "AllowNewsAndInterests", D(0), None)]),
            )),
            Note::Explorer,
        ),
        WIN11,
    ),
    build(rec(t("windowed_opt", Category::Av, Kind::DxSetting("SwapEffectUpgradeEnable"))), WIN11),
    rec(t(
        "no_ducking",
        Category::Av,
        Kind::Reg(&[cu(r"Software\Microsoft\Multimedia\Audio", "UserDuckingPreference", D(3), None)]),
    )),
    admin(t(
        "wu_no_reboot",
        Category::Updates,
        Kind::Reg(&[
            // Сама ця політика діє лише разом з `AUOptions=4`, тож головне — години нижче.
            lm(r"SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU", "NoAutoRebootWithLoggedOnUsers", D(1), None),
            lm(WU, "SetActiveHours", D(1), None),
            lm(WU, "ActiveHoursStart", D(8), None),
            // 18 годин — найбільше, що дозволяє Windows.
            lm(WU, "ActiveHoursEnd", D(2), None),
        ]),
    )),
    admin(t("wu_no_drivers", Category::Updates, Kind::Reg(&[lm(WU, "ExcludeWUDriversInQualityUpdate", D(1), None)]))),
    admin(t(
        "delivery_opt",
        Category::Clean,
        Kind::Reg(&[lm(r"SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization", "DODownloadMode", D(0), None)]),
    )),
    rec(admin(t("diagtrack", Category::Services, Kind::Services(&[("DiagTrack", StartMode::Auto)], None)))),
    rec(admin(t(
        "svc_rare",
        Category::Services,
        Kind::Services(
            &[
                ("Fax", StartMode::Demand),
                ("RetailDemo", StartMode::Demand),
                ("MapsBroker", StartMode::DelayedAuto),
                ("WMPNetworkSvc", StartMode::Demand),
                ("TrkWks", StartMode::Auto),
            ],
            None,
        ),
    ))),
    admin(t("svc_print", Category::Services, Kind::Services(&[("Spooler", StartMode::Auto)], Some(Needs::Printer)))),
    admin(t(
        "svc_bluetooth",
        Category::Services,
        Kind::Services(&[("bthserv", StartMode::Demand), ("BTAGService", StartMode::Demand)], Some(Needs::Bluetooth)),
    )),
    admin(t(
        "svc_biometric",
        Category::Services,
        Kind::Services(&[("WbioSrvc", StartMode::Demand)], Some(Needs::Biometric)),
    )),
    admin(t(
        "svc_xbox",
        Category::Services,
        Kind::Services(
            &[
                ("XblAuthManager", StartMode::Demand),
                ("XblGameSave", StartMode::Demand),
                ("XboxNetApiSvc", StartMode::Demand),
            ],
            None,
        ),
    )),
    admin(t("svc_scan", Category::Services, Kind::Services(&[("StiSvc", StartMode::Demand)], None))),
    // `upnphost` залежить від `SSDPSRV`, тож зупиняється першою.
    admin(t(
        "svc_cast",
        Category::Services,
        Kind::Services(&[("upnphost", StartMode::Demand), ("SSDPSRV", StartMode::Demand)], None),
    )),
    admin(t("svc_ai", Category::Services, Kind::Services(&[("WSAIFabricSvc", StartMode::Auto)], None))),
    note(
        rec(t(
            "sticky_keys",
            Category::Games,
            Kind::Reg(&[
                cu(r"Control Panel\Accessibility\StickyKeys", "Flags", ClearBits(HOTKEY_ACTIVE, "506"), Some(S("510"))),
                cu(r"Control Panel\Accessibility\ToggleKeys", "Flags", ClearBits(HOTKEY_ACTIVE, "58"), Some(S("62"))),
                cu(
                    r"Control Panel\Accessibility\Keyboard Response",
                    "Flags",
                    ClearBits(HOTKEY_ACTIVE, "122"),
                    Some(S("126")),
                ),
            ]),
        )),
        Note::Logoff,
    ),
    t(
        "dark_mode",
        Category::Conv,
        Kind::Reg(&[
            cu(PERSONALIZE, "AppsUseLightTheme", D(0), Some(D(1))),
            cu(PERSONALIZE, "SystemUsesLightTheme", D(0), Some(D(1))),
        ]),
    ),
    build(note(t("classic_menu", Category::Conv, Kind::ClassicMenu), Note::Explorer), WIN11),
    note(
        rec(t(
            "show_ext",
            Category::Conv,
            Kind::Reg(&[cu(
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
                "HideFileExt",
                D(0),
                Some(D(1)),
            )]),
        )),
        Note::Explorer,
    ),
    admin(t("hibernation", Category::Disk, Kind::Hibernate)),
];

pub fn tweak(id: &str) -> Option<&'static Tweak> {
    TWEAKS.iter().find(|t| t.id == id)
}

/// Набір змін. `on: None` — «усе рекомендоване».
#[derive(Debug, Clone, Copy)]
pub struct Profile {
    pub id: &'static str,
    pub on: Option<&'static [&'static str]>,
    pub off: &'static [&'static str],
}

pub const PROFILES: &[Profile] = &[
    Profile {
        id: "gaming",
        on: Some(&[
            "power_plan",
            "game_dvr",
            "game_mode",
            "mouse_accel",
            "sticky_keys",
            "startup_delay",
            "menu_delay",
            "gpu_scheduling",
            "windowed_opt",
            "no_ducking",
        ]),
        off: &[],
    },
    Profile {
        id: "work",
        on: Some(&[
            "startup_delay",
            "menu_delay",
            "web_search",
            "ads",
            "ad_id",
            "copilot",
            "recall",
            "classic_menu",
            "show_ext",
            "no_ducking",
        ]),
        off: &[],
    },
    Profile {
        id: "laptop",
        on: Some(&["startup_delay", "ads", "ad_id", "recall", "game_dvr", "transparency"]),
        off: &["power_plan"],
    },
    Profile { id: "max", on: None, off: &[] },
];

pub fn profile(id: &str) -> Option<&'static Profile> {
    PROFILES.iter().find(|p| p.id == id)
}

/// Ці служби Opti не змінює ніколи: без них ламаються Windows, оновлення, безпека, звук,
/// мережа чи введення тексту. Перевіряє тест.
pub const PROTECTED_SERVICES: &[&str] = &[
    "wuauserv",
    "usosvc",
    "bits",
    "cryptsvc",
    "trustedinstaller",
    "windefend",
    "wdnissvc",
    "mpssvc",
    "securityhealthservice",
    "sppsvc",
    "rpcss",
    "dcomlaunch",
    "rpceptmapper",
    "eventlog",
    "schedule",
    "winmgmt",
    "profsvc",
    "samss",
    "plugplay",
    "power",
    "gpsvc",
    "audiosrv",
    "audioendpointbuilder",
    "themes",
    "wsearch",
    "sysmain",
    "textinputmanagementservice",
    "tabletinputservice",
    "dhcp",
    "dnscache",
    "nsi",
    "netprofm",
    "wlansvc",
    "bfe",
    "lanmanworkstation",
    "appxsvc",
    "clipsvc",
    "installservice",
    "staterepository",
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn catalog_has_45_tweaks_with_unique_ids() {
        let ids: HashSet<_> = TWEAKS.iter().map(|t| t.id).collect();
        assert_eq!(ids.len(), TWEAKS.len());
        assert_eq!(TWEAKS.len(), 45);
    }

    #[test]
    fn protected_services_are_never_touched() {
        for t in TWEAKS {
            if let Kind::Services(list, _) = t.kind {
                for (name, _) in list {
                    assert!(!PROTECTED_SERVICES.contains(&name.to_lowercase().as_str()), "{} чіпає {name}", t.id);
                }
                assert!(t.admin, "{}: службам потрібні права адміністратора", t.id);
            }
        }
    }

    #[test]
    fn machine_wide_and_policy_registry_changes_need_admin() {
        for t in TWEAKS {
            if let Kind::Reg(vals) | Kind::Ucpd(vals) = t.kind {
                let policy = |v: &V| v.key.to_lowercase().starts_with(r"software\policies");
                if vals.iter().any(|v| v.hive == Hive::LocalMachine || policy(v)) {
                    assert!(t.admin, "{}", t.id);
                }
            }
        }
    }

    #[test]
    fn profiles_mention_only_known_tweaks() {
        for p in PROFILES {
            for id in p.on.unwrap_or(&[]).iter().chain(p.off) {
                assert!(tweak(id).is_some(), "{}: {id}", p.id);
            }
        }
    }

    #[test]
    fn every_category_has_tweaks() {
        for c in Category::ORDER {
            assert!(TWEAKS.iter().any(|t| t.category == c), "{c:?}");
        }
    }
}
