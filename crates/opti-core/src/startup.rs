//! Автозапуск: правила, незалежні від Windows (розбір команди, байти стану).
//!
//! Вмикання й вимикання — як у Диспетчері завдань: через значення в `StartupApproved`.
//! Сам запис автозапуску не видаляється, тому все можна повернути.

/// Перший байт стану: парний — увімкнено, непарний — вимкнено. Запис без стану — увімкнений.
pub fn is_enabled(state: Option<&[u8]>) -> bool {
    state.and_then(|s| s.first()).is_none_or(|b| b & 1 == 0)
}

/// Значення стану, яке записує Диспетчер завдань.
/// Вимкнено: `03 00 00 00` + FILETIME моменту вимкнення; увімкнено: `02` і нулі.
pub fn state_bytes(enabled: bool, filetime_now: u64) -> Vec<u8> {
    if enabled {
        let mut bytes = vec![0u8; 12];
        bytes[0] = 0x02;
        bytes
    } else {
        let mut bytes = vec![0x03, 0, 0, 0];
        bytes.extend_from_slice(&filetime_now.to_le_bytes());
        bytes
    }
}

/// Підставляє змінні середовища: `%ProgramFiles%\x` → `C:\Program Files\x`.
/// Невідома змінна лишається як є.
pub fn expand_vars(text: &str, lookup: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 => {
                let name = &after[..end];
                match lookup(name) {
                    Some(value) => out.push_str(&value),
                    None => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Виконуваний файл із командного рядка автозапуску.
pub fn exe_from_command(command: &str) -> String {
    let cmd = command.trim();
    if let Some(quoted) = cmd.strip_prefix('"') {
        return quoted.split('"').next().unwrap_or("").to_string();
    }
    // Програма без шляху (`cmd /c C:\x\start.bat`) — це саме перше слово.
    let first = cmd.split([' ', '\t', ',']).next().unwrap_or("");
    if !first.contains(['\\', '/', ':']) {
        return first.to_string();
    }
    // Інакше шлях із пробілами може тягнутися далі: до найближчого розширення, за яким слово скінчилось.
    let low = cmd.to_ascii_lowercase();
    let ends = |whole_word: bool| {
        [".exe", ".cmd", ".bat", ".com", ".lnk", ".vbs"]
            .iter()
            .flat_map(|ext| low.match_indices(ext).map(|(i, ext)| i + ext.len()))
            .filter(|&end| !whole_word || low[end..].chars().next().is_none_or(|c| matches!(c, ' ' | '\t' | ',' | '"')))
            .min()
    };
    ends(true).or_else(|| ends(false)).map_or(first, |end| &cmd[..end]).to_string()
}

/// `State` програми зі Store в автозапуску — `StartupTaskState` із WinRT: 2 — увімкнено, 4 — увімкнено
/// політикою, 0, 1 і 3 — ні. Друге — чи тримає стан політика: тоді його не змінити.
pub fn package_state(state: u32) -> (bool, bool) {
    (matches!(state, 2 | 4), matches!(state, 3 | 4))
}

/// Що пишуть Параметри Windows, коли користувач перемикає програму зі Store: (назва, тип реєстру, байти).
/// Час вимкнення — секунди Unix.
pub fn package_values(enabled: bool, unix_now: u64) -> [(&'static str, u32, Vec<u8>); 2] {
    const DWORD: u32 = 4;
    const QWORD: u32 = 11;
    let dword = |n: u32| n.to_le_bytes().to_vec();
    if enabled {
        [("State", DWORD, dword(2)), ("UserEnabledStartupOnce", DWORD, dword(1))]
    } else {
        [("State", DWORD, dword(1)), ("LastDisabledTime", QWORD, unix_now.to_le_bytes().to_vec())]
    }
}

/// The autostart command of Opti itself: `exe` started in the tray, without a window.
pub fn tray_command(exe: &str) -> String {
    format!("\"{exe}\" --tray")
}

/// Whether an autostart command starts `exe` (Windows paths: case does not matter, Cyrillic too).
pub fn starts(command: &str, exe: &str) -> bool {
    !exe.is_empty() && exe_from_command(command).to_lowercase() == exe.to_lowercase()
}

/// Назва для людей: ім'я значення реєстру або файла без «.lnk».
pub fn title(name: &str) -> String {
    let low = name.to_lowercase();
    if low.ends_with(".lnk") || low.ends_with(".url") {
        name[..name.len() - 4].to_string()
    } else {
        name.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_bytes_follow_task_manager() {
        assert!(is_enabled(None));
        assert!(is_enabled(Some(&[])));
        assert!(is_enabled(Some(&[0x02, 0, 0])));
        assert!(is_enabled(Some(&[0x06])));
        assert!(!is_enabled(Some(&[0x03, 0x11])));
        assert!(!is_enabled(Some(&[0x07])));
    }

    #[test]
    fn written_state_reads_back() {
        assert!(is_enabled(Some(&state_bytes(true, 123))));
        let off = state_bytes(false, 0x0102_0304_0506_0708);
        assert!(!is_enabled(Some(&off)));
        assert_eq!(off.len(), 12);
        assert_eq!(&off[4..], &[8, 7, 6, 5, 4, 3, 2, 1]);
    }

    #[test]
    fn exe_is_extracted_from_commands() {
        assert_eq!(exe_from_command(r#""C:\Program Files\App\app.exe" --tray"#), r"C:\Program Files\App\app.exe");
        assert_eq!(exe_from_command(r"C:\Tools\tool.exe /silent"), r"C:\Tools\tool.exe");
        assert_eq!(exe_from_command(r"C:\İ.exe"), r"C:\İ.exe");
        assert_eq!(exe_from_command(r"C:\Program Files\Thing\thing.exe -min"), r"C:\Program Files\Thing\thing.exe");
        assert_eq!(exe_from_command("rundll32 shell32.dll,Control_RunDLL"), "rundll32");
        assert_eq!(exe_from_command(""), "");
    }

    #[test]
    fn the_program_is_the_first_file_of_the_command() {
        assert_eq!(exe_from_command(r"cmd /c C:\Tools\start.bat"), "cmd");
        assert_eq!(exe_from_command(r"wscript C:\x\a.vbs"), "wscript");
        assert_eq!(exe_from_command(r"C:\a\run.cmd C:\b\x.exe"), r"C:\a\run.cmd");
        assert_eq!(exe_from_command(r"C:\site.com.old\my app.exe -s"), r"C:\site.com.old\my app.exe");
        assert_eq!(exe_from_command(r"C:\Windows\system32\userinit.exe,D:\x.exe"), r"C:\Windows\system32\userinit.exe");
        assert_eq!(exe_from_command(r"explorer.exe,D:\x.exe"), "explorer.exe");
        assert_eq!(exe_from_command(r"C:\Tools\noext -s"), r"C:\Tools\noext");
    }

    #[test]
    fn store_programs_keep_their_state_as_windows_does() {
        let states: Vec<_> = (0..6).map(package_state).collect();
        let expected = [(false, false), (false, false), (true, false), (false, true), (true, true), (false, false)];
        assert_eq!(states, expected);
        let [state, once] = package_values(true, 7);
        assert_eq!(state, ("State", 4, vec![2, 0, 0, 0]));
        assert_eq!(once, ("UserEnabledStartupOnce", 4, vec![1, 0, 0, 0]));
        let [state, time] = package_values(false, 7);
        assert_eq!(state, ("State", 4, vec![1, 0, 0, 0]));
        assert_eq!(time, ("LastDisabledTime", 11, vec![7, 0, 0, 0, 0, 0, 0, 0]));
    }

    #[test]
    fn environment_variables_are_expanded() {
        let lookup = |name: &str| (name.eq_ignore_ascii_case("ProgramFiles")).then(|| r"C:\Program Files".to_string());
        assert_eq!(expand_vars(r"%ProgramFiles%\App\a.exe", lookup), r"C:\Program Files\App\a.exe");
        assert_eq!(expand_vars(r"%Unknown%\a.exe", lookup), r"%Unknown%\a.exe");
        assert_eq!(expand_vars("100% sure", lookup), "100% sure");
        assert_eq!(expand_vars("no vars", lookup), "no vars");
    }

    #[test]
    fn opti_knows_its_own_autostart_command() {
        let exe = r"D:\Своє\Opti\Opti3.exe";
        let command = tray_command(exe);
        assert_eq!(command, r#""D:\Своє\Opti\Opti3.exe" --tray"#);
        assert!(starts(&command, exe));
        assert!(starts(&command, r"d:\СВОЄ\opti\opti3.EXE"), "case does not matter");
        assert!(!starts(r#""D:\Своє\Opti\Opti.exe" --tray"#, exe), "the old Python Opti");
        assert!(!starts(&command, ""));
    }

    #[test]
    fn titles_drop_shortcut_extensions() {
        assert_eq!(title("Discord.lnk"), "Discord");
        assert_eq!(title("Steam"), "Steam");
    }
}
