//! Deleting by handle, for code that runs with administrator rights: a file or an empty folder is
//! deleted only when, at the moment of deletion, it really lies inside the expected folder.
//!
//! A path check alone is not enough. A user may create subfolders in `C:\Windows\Temp` or
//! `C:\NVIDIA` and could swap one for a junction to `System32` between the check and the
//! deletion. So the target is opened first (a link itself, never what it points to), the real
//! path of that very handle is checked, and the deletion is set on the same handle.

use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use windows_sys::Win32::Storage::FileSystem::{
    FileDispositionInfo, FileDispositionInfoEx, GetFinalPathNameByHandleW, SetFileInformationByHandle, DELETE,
    FILE_DISPOSITION_FLAG_DELETE, FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE, FILE_DISPOSITION_INFO,
    FILE_DISPOSITION_INFO_EX, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_NAME_NORMALIZED,
    FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, VOLUME_NAME_DOS,
};

/// Windows error codes for "nothing there".
const ERROR_FILE_NOT_FOUND: i32 = 2;
const ERROR_PATH_NOT_FOUND: i32 = 3;

/// Deletes `target` (a file, or an empty folder) when it really lies inside `root`. A link in
/// place of `target` is deleted itself. `true` — deleted or already gone; `false` — outside
/// `root`, in use, not empty or no access.
pub fn delete_within(root: &Path, target: &Path) -> bool {
    let opened = OpenOptions::new()
        .access_mode(DELETE | FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        // Folders open only with backup semantics; the last path part is never followed.
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(target);
    let file = match opened {
        Ok(file) => file,
        Err(e) if matches!(e.raw_os_error(), Some(ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND)) => return true,
        Err(_) => return false,
    };
    final_path(&file).is_some_and(|real| inside(&real, root)) && mark_deleted(&file)
}

/// Whether `path` lies strictly inside `root`: whole path parts, letter case ignored (ASCII only:
/// a mismatch elsewhere refuses, which is the safe side).
fn inside(path: &str, root: &Path) -> bool {
    let root = root.to_string_lossy();
    let root = root.trim_end_matches('\\');
    !root.is_empty()
        && path.get(..root.len()).is_some_and(|head| head.eq_ignore_ascii_case(root))
        && path.get(root.len()..).is_some_and(|rest| rest.len() > 1 && rest.starts_with('\\'))
}

/// The real path of an open handle, every junction resolved; `\\?\C:\…` → `C:\…`.
fn final_path(file: &File) -> Option<String> {
    let mut buffer = vec![0u16; 512];
    loop {
        // SAFETY: the handle stays open for the call; the buffer and its length match.
        let len = unsafe {
            GetFinalPathNameByHandleW(
                file.as_raw_handle(),
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                FILE_NAME_NORMALIZED | VOLUME_NAME_DOS,
            )
        } as usize;
        if len == 0 {
            return None;
        }
        if len < buffer.len() {
            let text = String::from_utf16(&buffer[..len]).ok()?;
            return Some(match text.strip_prefix(r"\\?\") {
                Some(rest) if !rest.starts_with(r"UNC\") => rest.to_string(),
                _ => text,
            });
        }
        // Too small: `len` is the size needed, terminating zero included.
        buffer.resize(len + 1, 0);
    }
}

/// Marks the open file for deletion; it goes when the handle closes. A read-only file too.
fn mark_deleted(file: &File) -> bool {
    let handle = file.as_raw_handle();
    let extended = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_FLAG_DELETE | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE,
    };
    // SAFETY: the handle is open with `DELETE` access; the structure and its size match.
    let done = unsafe {
        SetFileInformationByHandle(
            handle,
            FileDispositionInfoEx,
            (&extended as *const FILE_DISPOSITION_INFO_EX).cast(),
            size_of::<FILE_DISPOSITION_INFO_EX>() as u32,
        )
    } != 0;
    if done {
        return true;
    }
    // Older Windows or a file system without the extended form: a read-only file then stays.
    let classic = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: as above.
    unsafe {
        SetFileInformationByHandle(
            handle,
            FileDispositionInfo,
            (&classic as *const FILE_DISPOSITION_INFO).cast(),
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        ) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Own temporary folder of a test, removed even when the test fails.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(test: &str) -> Scratch {
            let dir = std::env::temp_dir().join(format!("opti-fsdelete-{test}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("root")).expect("root");
            std::fs::create_dir_all(dir.join("outside")).expect("outside");
            std::fs::write(dir.join(r"outside\secret.txt"), b"keep").expect("secret");
            Scratch(dir)
        }

        fn root(&self) -> PathBuf {
            self.0.join("root")
        }

        fn outside(&self) -> PathBuf {
            self.0.join("outside")
        }

        /// `mklink /J` — a junction a normal user may create.
        fn junction(&self, link: &Path, target: &Path) {
            let status = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .arg(link)
                .arg(target)
                .stdout(std::process::Stdio::null())
                .status()
                .expect("mklink");
            assert!(status.success(), "mklink /J {link:?}");
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn files_and_empty_folders_inside_are_deleted() {
        let s = Scratch::new("inside");
        let file = s.root().join("a.tmp");
        std::fs::write(&file, b"x").expect("file");
        let locked = s.root().join("ro.tmp");
        std::fs::write(&locked, b"x").expect("file");
        let mut perms = std::fs::metadata(&locked).expect("meta").permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&locked, perms).expect("read-only");
        let empty = s.root().join(r"empty\deeper");
        std::fs::create_dir_all(&empty).expect("folders");
        std::fs::write(s.root().join(r"empty\keep.tmp"), b"x").expect("file");

        assert!(delete_within(&s.root(), &file) && !file.exists());
        assert!(delete_within(&s.root(), &locked) && !locked.exists(), "read-only file");
        assert!(delete_within(&s.root(), &empty) && !empty.exists(), "empty folder");
        assert!(!delete_within(&s.root(), &s.root().join("empty")), "a folder with files stays");
        assert!(delete_within(&s.root(), &s.root().join("gone.tmp")), "already gone");
        // The root itself is never "inside" itself.
        assert!(!delete_within(&s.root(), &s.root()) && s.root().is_dir());
    }

    #[test]
    fn nothing_outside_the_root_is_deleted_even_through_a_junction() {
        let s = Scratch::new("junction");
        let secret = s.outside().join("secret.txt");
        // Straight outside.
        assert!(!delete_within(&s.root(), &secret));
        // Through a junction inside the root (as if swapped in after the walk).
        let link = s.root().join("sub");
        s.junction(&link, &s.outside());
        assert!(!delete_within(&s.root(), &link.join("secret.txt")));
        assert!(secret.is_file(), "the file behind the junction stays");
        // The junction itself is inside: it goes, the folder it points to stays.
        assert!(delete_within(&s.root(), &link));
        assert!(!link.exists() && secret.is_file());
        // A root that is itself a junction: nothing behind it counts as inside.
        let linked_root = s.0.join("linked-root");
        s.junction(&linked_root, &s.outside());
        assert!(!delete_within(&linked_root, &linked_root.join("secret.txt")));
        assert!(secret.is_file());
    }

    #[test]
    fn inside_compares_whole_path_parts() {
        let root = Path::new(r"C:\Windows\Temp");
        assert!(inside(r"C:\Windows\Temp\a.tmp", root));
        assert!(inside(r"c:\windows\temp\sub\a.tmp", Path::new(r"C:\Windows\Temp\")));
        assert!(!inside(r"C:\Windows\TempX\a.tmp", root));
        assert!(!inside(r"C:\Windows\Temp", root));
        assert!(!inside(r"C:\Windows\Temp\", root));
        assert!(!inside(r"C:\Windows\System32\a.dll", root));
        assert!(!inside(r"C:\a.tmp", Path::new("")));
    }
}
