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
    let dll = rest.trim_start().split(',').next().unwrap_or("").trim().trim_matches('"').trim();
    if dll.is_empty() {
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

#[cfg(test)]
mod tests {
    use super::*;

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
