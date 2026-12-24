//! Реєстр: читання значень і підключів, запис і видалення (завжди 64-бітне представлення).

use crate::wide;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCopyTreeW, RegCreateKeyExW, RegDeleteKeyExW, RegDeleteTreeW, RegDeleteValueW, RegEnumKeyExW,
    RegEnumValueW, RegGetValueW, RegOpenKeyExW, RegQueryInfoKeyW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_ALL_ACCESS, KEY_QUERY_VALUE, KEY_READ, KEY_SET_VALUE, KEY_WOW64_32KEY,
    KEY_WOW64_64KEY, REG_BINARY, REG_CREATED_NEW_KEY, REG_DWORD, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SZ,
    RRF_NOEXPAND, RRF_RT_ANY, RRF_SUBKEY_WOW6464KEY,
};

/// Код помилки Windows «файл (ключ чи значення) не знайдено».
const ERROR_FILE_NOT_FOUND: u32 = 2;
/// Значення більше за буфер даних.
const ERROR_MORE_DATA: u32 = 234;
/// Право видаляти ключ.
const DELETE: u32 = 0x0001_0000;
/// "Already exists": a move never overwrites what is at the target.
const ERROR_ALREADY_EXISTS: u32 = 183;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hive {
    CurrentUser,
    LocalMachine,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Str(String),
    Dword(u32),
    Binary(Vec<u8>),
    Other,
}

/// Відкритий ключ; закривається сам.
pub struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: ключ відкрито в `open` і закривається рівно один раз.
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

fn root_of(hive: Hive) -> HKEY {
    match hive {
        Hive::CurrentUser => HKEY_CURRENT_USER,
        Hive::LocalMachine => HKEY_LOCAL_MACHINE,
    }
}

/// Записує двійкове значення (64-бітне представлення); ключ створюється, якщо його немає.
/// `Err` — код помилки Windows (5 — немає прав).
pub fn set_binary(hive: Hive, path: &str, name: &str, data: &[u8]) -> Result<(), u32> {
    set_value(hive, path, name, REG_BINARY, data)
}

/// Записує значення будь-якого типу як сирі байти (64-бітне представлення).
pub fn set_value(hive: Hive, path: &str, name: &str, kind: u32, data: &[u8]) -> Result<(), u32> {
    let key = create(hive, path)?;
    let name = wide(name);
    // SAFETY: рядок живий; ключ відкрито в `create` і закривається тут же.
    unsafe {
        let status = RegSetValueExW(key, name.as_ptr(), 0, kind, data.as_ptr(), data.len() as u32);
        RegCloseKey(key);
        if status == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(status)
        }
    }
}

/// Створює ключ разом із проміжними, якщо його немає. `Err` — код помилки Windows (5 — немає прав).
pub fn create_key(hive: Hive, path: &str) -> Result<(), u32> {
    let key = create(hive, path)?;
    // SAFETY: ключ відкрито в `create` і закривається рівно раз.
    unsafe {
        RegCloseKey(key);
    }
    Ok(())
}

/// Відкриває ключ на запис значень, створюючи його, якщо треба; закриває викликач.
fn create(hive: Hive, path: &str) -> Result<HKEY, u32> {
    let path = wide(path);
    let mut key: HKEY = null_mut();
    // SAFETY: рядок живий; ключ пишеться в локальну змінну.
    let status = unsafe {
        RegCreateKeyExW(
            root_of(hive),
            path.as_ptr(),
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE | KEY_WOW64_64KEY,
            null(),
            &mut key,
            null_mut(),
        )
    };
    if status == ERROR_SUCCESS {
        Ok(key)
    } else {
        Err(status)
    }
}

/// Значення як є: (тип, сирі байти). `None` — немає.
pub fn read_raw(hive: Hive, path: &str, name: &str) -> Option<(u32, Vec<u8>)> {
    read_raw_checked(hive, path, name).ok().flatten()
}

pub fn read_raw_checked(hive: Hive, path: &str, name: &str) -> Result<Option<(u32, Vec<u8>)>, u32> {
    let (path, name) = (wide(path), wide(name));
    // RRF_NOEXPAND: REG_EXPAND_SZ лишається нерозкритим і з власним типом (потрібно для точного відкату).
    let flags = RRF_RT_ANY | RRF_NOEXPAND | RRF_SUBKEY_WOW6464KEY;
    // SAFETY: спершу дізнаємось розмір, потім читаємо в буфер саме такого розміру.
    unsafe {
        let (mut kind, mut size) = (0u32, 0u32);
        let status = RegGetValueW(root_of(hive), path.as_ptr(), name.as_ptr(), flags, &mut kind, null_mut(), &mut size);
        if status != ERROR_SUCCESS {
            return if status == ERROR_FILE_NOT_FOUND { Ok(None) } else { Err(status) };
        }
        let mut data = vec![0u8; size as usize];
        let status = RegGetValueW(
            root_of(hive),
            path.as_ptr(),
            name.as_ptr(),
            flags,
            &mut kind,
            data.as_mut_ptr().cast(),
            &mut size,
        );
        if status != ERROR_SUCCESS {
            return Err(status);
        }
        data.truncate(size as usize);
        Ok(Some((kind, data)))
    }
}

