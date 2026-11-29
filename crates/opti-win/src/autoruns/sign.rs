//! Who signed a file: its own Authenticode signature or, for Windows files that have none, the
//! Windows catalog that lists its hash (as Autoruns does). Only the local cache is used for
//! revocation, so a check never waits for the network.

use crate::wide;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Security::Cryptography::Catalog::{
    CryptCATAdminAcquireContext2, CryptCATAdminCalcHashFromFileHandle2, CryptCATAdminEnumCatalogFromHash,
    CryptCATAdminReleaseCatalogContext, CryptCATAdminReleaseContext, CryptCATCatalogInfoFromContext, CATALOG_INFO,
};
use windows_sys::Win32::Security::Cryptography::{
    CertGetNameStringW, BCRYPT_SHA256_ALGORITHM, CERT_NAME_SIMPLE_DISPLAY_TYPE,
};
use windows_sys::Win32::Security::WinTrust::{
    WTHelperGetProvCertFromChain, WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust,
    DRIVER_ACTION_VERIFY, WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_CATALOG_INFO, WINTRUST_DATA, WINTRUST_DATA_0,
    WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_CATALOG, WTD_CHOICE_FILE, WTD_REVOKE_NONE,
    WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};

/// The name of the verified signer, `None` when the file has no valid signature (or is missing).
pub fn signer(path: &str) -> Option<String> {
    let path_w = wide(path);
    embedded(&path_w).or_else(|| catalog(&path_w))
}

/// Opens the file for reading; closes itself.
struct File(HANDLE);

