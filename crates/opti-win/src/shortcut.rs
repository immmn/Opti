//! Куди веде ярлик Windows (`.lnk`).

use std::path::Path;
use std::ptr::null_mut;
use windows::core::{Interface, PCWSTR};
use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    STGM_READ,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

/// `RPC_E_CHANGED_MODE`: потік уже ініціалізовано іншою моделлю COM; COM придатний, але `CoUninitialize` не наш.
const RPC_E_CHANGED_MODE: i32 = 0x8001_0106_u32 as i32;

/// COM у цьому потоці; `Drop` рве його, лише якщо ініціалізація наша.
struct Com(bool);

impl Com {
    fn new() -> Option<Com> {
        // SAFETY: звичайна ініціалізація COM для поточного потоку.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        (hr.is_ok() || hr.0 == RPC_E_CHANGED_MODE).then(|| Com(hr.is_ok()))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: парний до успішного `CoInitializeEx` у `Com::new`.
            unsafe { CoUninitialize() };
        }
    }
}

fn text_of(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// Where a shortcut leads; `None` for a broken or unreadable one, or one without a file (a URL).
pub fn target(link: &Path) -> Option<String> {
    let _com = Com::new()?;
    let file = crate::wide(&link.to_string_lossy());
    // SAFETY: the calls are on live COM interfaces created here; the buffer size is passed exactly.
    unsafe {
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistFile = shell.cast().ok()?;
        persist.Load(PCWSTR(file.as_ptr()), STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        shell.GetPath(&mut buf, null_mut::<WIN32_FIND_DATAW>(), 0).ok()?;
        Some(text_of(&buf)).filter(|path| !path.is_empty())
    }
}
