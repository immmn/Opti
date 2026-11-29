//! The advanced startup list ("like Autoruns"): categories, the file an entry starts, its signer.

use crate::startup::exe_from_command;

/// Where an entry starts from: the chips of the advanced tab, in their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    /// Run keys, startup folders, Winlogon, Active Setup.
    Logon,
    /// Task Scheduler.
    Tasks,
    Services,
    Drivers,
    /// Context menu handlers, icon overlays, Browser Helper Objects and other Explorer add-ins.
    Explorer,
    /// IFEO debuggers, AppInit and AppCert DLLs, Winsock providers.
    Other,
}

impl Category {
    pub const ALL: [Category; 6] =
        [Category::Logon, Category::Tasks, Category::Services, Category::Drivers, Category::Explorer, Category::Other];

    pub fn id(self) -> &'static str {
        match self {
            Category::Logon => "logon",
            Category::Tasks => "tasks",
            Category::Services => "services",
            Category::Drivers => "drivers",
            Category::Explorer => "explorer",
            Category::Other => "other",
        }
    }

    pub fn from_id(id: &str) -> Option<Category> {
        Category::ALL.into_iter().find(|c| c.id() == id)
    }

    /// Translation key of the chip.
    pub fn key(self) -> &'static str {
        match self {
            Category::Logon => "autoruns.cat.logon",
            Category::Tasks => "autoruns.cat.tasks",
            Category::Services => "autoruns.cat.services",
            Category::Drivers => "autoruns.cat.drivers",
            Category::Explorer => "autoruns.cat.explorer",
            Category::Other => "autoruns.cat.other",
        }
    }
}

/// The file a command (environment variables already expanded) starts. `rundll32` starts the DLL
/// it is given, so that DLL is the file: `rundll32.exe "C:\x\a.dll",Run` → `C:\x\a.dll`.
pub fn image_of_command(command: &str) -> String {
    let exe = exe_from_command(command);
    let name = exe.rsplit(['\\', '/']).next().unwrap_or(&exe).to_ascii_lowercase();
    if name != "rundll32.exe" && name != "rundll32" {
        return exe;
    }
    // The rest after the exe (an unquoted exe is a prefix of the command), then the DLL up to the comma.
    let trimmed = command.trim();
    let rest = match trimmed.strip_prefix('"') {
        Some(quoted) => quoted.split_once('"').map(|(_, rest)| rest).unwrap_or(""),
        None => trimmed.get(exe.len()..).unwrap_or(""),
    };
    // Switches of rundll32 itself go first: `rundll32.exe /d acproxy.dll,Run`.
    let mut rest = rest.trim_start();
    while rest.starts_with(['/', '-']) {
        rest = rest.split_once(char::is_whitespace).map_or("", |(_, after)| after.trim_start());
    }
    let dll = rest.split(',').next().unwrap_or("").trim().trim_matches('"').trim();
    // `-sta {CLSID}` and the like name no file: then rundll32 itself.
    if dll.is_empty() || dll.starts_with('{') {
        exe
    } else {
        dll.to_string()
    }
}

/// A driver's or service's `ImagePath` as a usual path: `\SystemRoot\…`, `System32\…` (relative to
/// Windows) and `\??\C:\…` are how the kernel writes them.
pub fn driver_path(image_path: &str, system_root: &str) -> String {
    let path = image_path.trim().trim_matches('"');
    let root = system_root.trim_end_matches('\\');
    let lower = path.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix(r"\systemroot\") {
        return format!(r"{root}\{}", &path[path.len() - rest.len()..]);
    }
    if let Some(rest) = path.strip_prefix(r"\??\") {
        return rest.to_string();
    }
    if lower.starts_with(r"system32\") || lower.starts_with(r"syswow64\") {
        return format!(r"{root}\{path}");
    }
    path.to_string()
}

/// Whether a verified signer is Microsoft's own: Windows and Microsoft products. Drivers of other
/// companies that Microsoft only tested ("Hardware Compatibility Publisher") are not.
pub fn is_microsoft(signer: &str) -> bool {
    let lower = signer.to_ascii_lowercase();
    lower.starts_with("microsoft ")
        && !lower.contains("hardware compatibility")
        && !lower.contains("3rd party")
        && !lower.contains("third party")
}

/// What turning an entry off may break: the warning before it says so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Risk {
    /// Drivers, boot and system services, Winlogon: Windows may not start or let anyone in.
    Boot,
    /// Defender, the firewall and antivirus programs.
    Security,
    /// Services the network needs.
    Network,
    /// IFEO debuggers, AppInit and AppCert DLLs: other programs rely on them.
    Programs,
    /// Microsoft's own services and tasks: a part of Windows may stop working.
    Windows,
}

