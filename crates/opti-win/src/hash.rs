//! SHA-256 через CNG (`BCrypt*`): перевірка завантажених файлів.

use std::io::Read;
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Security::Cryptography::{
    BCryptCreateHash, BCryptDestroyHash, BCryptFinishHash, BCryptHashData, BCRYPT_HASH_HANDLE, BCRYPT_SHA256_ALG_HANDLE,
};

/// Незавершений хеш; дескриптор звільняється в `Drop`.
struct Hasher(BCRYPT_HASH_HANDLE);

impl Hasher {
    fn new() -> Option<Hasher> {
        let mut handle = null_mut();
        // SAFETY: псевдодескриптор алгоритму (Windows 10+) не треба відкривати; пам'ять об'єкта
        // хешу виділяє сама CNG (буфер не передаємо).
        let status = unsafe { BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut handle, null_mut(), 0, null(), 0, 0) };
        (status == 0).then_some(Hasher(handle))
    }

    fn update(&mut self, bytes: &[u8]) -> Option<()> {
        // Довжина в CNG — `u32`: більші дані подаються частинами.
        for chunk in bytes.chunks(u32::MAX as usize) {
            // SAFETY: дескриптор живий, буфер читається лише впродовж виклику.
            let status = unsafe { BCryptHashData(self.0, chunk.as_ptr(), chunk.len() as u32, 0) };
            if status != 0 {
                return None;
            }
        }
        Some(())
    }

    fn finish(self) -> Option<[u8; 32]> {
        let mut digest = [0u8; 32];
        // SAFETY: буфер рівно на розмір SHA-256; дескриптор звільнить `Drop`.
        let status = unsafe { BCryptFinishHash(self.0, digest.as_mut_ptr(), 32, 0) };
        (status == 0).then_some(digest)
    }
}

impl Drop for Hasher {
    fn drop(&mut self) {
        // SAFETY: дескриптор створено в `new` і більше ніде не звільняється.
        unsafe { BCryptDestroyHash(self.0) };
    }
}

/// SHA-256 байтів. Якщо CNG відмовить (на Windows 10+ такого не буває), — нулі: вони не
/// збігаються з жодним справжнім хешем, тож перевірка, що на них спирається, відмовить.
pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    Hasher::new().and_then(|mut hasher| hasher.update(bytes).and_then(|()| hasher.finish())).unwrap_or([0; 32])
}

/// SHA-256 файлу (читається частинами); `None` — файл не прочитано.
pub fn sha256_file(path: &Path) -> Option<[u8; 32]> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = Hasher::new()?;
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        match file.read(&mut buffer).ok()? {
            0 => return hasher.finish(),
            n => hasher.update(&buffer[..n])?,
        }
    }
}

/// Хеш малими шістнадцятковими цифрами, як його друкує `certutil -hashfile`.
pub fn hex(digest: &[u8; 32]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn sha256_of_abc() {
        let dir = std::env::temp_dir().join(format!("opti-hash-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("тимчасова тека");
        let file = dir.join("abc.txt");
        std::fs::write(&file, b"abc").expect("файл");
        let digest = sha256_file(&file);
        // Файл, що читається кількома частинами, — той самий хеш, що й його байти разом.
        let big: Vec<u8> = (0..3_000_017u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&file, &big).expect("великий файл");
        let big_digest = sha256_file(&file);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(digest.map(|d| hex(&d)).as_deref(), Some(ABC));
        assert_eq!(big_digest, Some(sha256(&big)));
        assert_eq!(hex(&sha256(b"abc")), ABC);
        assert_eq!(hex(&sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256_file(&dir.join("немає.txt")), None);
    }
}