fn open_for(hive: Hive, path: &str, access: u32) -> Result<HKEY, u32> {
    let path = wide(path);
    let mut key: HKEY = null_mut();
    // SAFETY: рядок живий; ключ пишеться в локальну змінну й закривається викликачем.
    let status = unsafe { RegOpenKeyExW(root_of(hive), path.as_ptr(), 0, access | KEY_WOW64_64KEY, &mut key) };
    if status == ERROR_SUCCESS {
        Ok(key)
    } else {
        Err(status)
    }
}

/// Видаляє значення. Відсутнє значення чи ключ — не помилка.
pub fn delete_value(hive: Hive, path: &str, name: &str) -> Result<(), u32> {
    let key = match open_for(hive, path, KEY_SET_VALUE) {
        Ok(key) => key,
        Err(ERROR_FILE_NOT_FOUND) => return Ok(()),
        Err(e) => return Err(e),
    };
    let name = wide(name);
    // SAFETY: ключ відкрито вище й закривається тут же.
    let status = unsafe {
        let status = RegDeleteValueW(key, name.as_ptr());
        RegCloseKey(key);
        status
    };
    if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(status)
    }
}

/// Видаляє ключ разом із вмістом. Відсутній ключ — не помилка.
pub fn delete_tree(hive: Hive, path: &str) -> Result<(), u32> {
    let (parent, leaf) = match path.rsplit_once('\\') {
        Some((parent, leaf)) => (parent, leaf),
        None => return Err(87), // ERROR_INVALID_PARAMETER: корінь вулика не видаляємо
    };
    let key = match open_for(hive, parent, KEY_READ | KEY_SET_VALUE | DELETE) {
        Ok(key) => key,
        Err(ERROR_FILE_NOT_FOUND) => return Ok(()),
        Err(e) => return Err(e),
    };
    let leaf = wide(leaf);
    // SAFETY: ключ відкрито вище й закривається тут же.
    let status = unsafe {
        let mut status = RegDeleteTreeW(key, leaf.as_ptr());
        if status == ERROR_SUCCESS {
            // RegDeleteTree прибирає вміст; порожній ключ — окремо.
            let s = RegDeleteKeyExW(key, leaf.as_ptr(), KEY_WOW64_64KEY, 0);
            if s != ERROR_FILE_NOT_FOUND {
                status = s;
            }
        }
        RegCloseKey(key);
        status
    };
    if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(status)
    }
}

/// Видаляє ключ без підключів (значення зникають разом із ним); ключ із підключами
/// лишається, і це помилка. Відсутній ключ — не помилка.
pub fn delete_key(hive: Hive, path: &str) -> Result<(), u32> {
    let Some((parent, leaf)) = path.rsplit_once('\\') else {
        return Err(87); // ERROR_INVALID_PARAMETER: корінь вулика не видаляємо
    };
    let key = match open_for(hive, parent, KEY_READ) {
        Ok(key) => key,
        Err(ERROR_FILE_NOT_FOUND) => return Ok(()),
        Err(e) => return Err(e),
    };
    let leaf = wide(leaf);
    // SAFETY: ключ відкрито вище й закривається тут же.
    let status = unsafe {
        let status = RegDeleteKeyExW(key, leaf.as_ptr(), KEY_WOW64_64KEY, 0);
        RegCloseKey(key);
        status
    };
    if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(status)
    }
}

fn view_flag(view32: bool) -> u32 {
    if view32 {
        KEY_WOW64_32KEY
    } else {
        KEY_WOW64_64KEY
    }
}

/// Opens a key with `access` in one registry view; it closes itself.
fn open_view(hive: Hive, path: &str, access: u32, view32: bool) -> Result<Key, u32> {
    let path = wide(path);
    let mut key: HKEY = null_mut();
    // SAFETY: the string is live; the key is written into a local and owned by `Key`.
    let status = unsafe { RegOpenKeyExW(root_of(hive), path.as_ptr(), 0, access | view_flag(view32), &mut key) };
    if status == ERROR_SUCCESS {
        Ok(Key(key))
    } else {
        Err(status)
    }
}

