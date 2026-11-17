//! Захищені шляхи: що з вкладки «Диск» не можна перемістити в Кошик ні за яких умов.

use std::path::{Component, Path, PathBuf};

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
const ROOT_NAMES: [&str; 8] = [
    "$recycle.bin",
    "system volume information",
    "recovery",
    "boot",
    "pagefile.sys",
    "hiberfil.sys",
    "swapfile.sys",
    "dumpstack.log.tmp",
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

    /// Чи можна перемістити шлях у Кошик (ruling 8). Не абсолютні шляхи й шляхи з `..` — ні.
    pub fn can_recycle(&self, path: &Path) -> bool {
        if path.components().any(|c| matches!(c, Component::ParentDir)) {
            return false;
        }
        let p = normalize(path);
        let b = p.as_bytes();
        // Лише «буква:» і далі `\`: решту (відносні, UNC) не чіпаємо.
        if b.len() < 2 || !b[0].is_ascii_alphabetic() || b[1] != b':' || (b.len() > 2 && b[2] != b'\\') {
            return false;
        }
        if b.len() == 2 {
            return false; // корінь диска
        }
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
        ] {
            assert!(g.can_recycle(Path::new(p)), "{p} має бути дозволений");
        }
    }

    #[test]
    fn relative_paths_are_refused() {
        assert!(!guard().can_recycle(Path::new(r"Downloads\big.iso")));
    }
}