impl Drop for File {
    fn drop(&mut self) {
        // SAFETY: the handle was opened in `File::open` and is closed exactly once.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

impl File {
    fn open(path: &[u16]) -> Option<File> {
        // SAFETY: pointers come from live buffers and zeroed, sized structures; handles are released here.
        unsafe {
            let handle = CreateFileW(
                path.as_ptr(),
                GENERIC_READ,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                null(),
                OPEN_EXISTING,
                0,
                null_mut(),
            );
            (handle != INVALID_HANDLE_VALUE).then_some(File(handle))
        }
    }
}

fn embedded(path: &[u16]) -> Option<String> {
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: path.as_ptr(),
        ..Default::default()
    };
    verify(WTD_CHOICE_FILE, WINTRUST_DATA_0 { pFile: &mut file })
}

fn catalog(path: &[u16]) -> Option<String> {
    // SAFETY: pointers come from live buffers and zeroed, sized structures; handles are released here.
    unsafe {
        // Catalogs of Windows 8 and later hash with SHA-256, older ones (and some drivers) with SHA-1.
        for algorithm in [BCRYPT_SHA256_ALGORITHM, null()] {
            let file = File::open(path)?;
            let mut admin = 0isize;
            if CryptCATAdminAcquireContext2(&mut admin, &DRIVER_ACTION_VERIFY, algorithm, null(), 0) == 0 {
                continue;
            }
            let found = with_admin(admin, &file, path);
            CryptCATAdminReleaseContext(admin, 0);
            if found.is_some() {
                return found;
            }
        }
        None
    }
}

fn with_admin(admin: isize, file: &File, path: &[u16]) -> Option<String> {
    // SAFETY: pointers come from live buffers and zeroed, sized structures; handles are released here.
    unsafe {
        let mut len = 0u32;
        CryptCATAdminCalcHashFromFileHandle2(admin, file.0, &mut len, null_mut(), 0);
        if len == 0 || len > 64 {
            return None;
        }
        let mut hash = vec![0u8; len as usize];
        if CryptCATAdminCalcHashFromFileHandle2(admin, file.0, &mut len, hash.as_mut_ptr(), 0) == 0 {
            return None;
        }
        let context = CryptCATAdminEnumCatalogFromHash(admin, hash.as_ptr(), len, 0, null_mut());
        if context == 0 {
            return None;
        }
        let mut info = CATALOG_INFO { cbStruct: size_of::<CATALOG_INFO>() as u32, ..Default::default() };
        let mut found = None;
        if CryptCATCatalogInfoFromContext(context, &mut info, 0) != 0 {
            let tag = wide(&hash.iter().map(|b| format!("{b:02X}")).collect::<String>());
            let mut member = WINTRUST_CATALOG_INFO {
                cbStruct: size_of::<WINTRUST_CATALOG_INFO>() as u32,
                pcwszCatalogFilePath: info.wszCatalogFile.as_ptr(),
                pcwszMemberTag: tag.as_ptr(),
                pcwszMemberFilePath: path.as_ptr(),
                hMemberFile: file.0,
                pbCalculatedFileHash: hash.as_mut_ptr(),
                cbCalculatedFileHash: len,
                hCatAdmin: admin,
                ..Default::default()
            };
            found = verify(WTD_CHOICE_CATALOG, WINTRUST_DATA_0 { pCatalog: &mut member });
        }
        CryptCATAdminReleaseCatalogContext(admin, context, 0);
        found
    }
}

/// Checks the signature and reads the signer's name; the trust state is always closed. The
/// structure `subject` points to must live until this returns (callers pass locals).
fn verify(choice: u32, subject: WINTRUST_DATA_0) -> Option<String> {
    // SAFETY: pointers come from live buffers and zeroed, sized structures; handles are released here.
    unsafe {
        let mut data = WINTRUST_DATA {
            cbStruct: size_of::<WINTRUST_DATA>() as u32,
            dwUIChoice: WTD_UI_NONE,
            fdwRevocationChecks: WTD_REVOKE_NONE,
            dwUnionChoice: choice,
            Anonymous: subject,
            dwStateAction: WTD_STATEACTION_VERIFY,
            dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
            ..Default::default()
        };
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let status = WinVerifyTrust(null_mut(), &mut action, (&mut data as *mut WINTRUST_DATA).cast());
        let name = if status == 0 { signer_name(data.hWVTStateData) } else { None };
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(null_mut(), &mut action, (&mut data as *mut WINTRUST_DATA).cast());
        name
    }
}

fn signer_name(state: HANDLE) -> Option<String> {
    // SAFETY: pointers come from live buffers and zeroed, sized structures; handles are released here.
    unsafe {
        let provider = WTHelperProvDataFromStateData(state);
        if provider.is_null() {
            return None;
        }
        let signer = WTHelperGetProvSignerFromChain(provider, 0, 0, 0);
        if signer.is_null() {
            return None;
        }
        let cert = WTHelperGetProvCertFromChain(signer, 0);
        if cert.is_null() || (*cert).pCert.is_null() {
            return None;
        }
        let mut name = [0u16; 256];
        let len = CertGetNameStringW((*cert).pCert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, null(), name.as_mut_ptr(), 256);
        let text = String::from_utf16_lossy(&name[..len.saturating_sub(1) as usize]);
        (!text.is_empty()).then_some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn system32(file: &str) -> String {
        format!(r"{}\System32\{file}", std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()))
    }

    #[test]
    fn windows_files_are_signed_by_microsoft_embedded_or_by_catalog() {
        // notepad.exe is catalog-signed on recent Windows, kernel32.dll has its own signature; both
        // must come out as Microsoft either way.
        for file in ["kernel32.dll", "notepad.exe"] {
            let signer = signer(&system32(file)).unwrap_or_default();
            assert!(opti_core::autoruns::is_microsoft(&signer), "{file}: {signer:?}");
        }
    }

    #[test]
    fn missing_and_unsigned_files_have_no_signer() {
        assert_eq!(signer(r"C:\no\such\file.exe"), None);
        let dir = std::env::temp_dir().join(format!("opti-sign-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let file = dir.join("plain.exe");
        std::fs::write(&file, b"MZ not really a program").expect("write");
        assert_eq!(signer(&file.to_string_lossy()), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