/// Opens a key with `access` in one registry view, creating it (and the keys above) when missing.
fn create_view(hive: Hive, path: &str, access: u32, view32: bool) -> Result<(Key, bool), u32> {
    let mut disposition = 0;
    let path = wide(path);
    let mut key: HKEY = null_mut();
    // SAFETY: the string is live; the key is written into a local and owned by `Key`.
    let status = unsafe {
        RegCreateKeyExW(
            root_of(hive),
            path.as_ptr(),
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            access | view_flag(view32),
            null(),
            &mut key,
            &mut disposition,
        )
    };
    if status == ERROR_SUCCESS {
        Ok((Key(key), disposition == REG_CREATED_NEW_KEY))
    } else {
        Err(status)
    }
}

fn query(key: &Key, name: &[u16]) -> Result<(u32, Vec<u8>), u32> {
    let (mut kind, mut len) = (0u32, 0u32);
    // SAFETY: the key is open; the first call only asks the size, the second fills a buffer of it.
    unsafe {
        let status = RegQueryValueExW(key.0, name.as_ptr(), null(), &mut kind, null_mut(), &mut len);
        if status != ERROR_SUCCESS {
            return Err(status);
        }
        let mut data = vec![0u8; len as usize];
        let status = RegQueryValueExW(key.0, name.as_ptr(), null(), &mut kind, data.as_mut_ptr(), &mut len);
        if status != ERROR_SUCCESS {
            return Err(status);
        }
        data.truncate(len as usize);
        Ok((kind, data))
    }
}

/// Moves the value `name` of the key `from` to the key `to` (created when missing), in one
/// registry view: how Autoruns turns a value off (into `…\AutorunsDisabled`) and back on. A value
/// of that name already at `to` is never overwritten: `Err(183)`.
pub fn move_value(hive: Hive, from: &str, to: &str, name: &str, view32: bool) -> Result<(), u32> {
    let name = wide(name);
    let source = open_view(hive, from, KEY_QUERY_VALUE | KEY_SET_VALUE, view32)?;
    let (kind, data) = query(&source, &name)?;
    let (target, _) = create_view(hive, to, KEY_QUERY_VALUE | KEY_SET_VALUE, view32)?;
    if query(&target, &name).is_ok() {
        return Err(ERROR_ALREADY_EXISTS);
    }
    // SAFETY: both keys are open with the rights used; the buffers are live and sized.
    unsafe {
        let status = RegSetValueExW(target.0, name.as_ptr(), 0, kind, data.as_ptr(), data.len() as u32);
        if status != ERROR_SUCCESS {
            return Err(status);
        }
        let status = RegDeleteValueW(source.0, name.as_ptr());
        if status != ERROR_SUCCESS {
            // The copy goes, so the value is not in both places.
            RegDeleteValueW(target.0, name.as_ptr());
            return Err(status);
        }
    }
    Ok(())
}

fn set_dword_view(hive: Hive, path: &str, name: &str, value: u32, view32: bool) -> Result<(), u32> {
    let (key, _) = create_view(hive, path, KEY_SET_VALUE, view32)?;
    let (name, data) = (wide(name), value.to_le_bytes());
    // SAFETY: the key is open with the right used; the buffers are live and sized.
    match unsafe { RegSetValueExW(key.0, name.as_ptr(), 0, REG_DWORD, data.as_ptr(), data.len() as u32) } {
        ERROR_SUCCESS => Ok(()),
        status => Err(status),
    }
}

/// Deletes the value `name` of `path` in one registry view.
pub(crate) fn delete_value_view(hive: Hive, path: &str, name: &str, view32: bool) -> Result<(), u32> {
    let key = open_view(hive, path, KEY_SET_VALUE, view32)?;
    let name = wide(name);
    // SAFETY: the key is open with the right used; the string is live.
    match unsafe { RegDeleteValueW(key.0, name.as_ptr()) } {
        ERROR_SUCCESS => Ok(()),
        status => Err(status),
    }
}

/// Moves the subkey `name` of `from`, with everything in it, under `to` (created when missing), in
/// one registry view. A key of that name already under `to` is never overwritten: `Err(183)`.
/// On a failed delete, discard the copy only if the original tree still has the same size.
pub fn move_key(hive: Hive, from: &str, to: &str, name: &str, view32: bool) -> Result<(), u32> {
    move_key_with(hive, from, to, name, view32, || delete_tree_view(hive, from, name, view32))
}

/// [`move_key`] that shows when it stopped half-way: the value `mark` of `to` is there from the
/// moment the copy is whole until the original is gone. After a failure or a crash it says that
/// what is left at `from` is a part of the copy, not a newer version of it.
pub(crate) fn move_key_marked(
    hive: Hive,
    from: &str,
    to: &str,
    name: &str,
    view32: bool,
    mark: &str,
) -> Result<(), u32> {
    move_key_marked_with(hive, from, to, name, view32, mark, || delete_tree_view(hive, from, name, view32))
}

