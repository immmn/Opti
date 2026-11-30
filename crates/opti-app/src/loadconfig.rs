//! The exe's load configuration, there for one field: `DependentLoadFlags`. With it Windows takes
//! the DLLs the exe imports from System32 alone, so one planted next to `Opti.exe` (dwmapi.dll and
//! the like) is never loaded. Those load before `main`, where `SetDefaultDllDirectories` comes too
//! late. Windows 10 1607 and newer read the flag.
//!
//! GNU ld has no `/DEPENDENTLOADFLAG`, but it (and lld, for the x86 and ARM64 builds) points the PE
//! header at a symbol with the name below. On x86 the C name gets a leading `_`, which is the name
//! the linkers look for there.

/// `IMAGE_LOAD_CONFIG_DIRECTORY64` (x64, ARM64) or `IMAGE_LOAD_CONFIG_DIRECTORY32` (x86), up to
/// `GuardMemcpyFunctionPointer`: zero in every other field means "not set". On x86 that leaves no
/// SafeSEH table, and without one every handler stays valid.
#[repr(C, align(8))]
struct LoadConfig {
    size: u32,
    before: [u8; BEFORE],
    dependent_load_flags: u16,
    after: [u8; AFTER],
}

#[cfg(target_pointer_width = "64")]
const BEFORE: usize = 74;
#[cfg(target_pointer_width = "64")]
const AFTER: usize = 240;
#[cfg(target_pointer_width = "32")]
const BEFORE: usize = 50;
#[cfg(target_pointer_width = "32")]
const AFTER: usize = 136;

#[used]
#[export_name = "_load_config_used"]
static LOAD_CONFIG: LoadConfig = LoadConfig {
    // The full structure: Windows ignores the flag in a short one (seen on Windows 11: 112 bytes
    // ignored, 148 honoured).
    size: std::mem::size_of::<LoadConfig>() as u32,
    before: [0; BEFORE],
    // LOAD_LIBRARY_SEARCH_SYSTEM32
    dependent_load_flags: 0x800,
    after: [0; AFTER],
};

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::process::Command;

    /// A DLL the exe imports and that Windows does not always take from System32 by itself.
    const PLANTED: &str = "version.dll";

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(name: *const u16) -> isize;
        fn GetModuleFileNameW(module: isize, path: *mut u16, size: u32) -> u32;
    }

    /// The file a loaded DLL came from.
    fn loaded_from(name: &str) -> String {
        let name: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        let mut path = [0u16; 1024];
        // SAFETY: a terminated name, and a buffer given with its own length.
        let length = unsafe {
            let module = GetModuleHandleW(name.as_ptr());
            assert_ne!(module, 0, "the exe must import the DLL");
            GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as u32)
        };
        String::from_utf16_lossy(&path[..length as usize])
    }

    /// Starts this exe from a folder that holds its own copy of an imported DLL (a real one, so
    /// a failure cannot raise an error window) and asks which file Windows loaded.
    #[test]
    fn a_dll_next_to_the_exe_is_not_loaded() {
        const PROBE: &str = "OPTI_DLL_PROBE";
        if std::env::var_os(PROBE).is_some() {
            println!("loaded={}", loaded_from(PLANTED));
            return;
        }
        let system = PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot")).join("System32");
        let exe = std::env::current_exe().expect("exe");
        // Next to the exe: a hard link needs the same drive, and the test exe is large to copy.
        let dir = exe.with_file_name(format!("opti-dll-probe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("folder");
        let probe = dir.join("probe.exe");
        std::fs::hard_link(&exe, &probe).expect("link");
        std::fs::copy(system.join(PLANTED), dir.join(PLANTED)).expect("copy");
        let run = Command::new(&probe)
            .args(["--exact", "loadconfig::tests::a_dll_next_to_the_exe_is_not_loaded", "--nocapture"])
            .env(PROBE, "1")
            .output();
        let _ = std::fs::remove_dir_all(&dir);
        let output = String::from_utf8_lossy(&run.expect("start").stdout).into_owned();
        let loaded = output.lines().find_map(|line| line.split_once("loaded=")).map(|(_, path)| path.trim());
        let wanted = system.join(PLANTED).to_string_lossy().to_lowercase();
        assert_eq!(loaded.map(str::to_lowercase), Some(wanted), "{output}");
    }
}
