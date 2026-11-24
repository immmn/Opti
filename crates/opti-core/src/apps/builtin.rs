//! Built-in Windows programs (Appx packages) that Opti offers to remove, and the ones it never
//! touches. Package names compare without case; `*` stands for any run of characters.

/// A program from the list. Its name is the translation key `appx.<key>`, its description
/// (when `desc`) — `appx.<key>.d`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Builtin {
    pub key: &'static str,
    /// Package name (`Package.Id.Name`) or a pattern with `*`.
    pub pattern: &'static str,
    /// Marked for removal right away.
    pub recommended: bool,
    pub desc: bool,
}

const fn b(key: &'static str, pattern: &'static str, recommended: bool, desc: bool) -> Builtin {
    Builtin { key, pattern, recommended, desc }
}

/// What can be removed, in the order it is shown.
pub const LIST: &[Builtin] = &[
    // Advertising of partners that Windows installs by itself.
    b("candy", "king.com.*", true, true),
    b("tiktok", "BytedancePte.Ltd.TikTok", true, true),
    b("facebook", "Facebook.*", true, true),
    b("disney", "Disney.*", true, true),
    b("prime", "AmazonVideo.PrimeVideo", true, true),
    b("linkedin", "7EE7776C.LinkedInforWindows", true, true),
    b("spotify", "SpotifyAB.SpotifyMusic", false, true),
    // Microsoft.
    b("news", "Microsoft.BingNews", true, true),
    b("bing", "Microsoft.BingSearch", true, true),
    b("weather", "Microsoft.BingWeather", false, false),
    b("solitaire", "Microsoft.MicrosoftSolitaireCollection", true, true),
    b("tips", "Microsoft.Getstarted", true, true),
    b("help", "Microsoft.GetHelp", false, true),
    b("office", "Microsoft.MicrosoftOfficeHub", true, true),
    b("feedback", "Microsoft.WindowsFeedbackHub", true, false),
    b("clipchamp", "Clipchamp.Clipchamp", true, true),
    b("movies", "Microsoft.ZuneVideo", true, false),
    b("maps", "Microsoft.WindowsMaps", false, false),
    b("people", "Microsoft.People", true, false),
    b("todo", "Microsoft.Todos", false, true),
    b("automate", "Microsoft.PowerAutomateDesktop", true, true),
    b("sticky", "Microsoft.MicrosoftStickyNotes", false, false),
    b("recorder", "Microsoft.WindowsSoundRecorder", false, false),
    b("phone", "Microsoft.YourPhone", false, true),
    b("outlook", "Microsoft.OutlookForWindows", false, true),
    b("teams", "MSTeams", false, false),
    b("teams_old", "MicrosoftTeams", false, false),
    b("copilot", "Microsoft.Copilot", false, true),
    b("devhome", "Microsoft.Windows.DevHome", true, true),
    b("quickassist", "MicrosoftCorporationII.QuickAssist", false, true),
    b("cortana", "Microsoft.549981C3F5F10", true, false),
    b("mixed", "Microsoft.MixedReality.Portal", true, true),
];

/// Never removed, even if a pattern above matched by mistake: the Store and its installer,
/// photos, calculator, terminal, notepad, paint, snipping tool, Windows Security, Edge, Xbox and
/// the game bar, all libraries and parts of Windows itself.
pub const PROTECTED: &[&str] = &[
    "Microsoft.WindowsStore",
    "Microsoft.StorePurchaseApp",
    "Microsoft.DesktopAppInstaller",
    "Microsoft.Winget*",
    "Microsoft.Windows.Photos",
    "Microsoft.WindowsCalculator",
    "Microsoft.WindowsTerminal",
    "Microsoft.WindowsNotepad",
    "Microsoft.Paint",
    "Microsoft.ScreenSketch",
    "Microsoft.SecHealthUI",
    "Microsoft.MicrosoftEdge*",
    "Microsoft.Xbox*",
    "Microsoft.GamingApp",
    "Microsoft.VCLibs*",
    "Microsoft.UI.Xaml*",
    "Microsoft.NET*",
    "Microsoft.WindowsAppRuntime*",
    "MicrosoftWindows.*",
    "Microsoft.Windows.*Experience*",
    "windows.*",
];

/// Whether `name` fits `pattern` (`*` — any run of characters), without case.
pub fn fits(pattern: &str, name: &str) -> bool {
    let (p, n) = (pattern.to_ascii_lowercase(), name.to_ascii_lowercase());
    let parts: Vec<&str> = p.split('*').collect();
    if parts.len() == 1 {
        return p == n;
    }
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if !n.starts_with(first) || n.len() < first.len() + last.len() || !n.ends_with(last) {
        return false;
    }
    let mut rest = &n[first.len()..n.len() - last.len()];
    for part in &parts[1..parts.len() - 1] {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    true
}

pub fn is_protected(name: &str) -> bool {
    PROTECTED.iter().any(|p| fits(p, name))
}

/// The list entry for a package name; protected packages have none.
pub fn find(name: &str) -> Option<&'static Builtin> {
    if is_protected(name) {
        return None;
    }
    LIST.iter().find(|b| fits(b.pattern, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_fit_without_case() {
        assert!(fits("king.com.*", "king.com.CandyCrushSaga"));
        assert!(fits("Microsoft.Windows.*Experience*", "Microsoft.Windows.ShellExperienceHost"));
        assert!(fits("Microsoft.BingNews", "microsoft.bingnews"));
        assert!(!fits("Microsoft.BingNews", "Microsoft.BingNewsX"));
        assert!(!fits("Facebook.*", "Facebook"));
        assert!(fits("a*b*c", "a-x-b-y-c"));
        assert!(!fits("a*b*c", "a-x-c-b"));
    }

    #[test]
    fn protected_packages_are_never_found_even_by_a_broad_pattern() {
        let keep = [
            "Microsoft.WindowsStore",
            "Microsoft.DesktopAppInstaller",
            "Microsoft.Windows.Photos",
            "Microsoft.WindowsCalculator",
            "Microsoft.SecHealthUI",
            "Microsoft.MicrosoftEdge.Stable",
            "Microsoft.XboxGamingOverlay",
            "Microsoft.GamingApp",
            "Microsoft.VCLibs.140.00",
            "Microsoft.UI.Xaml.2.8",
            "Microsoft.WindowsAppRuntime.1.8",
            "MicrosoftWindows.Client.FileExp",
            "Microsoft.Windows.StartMenuExperienceHost",
            "windows.immersivecontrolpanel",
        ];
        for name in keep {
            assert!(is_protected(name), "{name}");
            assert!(find(name).is_none(), "{name}");
        }
        // Every protected pattern stops a list pattern that would match the same name.
        for p in PROTECTED {
            let sample = p.replace('*', "X");
            assert!(find(&sample).is_none(), "{sample}");
        }
    }

    #[test]
    fn no_list_entry_is_protected_and_keys_are_unique() {
        for b in LIST {
            let sample = b.pattern.replace('*', "Sample");
            assert_eq!(find(&sample).map(|f| f.key), Some(b.key), "{}", b.pattern);
            assert_eq!(LIST.iter().filter(|o| o.key == b.key).count(), 1, "{}", b.key);
        }
    }

    #[test]
    fn list_entries_are_found_by_package_name() {
        assert_eq!(find("king.com.CandyCrushSodaSaga").map(|b| b.key), Some("candy"));
        assert_eq!(find("Microsoft.BingNews").map(|b| (b.key, b.recommended)), Some(("news", true)));
        assert!(find("Microsoft.WindowsCalculator").is_none());
        assert!(find("Some.Unknown.App").is_none());
    }
}