fn move_key_marked_with(
    hive: Hive,
    from: &str,
    to: &str,
    name: &str,
    view32: bool,
    mark: &str,
    delete: impl FnOnce() -> Result<(), u32>,
) -> Result<(), u32> {
    let moved = move_key_with(hive, from, to, name, view32, || {
        set_dword_view(hive, to, mark, 1, view32)?;
        delete()
    });
    // After a failed delete the copy stays only when a part of the original is gone.
    if moved.is_ok() || open(hive, &format!(r"{to}\{name}"), view32).is_none() {
        let _ = delete_value_view(hive, to, mark, view32);
    }
    moved
}

fn create_destination(hive: Hive, path: &str, view32: bool) -> Result<Key, u32> {
    let (key, created) = create_view(hive, path, KEY_ALL_ACCESS, view32)?;
    if created {
        Ok(key)
    } else {
        Err(ERROR_ALREADY_EXISTS)
    }
}

fn move_key_with(
    hive: Hive,
    from: &str,
    to: &str,
    name: &str,
    view32: bool,
    delete: impl FnOnce() -> Result<(), u32>,
) -> Result<(), u32> {
    // Removable: the key itself with delete rights (a key of TrustedInstaller refuses here).
    drop(open_view(hive, &format!(r"{from}\{name}"), KEY_READ | KEY_SET_VALUE | DELETE, view32)?);
    let source_path = format!(r"{from}\{name}");
    let source = open_view(hive, &source_path, KEY_READ, view32)?;
    let target_path = format!(r"{to}\{name}");
    let before = tree_size(hive, &source_path, view32)?;
    let target = create_destination(hive, &target_path, view32)?;
    // SAFETY: both keys are open with the rights `RegCopyTreeW` needs.
    let copied = unsafe { RegCopyTreeW(source.0, null(), target.0) };
    drop((source, target));
    if copied != ERROR_SUCCESS {
        let _ = delete_tree_view(hive, to, name, view32);
        return Err(copied);
    }
    delete().inspect_err(|_| {
        if tree_size(hive, &source_path, view32) == Ok(before) {
            let _ = delete_tree_view(hive, to, name, view32);
        }
    })
}

/// Names of the subkeys, all of them or an error.
fn all_subkeys(key: &Key) -> Result<Vec<String>, u32> {
    let (count, _) = key.counts()?;
    let names = key.subkeys();
    if names.len() == count as usize {
        Ok(names)
    } else {
        Err(windows_sys::Win32::Foundation::ERROR_RETRY)
    }
}

/// Everything in the key `path` is in the key `copy` too: every value with its type and data, and
/// so in every subkey. No `copy` — `false`. What cannot be read whole is an error, not an answer.
pub(crate) fn tree_within(hive: Hive, path: &str, copy: &str, view32: bool) -> Result<bool, u32> {
    let key = open_view(hive, path, KEY_READ, view32)?;
    let kept = match open_view(hive, copy, KEY_READ, view32) {
        Ok(kept) => kept.raw_values()?,
        Err(ERROR_FILE_NOT_FOUND) => return Ok(false),
        Err(code) => return Err(code),
    };
    if !key.raw_values()?.iter().all(|value| kept.contains(value)) {
        return Ok(false);
    }
    for child in all_subkeys(&key)? {
        if !tree_within(hive, &format!(r"{path}\{child}"), &format!(r"{copy}\{child}"), view32)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Count every subkey and value. An incomplete enumeration cannot prove the tree is intact.
fn tree_size(hive: Hive, path: &str, view32: bool) -> Result<u64, u32> {
    let key = open_view(hive, path, KEY_READ, view32)?;
    let (subkeys, values) = key.counts()?;
    let children = all_subkeys(&key)?;
    let mut size = u64::from(subkeys) + u64::from(values);
    for child in children {
        size += tree_size(hive, &format!(r"{path}\{child}"), view32)?;
    }
    Ok(size)
}

pub(crate) fn delete_tree_view(hive: Hive, parent: &str, leaf: &str, view32: bool) -> Result<(), u32> {
    let key = open_view(hive, parent, KEY_READ | KEY_SET_VALUE | DELETE, view32)?;
    let leaf = wide(leaf);
    // SAFETY: the key is open with delete rights; the string is live.
    unsafe {
        let status = RegDeleteTreeW(key.0, leaf.as_ptr());
        if status != ERROR_SUCCESS {
            return Err(status);
        }
        match RegDeleteKeyExW(key.0, leaf.as_ptr(), view_flag(view32), 0) {
            ERROR_SUCCESS | ERROR_FILE_NOT_FOUND => Ok(()),
            status => Err(status),
        }
    }
}

pub fn key_exists(hive: Hive, path: &str) -> bool {
    open(hive, path, false).is_some()
}

/// Відкриває ключ для читання. `view32` — 32-бітне представлення (WOW6432Node).
pub fn open(hive: Hive, path: &str, view32: bool) -> Option<Key> {
    let root = root_of(hive);
    let path = wide(path);
    let view = if view32 { KEY_WOW64_32KEY } else { KEY_WOW64_64KEY };
    let mut key: HKEY = null_mut();
    // SAFETY: шлях — живий рядок із нулем; ключ пишеться у локальну змінну.
    let status = unsafe { RegOpenKeyExW(root, path.as_ptr(), 0, KEY_READ | view, &mut key) };
    (status == ERROR_SUCCESS).then(|| Key(key))
}

pub(crate) fn utf16_string(data: &[u8]) -> String {
    let units: Vec<u16> = data.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let len = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..len])
}

