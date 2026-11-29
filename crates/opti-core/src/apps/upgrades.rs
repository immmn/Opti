//! Updates of installed programs found by `winget upgrade`: reading its table, what to show and
//! when to look again.

use serde::{Deserialize, Serialize};

/// One program with a newer version available.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Upgrade {
    pub name: String,
    pub id: String,
    pub version: String,
    pub available: String,
}

/// Reads the tables printed by `winget upgrade`. Column borders come from the header line right
/// above the line of dashes, so the language of Windows does not matter. Lines after a table
/// ("30 upgrades available.") and rows without an id or versions are dropped. Several tables
/// (packages that need explicit targeting are listed in a second one) are all read.
pub fn parse(text: &str) -> Vec<Upgrade> {
    let lines: Vec<&str> = text.lines().map(clean_line).collect();
    let mut out: Vec<Upgrade> = Vec::new();
    let mut i = 1;
    while i < lines.len() {
        let is_rule = lines[i].len() >= 10 && lines[i].trim_end().chars().all(|c| c == '-');
        if !is_rule {
            i += 1;
            continue;
        }
        let starts = column_starts(lines[i - 1]);
        i += 1;
        if starts.len() < 4 {
            continue;
        }
        while i < lines.len() && !lines[i].trim().is_empty() {
            let cells = cut(lines[i], &starts);
            let cell = |n: usize| cells.get(n).cloned().unwrap_or_default();
            let row = Upgrade { name: cell(0), id: cell(1), version: cell(2), available: cell(3) };
            let id_ok = !row.id.is_empty() && !row.id.contains(char::is_whitespace);
            if id_ok && !row.version.is_empty() && !row.available.is_empty() && !out.iter().any(|u| u.id == row.id) {
                out.push(row);
            }
            i += 1;
        }
    }
    out
}

/// winget draws a spinner with carriage returns before the table: only what follows the last
/// one is the line itself.
fn clean_line(line: &str) -> &str {
    line.rsplit('\r').next().unwrap_or(line)
}

/// Display columns where each header word starts.
fn column_starts(header: &str) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut col = 0;
    let mut prev_space = true;
    for c in header.chars() {
        let space = c.is_whitespace();
        if !space && prev_space {
            starts.push(col);
        }
        prev_space = space;
        col += width(c);
    }
    starts
}

/// Cuts a row at the display columns `starts`.
fn cut(line: &str, starts: &[usize]) -> Vec<String> {
    let mut cells = vec![String::new(); starts.len()];
    let mut col = 0;
    for c in line.chars() {
        let n = starts.iter().rposition(|&s| s <= col).unwrap_or(0);
        cells[n].push(c);
        col += width(c);
    }
    cells.iter().map(|s| s.trim().to_string()).collect()
}

/// How many console columns a character takes: two for East Asian wide characters.
fn width(c: char) -> usize {
    let wide = matches!(c as u32,
        0x1100..=0x115F | 0x2E80..=0x303E | 0x3041..=0x33FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF
        | 0xA000..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFF60
        | 0xFFE0..=0xFFE6 | 0x1F300..=0x1F64F | 0x1F900..=0x1F9FF | 0x20000..=0x3FFFD);
    if wide {
        2
    } else {
        1
    }
}

/// What the last check found (`apps.json` in the data folder).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checked {
    /// When it was checked (Unix, s); 0 — never.
    #[serde(default)]
    pub at: u64,
    #[serde(default)]
    pub items: Vec<Upgrade>,
}

/// After this long the result is too old for advice on the Home page.
pub const FRESH_FOR: u64 = 3 * 86_400;
/// The background check runs this often.
pub const EVERY: u64 = 86_400;
/// The first background check waits this long after Opti starts.
pub const FIRST_DELAY: u64 = 600;
/// Opening the page checks again only when the last check is older than this.
pub const PAGE_FRESH: u64 = 300;

impl Checked {
    /// Updates not skipped by the user (`skip` — winget ids).
    pub fn pending<'a>(&'a self, skip: &'a [String]) -> impl Iterator<Item = &'a Upgrade> + 'a {
        self.items.iter().filter(move |u| !skipped(skip, &u.id))
    }

    /// For the Home page: how many updates wait, if the result is fresh and there are any.
    pub fn advice_count(&self, skip: &[String], now: u64) -> Option<u32> {
        if self.at == 0 || now.saturating_sub(self.at) > FRESH_FOR {
            return None;
        }
        let n = self.pending(skip).count() as u32;
        (n > 0).then_some(n)
    }
}

/// Whether the user said "do not update" for this id (ids compare without case, like winget).
pub fn skipped(skip: &[String], id: &str) -> bool {
    skip.iter().any(|s| s.eq_ignore_ascii_case(id))
}

/// Seconds until the next background check: a day after the last one, but not sooner than
/// [`FIRST_DELAY`] after the start.
pub fn next_check_in(last: u64, now: u64) -> u64 {
    (last + EVERY).saturating_sub(now).max(FIRST_DELAY)
}

