//! Deleting by handle: a file or an empty folder is
//! deleted only when, at the moment of deletion, it really lies inside the expected folder.
//!
//! A path check alone is not enough. A user may create subfolders in `C:\Windows\Temp` or
//! `C:\NVIDIA` and could swap one for a junction to `System32` between the check and the
//! deletion. So the target is opened first (a link itself, never what it points to), the real
//! path of that very handle is checked, and the deletion is set on the same handle.

use opti_core::clean::{self, Category, Cleaned, Env};
use std::fs::{File, OpenOptions};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::time::{Duration, SystemTime};
use windows_sys::Win32::Storage::FileSystem::{
    FileDispositionInfo, FileDispositionInfoEx, GetFinalPathNameByHandleW, SetFileInformationByHandle, DELETE,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_DISPOSITION_FLAG_DELETE, FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE,
    FILE_DISPOSITION_INFO, FILE_DISPOSITION_INFO_EX, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_NAME_NORMALIZED, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, VOLUME_NAME_DOS,
};

pub fn clean_category(cat: &Category, env: &Env, now: SystemTime) -> Cleaned {
    clean::clean_with(cat, env, now, |root, file| delete_file(root, file, cat.min_age, now), delete_dir)
}

fn delete_file(root: &Path, target: &Path, min_age: Duration, now: SystemTime) -> Option<u64> {
    let file = open_within(root, target)?;
    let meta = file.metadata().ok()?;
    let touched = opti_core::fsutil::touched(&meta)?;
    if !meta.is_file()
        || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || (!min_age.is_zero() && now.duration_since(touched).ok()? < min_age)
    {
        return None;
    }
    mark_deleted(&file).then_some(meta.len())
}