impl Key {
    /// Усі значення ключа: (ім'я, значення).
    pub fn values(&self) -> Vec<(String, Value)> {
        // Для показу назва з пошкодженим UTF-16 читається приблизно: одна така не ховає решти ключа.
        decode_values(self.enum_values(|name| Ok(String::from_utf16_lossy(name))).unwrap_or_default())
    }

    /// Лише кінець переліку означає, що прочитали весь ключ. Пошкоджена назва — помилка: копія з
    /// приблизною назвою не відновила б значення.
    pub(crate) fn raw_values(&self) -> Result<Vec<RawValue>, u32> {
        self.enum_values(|name| {
            String::from_utf16(name).map_err(|_| windows_sys::Win32::Foundation::ERROR_INVALID_DATA)
        })
    }

    fn enum_values(&self, read_name: impl Fn(&[u16]) -> Result<String, u32>) -> Result<Vec<RawValue>, u32> {
        let mut out = Vec::new();
        let mut name = vec![0u16; 16_384];
        let mut data = vec![0u8; 64 * 1024];
        loop {
            let mut name_len = name.len() as u32;
            let mut data_len = data.len() as u32;
            let mut kind = 0u32;
            // SAFETY: буфери живі, їхні розміри передано точно.
            let status = unsafe {
                RegEnumValueW(
                    self.0,
                    out.len() as u32,
                    name.as_mut_ptr(),
                    &mut name_len,
                    null(),
                    &mut kind,
                    data.as_mut_ptr(),
                    &mut data_len,
                )
            };
            match status {
                ERROR_MORE_DATA if data_len as usize > data.len() => data.resize(data_len as usize, 0),
                windows_sys::Win32::Foundation::ERROR_NO_MORE_ITEMS => return Ok(out),
                ERROR_SUCCESS => {
                    let name = read_name(&name[..name_len as usize])?;
                    out.push((name, kind, data[..data_len as usize].to_vec()));
                }
                code => return Err(code),
            }
        }
    }
}

pub(crate) type RawValue = (String, u32, Vec<u8>);

pub(crate) fn empty_key(hive: Hive, path: &str) -> Result<bool, u32> {
    match open_view(hive, path, KEY_READ, false) {
        Ok(key) => Ok(key.counts()? == (0, 0)),
        Err(ERROR_FILE_NOT_FOUND) => Ok(false),
        Err(code) => Err(code),
    }
}

pub(crate) fn read_values(hive: Hive, path: &str) -> Result<Option<Vec<RawValue>>, u32> {
    match open_view(hive, path, KEY_READ, false) {
        Ok(key) => key.raw_values().map(Some),
        Err(ERROR_FILE_NOT_FOUND) => Ok(None),
        Err(code) => Err(code),
    }
}

