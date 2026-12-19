//! Спільне для тестів ядра.

use std::path::{Path, PathBuf};

/// Тимчасова тека в `%TEMP%`, яка зникає разом зі значенням, навіть коли тест падає.
pub(crate) struct TempDir(PathBuf);

impl TempDir {
    pub(crate) fn new(prefix: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!("{prefix}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("тимчасова тека");
        TempDir(dir)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

/// Закриває чи відкриває теку для читання. S-1-1-0 — «Усі»: назва групи залежить від мови Windows.
#[cfg(windows)]
pub(crate) fn set_readable(dir: &Path, readable: bool) {
    let args = if readable { ["/remove:d", "*S-1-1-0"] } else { ["/deny", "*S-1-1-0:(RD)"] };
    let done = std::process::Command::new("icacls").arg(dir).args(args).output().expect("icacls");
    assert!(done.status.success());
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