impl Risk {
    /// Translation key of the warning text.
    pub fn key(self) -> &'static str {
        match self {
            Risk::Boot => "autoruns.risk.boot",
            Risk::Security => "autoruns.risk.security",
            Risk::Network => "autoruns.risk.network",
            Risk::Programs => "autoruns.risk.programs",
            Risk::Windows => "autoruns.risk.windows",
        }
    }
}

/// Where an entry sits, for the risk rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    /// The Winlogon `Shell`, `Userinit` or `Taskman` value.
    Winlogon,
    /// IFEO `Debugger`, `AppInit_DLLs`, `AppCertDlls`.
    Injection,
    Usual,
}

/// Windows' own security services (and the tray icon of Windows Security).
const SECURITY_NAMES: [&str; 13] = [
    "WinDefend",
    "WdNisSvc",
    "WdNisDrv",
    "WdFilter",
    "WdBoot",
    "Sense",
    "SecurityHealthService",
    "SecurityHealth",
    "wscsvc",
    "mpssvc",
    "BFE",
    "SgrmBroker",
    "MDCoreSvc",
];
/// Publishers of antivirus programs (a part of the signer's name, lower case).
const SECURITY_VENDORS: [&str; 16] = [
    "eset",
    "kaspersky",
    "avast",
    "avg technologies",
    "bitdefender",
    "norton",
    "nortonlifelock",
    "gen digital",
    "mcafee",
    "malwarebytes",
    "sophos",
    "trend micro",
    "avira",
    "doctor web",
    "f-secure",
    "comodo",
];
/// Services the network needs.
const NETWORK_NAMES: [&str; 9] = [
    "Dhcp",
    "Dnscache",
    "NlaSvc",
    "nsi",
    "netprofm",
    "Wlansvc",
    "WinHttpAutoProxySvc",
    "iphlpsvc",
    "LanmanWorkstation",
];

/// What turning off may break. `name` — the service key name or the entry's name, `publisher` — the
/// verified signer, `early` — a boot or system start type.
pub fn risk(category: Category, spot: Spot, name: &str, publisher: Option<&str>, early: bool) -> Option<Risk> {
    let named = |list: &[&str]| list.iter().any(|n| n.eq_ignore_ascii_case(name));
    let vendor = publisher.map(str::to_ascii_lowercase).is_some_and(|p| SECURITY_VENDORS.iter().any(|v| p.contains(v)));
    if named(&SECURITY_NAMES) || vendor {
        return Some(Risk::Security);
    }
    if category == Category::Drivers || early || spot == Spot::Winlogon {
        return Some(Risk::Boot);
    }
    if named(&NETWORK_NAMES) {
        return Some(Risk::Network);
    }
    if spot == Spot::Injection {
        return Some(Risk::Programs);
    }
    let microsoft = publisher.is_some_and(is_microsoft);
    (microsoft && matches!(category, Category::Services | Category::Tasks)).then_some(Risk::Windows)
}