pub(crate) fn decode_values(raw: Vec<RawValue>) -> Vec<(String, Value)> {
    raw.into_iter()
        .map(|(name, kind, bytes)| {
            let value = match kind {
                REG_SZ | REG_EXPAND_SZ => Value::Str(utf16_string(&bytes)),
                REG_DWORD if bytes.len() >= 4 => {
                    Value::Dword(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
                }
                REG_BINARY => Value::Binary(bytes),
                _ => Value::Other,
            };
            (name, value)
        })
        .collect()
}

impl Key {
    /// Одне значення за ім'ям, без переліку всього ключа.
    fn value(&self, name: &str) -> Option<Value> {
        let (kind, data) = query(self, &wide(name)).ok()?;
        decode_values(vec![(String::new(), kind, data)]).pop().map(|(_, value)| value)
    }

    pub fn string(&self, name: &str) -> Option<String> {
        match self.value(name)? {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn dword(&self, name: &str) -> Option<u32> {
        match self.value(name)? {
            Value::Dword(d) => Some(d),
            _ => None,
        }
    }

    /// Ні значень, ні підключів.
    pub fn is_empty(&self) -> bool {
        self.counts() == Ok((0, 0))
    }

    fn counts(&self) -> Result<(u32, u32), u32> {
        let (mut subkeys, mut values) = (0u32, 0u32);
        // SAFETY: ключ відкритий; непотрібні поля — нульові вказівники, як дозволяє API.
        let status = unsafe {
            RegQueryInfoKeyW(
                self.0,
                null_mut(),
                null_mut(),
                null(),
                &mut subkeys,
                null_mut(),
                null_mut(),
                &mut values,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        if status == ERROR_SUCCESS {
            Ok((subkeys, values))
        } else {
            Err(status)
        }
    }

    /// Імена підключів.
    pub fn subkeys(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut name = vec![0u16; 256];
        for index in 0.. {
            let mut len = name.len() as u32;
            // SAFETY: буфер живий, розмір передано точно.
            let status = unsafe {
                RegEnumKeyExW(self.0, index, name.as_mut_ptr(), &mut len, null(), null_mut(), null_mut(), null_mut())
            };
            if status != ERROR_SUCCESS {
                break;
            }
            out.push(String::from_utf16_lossy(&name[..len as usize]));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_value_every_windows_has() {
        let key = open(Hive::LocalMachine, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", false).expect("є завжди");
        assert!(key.string("CurrentBuild").is_some_and(|b| b.parse::<u32>().is_ok()));
    }

    #[test]
    fn a_broken_value_name_does_not_hide_the_other_values() {
        let path = format!(r"Software\Opti\test-name-{}", std::process::id());
        set_binary(Hive::CurrentUser, &path, "good", &[1]).expect("запис");
        let key = create(Hive::CurrentUser, &path).expect("ключ");
        let broken = [0xD800u16, 0];
        // SAFETY: назва закінчується нулем, дані живі; ключ закривається тут же.
        let written = unsafe {
            let status = RegSetValueExW(key, broken.as_ptr(), 0, REG_BINARY, [2u8].as_ptr(), 1);
            RegCloseKey(key);
            status
        };
        let key = open(Hive::CurrentUser, &path, false).expect("ключ є");
        let (shown, strict) = (key.values(), key.raw_values());
        drop(key);
        delete_tree(Hive::CurrentUser, &path).expect("прибирання");
        assert_eq!(written, ERROR_SUCCESS);
        assert_eq!(shown.len(), 2);
        assert!(shown.iter().any(|(name, _)| name == "good"));
        assert!(strict.is_err(), "копія для відкату лишається суворою");
    }

    #[test]
    fn binary_values_are_written_and_read_back() {
        let path = format!(r"Software\Opti\test-{}", std::process::id());
        set_binary(Hive::CurrentUser, &path, "state", &[3, 0, 0, 0, 9]).expect("запис у HKCU");
        let key = open(Hive::CurrentUser, &path, false).expect("ключ створено");
        assert_eq!(key.values(), vec![("state".to_string(), Value::Binary(vec![3, 0, 0, 0, 9]))]);
        drop(key);
        // прибираємо за собою
        let _ = std::process::Command::new("reg").args(["delete", &format!(r"HKCU\{path}"), "/f"]).output();
    }

    #[test]
    fn raw_values_round_trip_and_trees_are_deleted() {
        let path = format!(r"Software\Opti\test-raw-{}", std::process::id());
        let dword = 7u32.to_le_bytes();
        set_value(Hive::CurrentUser, &format!(r"{path}\inner"), "n", REG_DWORD, &dword).expect("запис");
        assert_eq!(read_raw(Hive::CurrentUser, &format!(r"{path}\inner"), "n"), Some((REG_DWORD, dword.to_vec())));
        delete_value(Hive::CurrentUser, &format!(r"{path}\inner"), "n").expect("видалення значення");
        delete_value(Hive::CurrentUser, &format!(r"{path}\inner"), "n").expect("повторне — не помилка");
        assert_eq!(read_raw(Hive::CurrentUser, &format!(r"{path}\inner"), "n"), None);
        delete_tree(Hive::CurrentUser, &path).expect("видалення дерева");
        assert!(!key_exists(Hive::CurrentUser, &path));
        delete_tree(Hive::CurrentUser, &path).expect("повторне — не помилка");
    }

    #[test]
    fn one_value_is_read_by_name_with_its_type_checked() {
        let path = format!(r"Software\Opti\test-one-{}", std::process::id());
        let utf16 = |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
        set_value(Hive::CurrentUser, &path, "Dw", REG_DWORD, &7u32.to_le_bytes()).expect("запис");
        set_value(Hive::CurrentUser, &path, "Short", REG_DWORD, &[1, 2]).expect("запис");
        set_value(Hive::CurrentUser, &path, "Text", REG_SZ, &utf16("plain\0")).expect("запис");
        set_value(Hive::CurrentUser, &path, "Env", REG_EXPAND_SZ, &utf16("%TEMP%\\x\0")).expect("запис");
        set_binary(Hive::CurrentUser, &path, "Bin", &[1]).expect("запис");
        let key = open(Hive::CurrentUser, &path, false).expect("ключ є");
        let got = (
            key.dword("dw"),
            key.string("TEXT"),
            key.string("env"),
            key.dword("Text"),
            key.string("Dw"),
            key.dword("Short"),
            key.string("Bin"),
            key.string("Missing"),
        );
        drop(key);
        delete_tree(Hive::CurrentUser, &path).expect("прибирання");
        let expected = (Some(7), Some("plain".into()), Some("%TEMP%\\x".into()), None, None, None, None, None);
        assert_eq!(got, expected);
    }

    #[test]
    fn expand_strings_are_read_unexpanded_with_their_type() {
        let path = format!(r"Software\Opti\test-expand-{}", std::process::id());
        let data: Vec<u8> = "%TEMP%\\x\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
        set_value(Hive::CurrentUser, &path, "e", REG_EXPAND_SZ, &data).expect("запис");
        let got = read_raw(Hive::CurrentUser, &path, "e");
        delete_tree(Hive::CurrentUser, &path).expect("прибирання");
        assert_eq!(got, Some((REG_EXPAND_SZ, data)));
    }

    #[test]
    fn move_refuses_a_destination_created_after_the_check() {
        let hive = Hive::CurrentUser;
        let path = format!(r"Software\Opti\test-dest-{}", std::process::id());
        set_binary(hive, &path, "other", &[9]).expect("запис");
        let error = create_destination(hive, &path, false).err();
        let value = read_raw(hive, &path, "other");
        delete_tree(hive, &path).expect("прибирання");
        assert_eq!(error, Some(ERROR_ALREADY_EXISTS));
        assert_eq!(value, Some((REG_BINARY, vec![9])));
    }

    #[test]
    fn failed_move_keeps_the_copy_only_after_partial_deletion() {
        let hive = Hive::CurrentUser;
        let base = format!(r"Software\Opti\test-move-{}", std::process::id());
        let from = format!(r"{base}\from");
        let to = format!(r"{base}\to");
        let deep = format!(r"{from}\key\a\b");
        set_binary(hive, &deep, "n", &[7]).expect("запис");
        assert_eq!(move_key_with(hive, &from, &to, "key", false, || Err(5)), Err(5));
        let leftover = key_exists(hive, &format!(r"{to}\key"));
        let retry = move_key_with(hive, &from, &to, "key", false, || {
            delete_value(hive, &deep, "n")?;
            Err(5)
        });
        let copy = read_raw(hive, &format!(r"{to}\key\a\b"), "n");
        delete_tree(hive, &base).expect("прибирання");
        assert!(!leftover);
        assert_eq!(retry, Err(5));
        assert_eq!(copy, Some((REG_BINARY, vec![7])));
    }

    #[test]
    fn a_marked_move_leaves_its_mark_only_when_the_original_is_partly_gone() {
        let hive = Hive::CurrentUser;
        let base = format!(r"Software\Opti\test-mark-{}", std::process::id());
        let (from, to) = (format!(r"{base}\from"), format!(r"{base}\to"));
        let deep = format!(r"{from}\key\a");
        let marked = || read_raw(hive, &to, "mark").is_some();
        set_binary(hive, &deep, "n", &[7]).expect("запис");
        let move_with = |delete: &dyn Fn() -> Result<(), u32>| {
            move_key_marked_with(hive, &from, &to, "key", false, "mark", || {
                assert!(marked(), "позначка є ще до видалення");
                assert!(read_raw(hive, &format!(r"{to}\key\a"), "n").is_some(), "копія вже ціла");
                delete()
            })
        };
        let untouched = (move_with(&|| Err(5)), marked());
        let partly = (move_with(&|| delete_value(hive, &deep, "n").and(Err(5))), marked());
        delete_tree(hive, &format!(r"{to}\key")).expect("копія");
        let whole = (move_key_marked(hive, &from, &to, "key", false, "mark"), marked());
        delete_tree(hive, &base).expect("прибирання");
        assert_eq!((untouched, partly, whole), ((Err(5), false), (Err(5), true), (Ok(()), false)));
    }

    #[test]
    fn a_tree_is_within_its_copy_only_with_every_value_and_subkey() {
        let hive = Hive::CurrentUser;
        let base = format!(r"Software\Opti\test-within-{}", std::process::id());
        let (part, full) = (format!(r"{base}\part"), format!(r"{base}\full"));
        let within = |path: &str, copy: &str| tree_within(hive, path, copy, false);
        set_binary(hive, &format!(r"{full}\a\b"), "n", &[7]).expect("запис");
        set_binary(hive, &full, "extra", &[1]).expect("запис");
        set_binary(hive, &format!(r"{part}\a\b"), "n", &[7]).expect("запис");
        let smaller = (within(&part, &full), within(&full, &part), within(&part, &format!(r"{base}\none")));
        set_binary(hive, &format!(r"{part}\a\b"), "n", &[8]).expect("запис");
        let other_data = within(&part, &full);
        set_value(hive, &format!(r"{part}\a\b"), "n", REG_SZ, &[7]).expect("запис");
        let other_type = within(&part, &full);
        set_binary(hive, &format!(r"{part}\a\b"), "n", &[7]).expect("запис");
        create_key(hive, &format!(r"{part}\a\new")).expect("ключ");
        let new_subkey = within(&part, &full);
        delete_tree(hive, &base).expect("прибирання");
        assert_eq!(smaller, (Ok(true), Ok(false), Ok(false)));
        assert_eq!((other_data, other_type, new_subkey), (Ok(false), Ok(false), Ok(false)));
    }

    #[test]
    fn a_tree_that_cannot_be_read_whole_is_not_compared() {
        let hive = Hive::CurrentUser;
        let base = format!(r"Software\Opti\test-unread-{}", std::process::id());
        let (part, full) = (format!(r"{base}\part"), format!(r"{base}\full"));
        create_key(hive, &full).expect("ключ");
        let key = create(hive, &part).expect("ключ");
        let broken = [0xD800u16, 0];
        // SAFETY: назва закінчується нулем, дані живі; ключ закривається тут же.
        let written = unsafe {
            let status = RegSetValueExW(key, broken.as_ptr(), 0, REG_BINARY, [2u8].as_ptr(), 1);
            RegCloseKey(key);
            status
        };
        let (active, copy) = (tree_within(hive, &part, &full, false), tree_within(hive, &full, &part, false));
        delete_tree(hive, &base).expect("прибирання");
        assert_eq!(written, ERROR_SUCCESS);
        assert!(active.is_err() && copy.is_err());
    }

    #[test]
    fn denied_enumeration_is_not_an_empty_backup() {
        use windows_sys::Win32::System::Registry::KEY_ENUMERATE_SUB_KEYS;
        let key = open_view(Hive::CurrentUser, "Software", KEY_ENUMERATE_SUB_KEYS, false).expect("ключ");
        assert_eq!(key.raw_values(), Err(windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED));
    }

    #[test]
    fn oversized_value_does_not_hide_the_next_ones() {
        let path = format!(r"Software\Opti\test-big-{}", std::process::id());
        set_binary(Hive::CurrentUser, &path, "big", &vec![1u8; 70_000]).expect("запис");
        set_binary(Hive::CurrentUser, &path, "after", &[5]).expect("запис");
        let key = open(Hive::CurrentUser, &path, false).expect("ключ створено");
        let values = key.values();
        let after = values.iter().find(|(n, _)| n == "after").cloned();
        drop(key);
        delete_tree(Hive::CurrentUser, &path).expect("прибирання");
        assert_eq!(after, Some(("after".to_string(), Value::Binary(vec![5]))));
        assert!(values.contains(&("big".into(), Value::Binary(vec![1; 70_000]))));
    }

    #[test]
    fn keys_are_created_checked_for_emptiness_and_deleted_only_when_childless() {
        let path = format!(r"Software\Opti\test-keys-{}", std::process::id());
        let inner = format!(r"{path}\inner");
        create_key(Hive::CurrentUser, &inner).expect("створення з проміжними");
        assert!(open(Hive::CurrentUser, &path, false).is_some_and(|k| !k.is_empty()), "є підключ");
        assert!(delete_key(Hive::CurrentUser, &path).is_err(), "ключ із підключем не видаляється");
        assert!(open(Hive::CurrentUser, &inner, false).is_some_and(|k| k.is_empty()));
        set_binary(Hive::CurrentUser, &inner, "v", &[1]).expect("запис");
        assert!(open(Hive::CurrentUser, &inner, false).is_some_and(|k| !k.is_empty()), "є значення");
        delete_key(Hive::CurrentUser, &inner).expect("ключ зі значенням, без підключів");
        delete_key(Hive::CurrentUser, &inner).expect("повторне — не помилка");
        delete_key(Hive::CurrentUser, &path).expect("тепер без підключів");
        assert!(!key_exists(Hive::CurrentUser, &path));
    }

    #[test]
    fn raw_values_keep_the_type() {
        let path = format!(r"Software\Opti\test-rawvalues-{}", std::process::id());
        set_value(Hive::CurrentUser, &path, "m", REG_EXPAND_SZ, &[b'a', 0, 0, 0]).expect("запис");
        let raw = open(Hive::CurrentUser, &path, false).expect("ключ створено").raw_values().expect("значення");
        delete_tree(Hive::CurrentUser, &path).expect("прибирання");
        assert_eq!(raw, vec![("m".to_string(), REG_EXPAND_SZ, vec![b'a', 0, 0, 0])]);
    }

    #[test]
    fn missing_key_is_none() {
        assert!(open(Hive::CurrentUser, r"Software\Opti\definitely\missing", false).is_none());
    }

    #[test]
    fn utf16_strings_stop_at_the_first_nul() {
        let bytes: Vec<u8> = "ab\0c".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(utf16_string(&bytes), "ab");
    }
}
