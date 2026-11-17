//! Захищені шляхи: що з вкладки «Диск» не можна перемістити в Кошик ні за яких умов.

use std::path::{Component, Path, PathBuf, Prefix};

/// Системні теки, обчислені один раз (у нижньому регістрі, без `\\?\` і кінцевого `\`).
pub struct Protected {
    windir: String,
    program_files: String,
    program_files_x86: String,
    program_data: String,
    users: String,
}

/// Нижній регістр, `/` → `\`, без `\\?\` і кінцевого `\`.
fn normalize(path: &Path) -> String {
    let text = path.to_string_lossy().replace('/', r"\").to_lowercase();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    text.trim_end_matches('\\').to_string()
}

/// Системні файли й теки в корені диска; захищені разом із усім вмістом.
const ROOT_NAMES: [&str; 16] = [
    "$recycle.bin",
    "system volume information",
    "recovery",
    "boot",
    "pagefile.sys",
    "hiberfil.sys",
    "swapfile.sys",
    "dumpstack.log.tmp",
    "bootmgr",
    "bootnxt",
    "bootsect.bak",
    "$winreagent",
    "config.msi",
    "$sysreset",
    "$windows.~bt",
    "$windows.~ws",
];

impl Protected {
    /// Теки з середовища; якщо змінної немає — типові для диска C.
    pub fn from_env() -> Protected {
        let var = |name: &str, default: &str| {
            std::env::var_os(name).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(default))
        };
        let users = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from(r"C:\Users"));
        Protected::new(
            &var("WINDIR", r"C:\Windows"),
            &var("ProgramFiles", r"C:\Program Files"),
            &var("ProgramFiles(x86)", r"C:\Program Files (x86)"),
            &var("ProgramData", r"C:\ProgramData"),
            &users,
        )
    }

    pub fn new(
        windir: &Path,
        program_files: &Path,
        program_files_x86: &Path,
        program_data: &Path,
        users: &Path,
    ) -> Protected {
        Protected {
            windir: normalize(windir),
            program_files: normalize(program_files),
            program_files_x86: normalize(program_files_x86),
            program_data: normalize(program_data),
            users: normalize(users),
        }
    }

    /// Чи можна перемістити шлях у Кошик (ruling 8). Шлях збираємо з компонентів (`.` і подвійні `\`
    /// зникають) і відмовляємо в усьому, що Win32 прочитав би інакше, ніж ми: `..`, компонент із
    /// кінцевою крапкою чи пробілом (Win32 їх обрізає), `~` (короткі імена 8.3), `:` (потоки
    /// NTFS) і не-«X:\» шляхи.
    pub fn can_recycle(&self, path: &Path) -> bool {
        let Some(p) = canonical(path) else { return false };
        let inside = |dir: &str| p == dir || p.strip_prefix(dir).is_some_and(|rest| rest.starts_with('\\'));
        if inside(&self.windir) {
            return false;
        }
        // Самі ці теки; вміст — можна.
        if [&self.program_files, &self.program_files_x86, &self.program_data, &self.users].contains(&&p) {
            return false;
        }
        // Профіль користувача — пряма дитина `Users`.
        if p.rsplit_once('\\').is_some_and(|(parent, _)| parent == self.users) {
            return false;
        }
        // Системні об'єкти в корені диска.
        let first = p[3..].split('\\').next().unwrap_or("");
        !ROOT_NAMES.contains(&first)
    }
}

/// «c:\a\b» із компонентів; `None` — шлях не абсолютний «буква:\…», це корінь диска або в ньому є
/// компонент, якому не можна довіряти (див. `can_recycle`).
fn canonical(path: &Path) -> Option<String> {
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else { return None };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else { return None };
    let Some(Component::RootDir) = parts.next() else { return None };
    let mut out = format!("{}:", char::from(letter).to_ascii_lowercase());
    for part in parts {
        let Component::Normal(name) = part else { return None };
        let name = name.to_string_lossy().to_lowercase();
        // `:` — потік NTFS: `C:\Windows::$INDEX_ALLOCATION` відкриває саму теку `Windows`.
        if name.is_empty() || name.ends_with('.') || name.ends_with(' ') || name.contains(['~', ':']) {
            return None;
        }
        out.push('\\');
        out.push_str(&name);
    }
    // Корінь диска: жодного компонента після `C:\`.
    (out.len() > 2).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guard() -> Protected {
        Protected::new(
            Path::new(r"C:\Windows"),
            Path::new(r"C:\Program Files"),
            Path::new(r"C:\Program Files (x86)"),
            Path::new(r"C:\ProgramData"),
            Path::new(r"C:\Users"),
        )
    }

    #[test]
    fn system_paths_are_protected() {
        let g = guard();
        for p in [
            r"C:\",
            r"D:\",
            r"c:\windows",
            r"C:\Windows\System32\x.dll",
            r"C:\Program Files",
            r"C:\Program Files (x86)",
            r"C:\ProgramData",
            r"C:\Users",
            r"C:\Users\Admin",
            r"C:\pagefile.sys",
            r"C:\hiberfil.sys",
            r"C:\$Recycle.Bin",
            r"C:\$Recycle.Bin\S-1-5-21\$R123",
            r"C:\System Volume Information",
            r"\\?\C:\Windows\",
            r"C:\Windows\",
            r"C:\Users\Admin\..\..\Windows",
            r"C:\Users\.\Admin",
            r"C:\Users\Admin\.",
            r"C:\Program Files\.",
            r"C:\ProgramData\.",
            r"C:\\Windows\System32",
            r"C:\Windows.",
            r"C:\Windows ",
            r"C:\PROGRA~1",
            r"C:\Users\Admin\Downloads\.\..\..",
            r"C:\bootmgr",
            r"C:\BOOTNXT",
            r"C:\bootsect.bak",
            r"C:\$WinREAgent",
            r"C:\$WinREAgent\Scratch",
            r"C:\Config.Msi",
            r"C:\$SysReset",
            r"C:\$Windows.~BT",
            r"C:\$Windows.~WS",
            r"C:\Windows::$INDEX_ALLOCATION",
            r"C:\Users\Admin\Downloads\big.iso:Zone.Identifier",
            r"D:\Games::$DATA",
        ] {
            assert!(!g.can_recycle(Path::new(p)), "{p} має бути захищений");
        }
    }

    #[test]
    fn ordinary_paths_are_allowed() {
        let g = guard();
        for p in [
            r"C:\Program Files\Some App",
            r"C:\Users\Admin\Downloads",
            r"C:\Users\Admin\Downloads\big.iso",
            r"D:\Games\old",
            r"C:\Windows.old",
            r"C:\ProgramData\Some App",
            r"D:\Games\bootmgr",
            r"C:\Users\Admin\Downloads\Config.Msi",
        ] {
            assert!(g.can_recycle(Path::new(p)), "{p} має бути дозволений");
        }
    }

    #[test]
    fn relative_paths_are_refused() {
        assert!(!guard().can_recycle(Path::new(r"Downloads\big.iso")));
    }
}