/// Windows' own Winlogon programs: without `explorer.exe` and `userinit.exe` from the Windows
/// folder no one can sign in, so these are never turned off.
pub fn windows_logon_file(image: &str, system_root: &str) -> bool {
    let lower = image.replace('/', "\\").to_lowercase();
    let root = system_root.trim_end_matches('\\').to_lowercase();
    let (folder, file) = lower.rsplit_once('\\').unwrap_or(("", &lower));
    let in_windows = folder == root || folder == format!(r"{root}\system32");
    in_windows && matches!(file, "explorer.exe" | "userinit.exe")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn risky_entries_say_what_may_break() {
        let ms = Some("Microsoft Windows");
        let usual = Spot::Usual;
        assert_eq!(risk(Category::Drivers, usual, "nvlddmkm", Some("NVIDIA Corporation"), false), Some(Risk::Boot));
        assert_eq!(risk(Category::Services, usual, "SomeSvc", None, true), Some(Risk::Boot));
        assert_eq!(risk(Category::Logon, Spot::Winlogon, "Shell", ms, false), Some(Risk::Boot));
        assert_eq!(risk(Category::Services, usual, "WinDefend", ms, false), Some(Risk::Security));
        assert_eq!(risk(Category::Logon, usual, "SecurityHealth", ms, false), Some(Risk::Security));
        assert_eq!(risk(Category::Services, usual, "ekrn", Some("ESET, spol. s r.o."), false), Some(Risk::Security));
        // A security driver: Security, the clearer reason, wins over Boot.
        assert_eq!(risk(Category::Drivers, usual, "WdFilter", ms, true), Some(Risk::Security));
        assert_eq!(risk(Category::Services, usual, "Dnscache", ms, false), Some(Risk::Network));
        assert_eq!(risk(Category::Other, Spot::Injection, "taskmgr.exe", None, false), Some(Risk::Programs));
        assert_eq!(risk(Category::Tasks, usual, "Some task", ms, false), Some(Risk::Windows));
        assert_eq!(risk(Category::Services, usual, "Spooler", ms, false), Some(Risk::Windows));
    }

    #[test]
    fn ordinary_programs_are_turned_off_without_a_warning() {
        assert_eq!(risk(Category::Logon, Spot::Usual, "Steam", Some("Valve Corp."), false), None);
        assert_eq!(risk(Category::Tasks, Spot::Usual, "GoogleUpdate", Some("Google LLC"), false), None);
        assert_eq!(risk(Category::Services, Spot::Usual, "SteamService", None, false), None);
        // Microsoft's Explorer add-ins are not services: no warning.
        assert_eq!(risk(Category::Explorer, Spot::Usual, "Sharing", Some("Microsoft Windows"), false), None);
    }

    #[test]
    fn only_windows_own_logon_programs_are_kept_on() {
        let root = r"C:\WINDOWS";
        assert!(windows_logon_file(r"C:\WINDOWS\explorer.exe", root));
        assert!(windows_logon_file(r"c:\windows\system32\USERINIT.EXE", root));
        // Another shell, or explorer.exe elsewhere, can be turned off.
        assert!(!windows_logon_file(r"C:\Program Files\Shell\explorer.exe", root));
        assert!(!windows_logon_file(r"C:\WINDOWS\system32\other.exe", root));
    }

    #[test]
    fn categories_round_trip_by_id() {
        for c in Category::ALL {
            assert_eq!(Category::from_id(c.id()), Some(c));
            assert!(c.key().starts_with("autoruns.cat."));
        }
        assert_eq!(Category::from_id("all"), None);
    }

    #[test]
    fn rundll32_starts_the_dll_it_is_given() {
        assert_eq!(image_of_command(r#""C:\Program Files\App\app.exe" --tray"#), r"C:\Program Files\App\app.exe");
        assert_eq!(
            image_of_command(r#"C:\Windows\system32\rundll32.exe "C:\Program Files\X\x.dll",Start"#),
            r"C:\Program Files\X\x.dll"
        );
        assert_eq!(image_of_command(r#""C:\Windows\System32\RUNDLL32.EXE" C:\X\y.dll,Run 1"#), r"C:\X\y.dll");
        assert_eq!(image_of_command("rundll32.exe shell32.dll,Control_RunDLL"), "shell32.dll");
        // Its own switches are not the DLL (Windows' Autochk task).
        assert_eq!(
            image_of_command(r"C:\Windows\system32\rundll32.exe /d acproxy.dll,PerformAutochkOperations"),
            "acproxy.dll"
        );
        assert_eq!(image_of_command("rundll32.exe -sta {0000-1111}"), "rundll32.exe");
        // rundll32 without a DLL: the exe itself.
        assert_eq!(image_of_command("rundll32.exe"), "rundll32.exe");
    }

    #[test]
    fn kernel_paths_become_usual_ones() {
        let root = r"C:\WINDOWS";
        assert_eq!(driver_path(r"\SystemRoot\System32\drivers\a.sys", root), r"C:\WINDOWS\System32\drivers\a.sys");
        assert_eq!(driver_path(r"System32\drivers\b.sys", root), r"C:\WINDOWS\System32\drivers\b.sys");
        assert_eq!(driver_path(r"\??\C:\Program Files\X\c.sys", root), r"C:\Program Files\X\c.sys");
        assert_eq!(driver_path(r#""C:\X\d.sys""#, root), r"C:\X\d.sys");
    }

    #[test]
    fn only_microsofts_own_signers_count_as_microsoft() {
        assert!(is_microsoft("Microsoft Windows"));
        assert!(is_microsoft("Microsoft Corporation"));
        assert!(is_microsoft("Microsoft Windows Publisher"));
        assert!(!is_microsoft("Microsoft Windows Hardware Compatibility Publisher"));
        assert!(!is_microsoft("Microsoft 3rd Party Application Component"));
        assert!(!is_microsoft("Realtek Semiconductor Corp."));
        assert!(!is_microsoft("Microsoftish Ltd"));
    }
}