/// winget result code that truly means "already current": the package is already installed
/// (`PACKAGE_ALREADY_INSTALLED`).
const UP_TO_DATE: u32 = 0x8A15_0061;

/// winget result codes of an update attempt that changed nothing although the program is still
/// listed as outdated: `UPDATE_NOT_APPLICABLE` (0x8A15002B, "No applicable update found": the
/// only installer in the manifest does not fit this installation, e.g. a per-user Viber against a
/// machine-wide MSI), `UPDATE_INSTALL_TECHNOLOGY_MISMATCH` (0x8A15008E) and
/// `INSTALL_ALREADY_INSTALLED` (0x8A15010D, "another version is already installed"). Counting them
/// as done made the row come back after every check.
const CANT_UPDATE: [u32; 3] = [0x8A15_002B, 0x8A15_008E, 0x8A15_010D];

/// What an update ended with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// The program is running.
    Running,
    /// Another installation is in progress.
    Busy,
    /// No connection to the catalog or the download failed.
    Network,
    /// A restart finishes the update.
    Reboot,
    /// The installation failed and asks for a restart before another try.
    RestartFirst,
    /// The installer was cancelled (for example, UAC was declined).
    Cancelled,
    /// winget cannot update this installation (see [`CANT_UPDATE`]): the program has to update
    /// itself, or the user hides it with "Do not update".
    CantUpdate,
    Other(u32),
}

impl Outcome {
    pub fn from_code(code: i32) -> Outcome {
        let code = code as u32;
        match code {
            0 => Outcome::Done,
            UP_TO_DATE => Outcome::Done,
            c if CANT_UPDATE.contains(&c) => Outcome::CantUpdate,
            0x8A15_0101 | 0x8A15_0103 => Outcome::Running,
            0x8A15_0102 => Outcome::Busy,
            // Source data missing, sources not opened, download failed, no network.
            0x8A15_000F | 0x8A15_004B | 0x8A15_0008 | 0x8A15_0107 => Outcome::Network,
            // Restart to finish the installation; the PC restarts by itself.
            0x8A15_0109 | 0x8A15_010B => Outcome::Reboot,
            // "Installation failed. Restart your PC then try again."
            0x8A15_010A => Outcome::RestartFirst,
            // Cancelled by the user: winget's own code and the installer's (MSI 1602,
            // ERROR_CANCELLED 1223).
            0x8A15_010C | 1602 | 1223 => Outcome::Cancelled,
            other => Outcome::Other(other),
        }
    }