fn delete_dir(root: &Path, target: &Path) -> bool {
    root != target
        && open_within(root, target).is_some_and(|file| {
            file.metadata().is_ok_and(|m| m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
                && mark_deleted(&file)
        })
}

fn open_within(root: &Path, target: &Path) -> Option<File> {
    let file = OpenOptions::new()
        .access_mode(DELETE | FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        // Folders open only with backup semantics; the last path part is never followed.
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(target)
        .ok()?;
    let real = final_path(&file)?;
    // Навіть усередині кореня не йдемо за підміненою підпапкою.
    let path = target.to_str()?.replace('/', "\\");
    let exact = real.eq_ignore_ascii_case(path.strip_prefix(r"\\?\").unwrap_or(&path));
    (exact && (root == target || inside(&real, root))).then_some(file)
}

/// Whether `path` lies strictly inside `root`: whole path parts, letter case ignored (ASCII only:
/// a mismatch elsewhere refuses, which is the safe side).
fn inside(path: &str, root: &Path) -> bool {
    let root = root.to_string_lossy();
    let root = root.strip_prefix(r"\\?\").unwrap_or(&root).trim_end_matches('\\');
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

    fn delete_within(root: &Path, file: &Path) -> bool {
        delete_file(root, file, Duration::ZERO, SystemTime::now()).is_some()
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
        assert!(delete_dir(&s.root(), &empty) && !empty.exists(), "empty folder");
        assert!(!delete_dir(&s.root(), &s.root().join("empty")), "a folder with files stays");
        assert!(!delete_within(&s.root(), &s.root().join("gone.tmp")), "не рахуємо відсутній файл");
        // The root itself is never "inside" itself.
        assert!(!delete_dir(&s.root(), &s.root()) && s.root().is_dir());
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
        assert!(!delete_within(&s.root(), &link));
        assert!(!delete_dir(&s.root(), &link));
        assert!(link.exists() && secret.is_file());
        // A root that is itself a junction: nothing behind it counts as inside.
        let linked_root = s.0.join("linked-root");
        s.junction(&linked_root, &s.outside());
        assert!(!delete_within(&linked_root, &linked_root.join("secret.txt")));
        assert!(secret.is_file());
    }

    /// TEMP буває записаний не так, як теку названо на диску: коротке ім'я чи інший регістр.
    #[test]
    fn a_temp_folder_spelled_differently_is_still_cleaned() {
        let s = Scratch::new("spelling");
        let mut env = Env::sandbox(&s.root());
        let real = s.root().join("ТЕКА");
        std::fs::create_dir_all(&real).expect("тека");
        std::fs::write(real.join("old"), b"old").expect("файл");
        env.temp = s.root().join("тека");
        let cat = opti_core::clean::category("temp").expect("є");
        let cleaned = clean_category(cat, &env, SystemTime::now() + cat.min_age);
        assert_eq!((cleaned.deleted, cleaned.skipped), (1, 0));
    }

    /// Профіль браузера чи `C:\Users`, перенесені на інший диск з'єднанням, чистяться як звичайні.
    /// Сам кеш-посилання й теки Windows за посиланням — ні, і в категоріях із замком — теж ні.
    #[test]
    fn a_profile_moved_by_a_junction_is_cleaned_but_only_where_it_is_safe() {
        use opti_core::clean::{category, scan};
        let s = Scratch::new("moved");
        let env = Env::sandbox(&s.root());
        let file = |path: PathBuf| {
            std::fs::create_dir_all(path.parent().expect("тека")).expect("тека");
            std::fs::write(&path, b"12345").expect("файл");
            path
        };
        let link = |link: PathBuf, target: PathBuf| {
            std::fs::create_dir_all(link.parent().expect("тека")).expect("тека");
            s.junction(&link, &target);
        };
        let now = SystemTime::now() + Duration::from_secs(90 * 24 * 3600);

        // Chrome `User Data` перенесено; усередині кешу — ще одне посилання, за яке йти не можна.
        let moved = s.outside().join("chrome");
        let cached = file(moved.join(r"Default\Cache\a.bin"));
        let history = file(moved.join(r"Default\History"));
        let foreign = file(s.outside().join(r"foreign\keep.txt"));
        link(moved.join(r"Default\Cache\link"), s.outside().join("foreign"));
        link(env.local.join(r"Google\Chrome\User Data"), moved);
        // Сам кеш — посилання на чужу теку.
        link(env.local.join(r"Microsoft\Edge\User Data\Default\Cache"), s.outside().join("foreign"));
        // Посилання веде в теку Windows.
        let system = file(env.windir.join(r"System32\Default\Cache\sys.dll"));
        link(env.local.join(r"Vivaldi\User Data"), env.windir.join("System32"));
        let browsers = category("browsers").expect("є");
        let found = scan(browsers, &env, now);
        assert_eq!((found.files, found.bytes), (1, 5));
        let cleaned = clean_category(browsers, &env, now);
        assert_eq!((cleaned.deleted, cleaned.freed, cleaned.skipped), (1, 5, 0));
        assert!(!cached.exists());
        for kept in [&history, &foreign, &system] {
            assert!(kept.is_file(), "{kept:?}");
        }

        // Категорії, які чистить помічник із правами, за посиланнями не ходять зовсім.
        let secret = file(s.outside().join(r"logs\CBS\old.log"));
        link(env.windir.join("Logs"), s.outside().join("logs"));
        let logs = category("logs").expect("є");
        assert_eq!(scan(logs, &env, now).files, 0);
        assert_eq!(clean_category(logs, &env, now).deleted, 0);
        assert!(secret.is_file());
    }

    #[test]
    fn single_dump_and_replaced_temp_files() {
        use opti_core::clean::category;
        let s = Scratch::new("replacement");
        let env = Env::sandbox(&s.root());
        std::fs::create_dir_all(&env.windir).expect("тека");
        let dump = env.windir.join("MEMORY.DMP");
        std::fs::write(&dump, b"dump").expect("файл");
        assert_eq!(clean_category(category("sysdumps").expect("є"), &env, SystemTime::now()).freed, 4);
        assert!(!dump.exists());
        let cat = category("temp").expect("є");
        std::fs::create_dir_all(&env.temp).expect("тека");
        let target = env.temp.join("old");
        std::fs::write(&target, b"old").expect("файл");
        let now = SystemTime::now();
        assert_eq!(clean::scan(cat, &env, now + cat.min_age).files, 1);
        std::fs::remove_file(&target).expect("файл");
        std::fs::write(&target, b"new").expect("файл");
        assert!(delete_file(&env.temp, &target, cat.min_age, now).is_none());
        assert_eq!(std::fs::read(&target).expect("файл"), b"new");
        // Розпакований щойно файл має давню дату зміни.
        let file = OpenOptions::new().write(true).open(&target).expect("файл");
        file.set_modified(now - Duration::from_secs(300 * 24 * 3600)).expect("дата");
        drop(file);
        assert!(delete_file(&env.temp, &target, cat.min_age, now).is_none());
        std::fs::remove_file(&target).expect("файл");
        std::fs::create_dir(&target).expect("тека");
        assert!(delete_file(&env.temp, &target, Duration::ZERO, SystemTime::now()).is_none());
        assert!(target.is_dir());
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