    /// Translation key of the short message under the row.
    pub fn key(self) -> &'static str {
        match self {
            Outcome::Done => "apps.res.done",
            Outcome::Running => "apps.res.running",
            Outcome::Busy => "apps.res.busy",
            Outcome::Network => "apps.res.network",
            Outcome::Reboot => "apps.res.reboot",
            Outcome::RestartFirst => "apps.res.restart_first",
            Outcome::Cancelled => "apps.res.cancelled",
            Outcome::CantUpdate => "apps.res.cant",
            Outcome::Other(_) => "apps.res.other",
        }
    }

    /// Whether the program is updated (a restart may still be needed).
    pub fn updated(self) -> bool {
        matches!(self, Outcome::Done | Outcome::Reboot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENGLISH: &str = "\
Name                                                         Id                                 Version       Available
---------------------------------------------------------------------------------------------------------------------------
7-Zip 24.09 (x64)                                            7zip.7zip                          24.09         26.06
HWiNFO® 64                                                   REALiX.HWiNFO                      8.46          8.60
Microsoft Visual C++ v14 Redistributable (x64) - 14.51.36247 Microsoft.VCRedist.2015+.x64       14.51.36247.0 14.52.37029.0
VLC media player                                             VideoLAN.VLC                       3.0.23        3.0.24
4 upgrades available.
";

    #[test]
    fn english_table_is_read() {
        let rows = parse(ENGLISH);
        assert_eq!(rows.len(), 4);
        assert_eq!(
            rows[0],
            Upgrade {
                name: "7-Zip 24.09 (x64)".into(),
                id: "7zip.7zip".into(),
                version: "24.09".into(),
                available: "26.06".into()
            }
        );
        assert_eq!(rows[1].name, "HWiNFO® 64");
        assert_eq!(rows[2].name, "Microsoft Visual C++ v14 Redistributable (x64) - 14.51.36247");
        assert_eq!((rows[2].version.as_str(), rows[2].available.as_str()), ("14.51.36247.0", "14.52.37029.0"));
        assert_eq!(rows[3].id, "VideoLAN.VLC");
    }

    #[test]
    fn localized_header_with_a_source_column_and_a_spinner() {
        let text = concat!(
            "\r   - \r   \\ \rІм'я                 ID                  Версія   Доступно Джерело\r\n",
            "---------------------------------------------------------------------\r\n",
            "Notepad++ (x64)      Notepad++.Notepad++ 8.9.8.1  8.9.9.1  winget\r\n",
            "Обсідіан…            Obsidian.Obsidian   1.14.4   1.15.1   winget\r\n",
            "Оновлень: 2.\r\n",
        );
        let rows = parse(text);
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert_eq!(rows[0].id, "Notepad++.Notepad++");
        assert_eq!(rows[1].name, "Обсідіан…");
        assert_eq!(rows[1].available, "1.15.1");
    }

    #[test]
    fn wide_characters_take_two_columns() {
        let text = "Name       Id             Version Available
-------------------------------------------
微信       Tencent.WeChat 3.9     4.0
";
        let rows = parse(text);
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!((rows[0].name.as_str(), rows[0].id.as_str()), ("微信", "Tencent.WeChat"));
    }

    #[test]
    fn second_table_is_read_and_noise_is_dropped() {
        let text = format!(
            "{ENGLISH}
2 package(s) have version numbers that cannot be determined.

The following packages have an upgrade available, but require explicit targeting for upgrade:
Name    Id               Version Available
------------------------------------------
Discord Discord.Discord  1.0.9   1.0.10
"
        );
        let rows = parse(&text);
        assert_eq!(rows.len(), 5);
        assert_eq!((rows[4].name.as_str(), rows[4].id.as_str()), ("Discord", "Discord.Discord"));
    }

    #[test]
    fn empty_and_unknown_outputs_give_nothing() {
        assert!(parse("").is_empty());
        assert!(parse("No installed package found matching input criteria.\r\n").is_empty());
        assert!(parse("Name Id Version Available\n--------------------------\n").is_empty());
    }

    #[test]
    fn skipped_programs_are_not_pending_and_advice_needs_a_fresh_result() {
        let checked = Checked { at: 1_000, items: parse(ENGLISH) };
        let skip = vec!["videolan.vlc".to_string()];
        assert_eq!(checked.pending(&skip).count(), 3);
        assert_eq!(checked.advice_count(&skip, 1_000 + FRESH_FOR), Some(3));
        assert_eq!(checked.advice_count(&skip, 1_001 + FRESH_FOR), None, "too old");
        let all: Vec<String> = checked.items.iter().map(|u| u.id.clone()).collect();
        assert_eq!(checked.advice_count(&all, 1_000), None, "everything skipped");
        assert_eq!(Checked::default().advice_count(&[], 10), None, "never checked");
    }

    #[test]
    fn background_check_runs_daily_but_not_right_at_start() {
        assert_eq!(next_check_in(0, 1_000_000), FIRST_DELAY, "never checked");
        assert_eq!(next_check_in(1_000_000, 1_000_000 + 3_600), EVERY - 3_600);
        assert_eq!(next_check_in(1_000_000, 1_000_000 + EVERY - 60), FIRST_DELAY);
    }

    #[test]
    fn codes_where_winget_changed_nothing_are_not_updates() {
        // Viber (per-user install, machine-wide MSI in the manifest) and Epic Online Services.
        for code in [0x8A15_002B_u32, 0x8A15_008E, 0x8A15_010D] {
            let outcome = Outcome::from_code(code as i32);
            assert_eq!(outcome, Outcome::CantUpdate, "{code:#x}");
            assert!(!outcome.updated(), "{code:#x}");
        }
        assert_eq!(Outcome::CantUpdate.key(), "apps.res.cant");
        assert!(Outcome::from_code(0x8A15_0061_u32 as i32).updated(), "already installed is current");
    }

    #[test]
    fn winget_codes_become_short_messages() {
        assert_eq!(Outcome::from_code(0), Outcome::Done);
        assert_eq!(Outcome::from_code(0x8A15_0061_u32 as i32), Outcome::Done);
        assert_eq!(Outcome::from_code(0x8A15_0101_u32 as i32), Outcome::Running);
        assert_eq!(Outcome::from_code(0x8A15_0109_u32 as i32), Outcome::Reboot);
        assert!(Outcome::Reboot.updated());
        // Codes checked with `winget error` (29.11.2026).
        assert_eq!(Outcome::from_code(0x8A15_010A_u32 as i32), Outcome::RestartFirst, "failed, restart first");
        assert!(!Outcome::RestartFirst.updated());
        assert_eq!(Outcome::from_code(0x8A15_010C_u32 as i32), Outcome::Cancelled);
        assert_eq!(Outcome::from_code(0x8A15_0104_u32 as i32), Outcome::Other(0x8A15_0104), "missing dependency");
        assert_eq!(Outcome::from_code(0x8A15_0011_u32 as i32), Outcome::Other(0x8A15_0011), "installer hash");
        assert_eq!(Outcome::from_code(0x8A15_0107_u32 as i32), Outcome::Network);
        assert_eq!(Outcome::from_code(-1), Outcome::Other(u32::MAX));
        assert_eq!(Outcome::Other(5).key(), "apps.res.other");
    }
}
