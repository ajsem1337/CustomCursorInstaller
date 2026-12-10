//! Thin wrapper over the Win32 registry functions.

use super::wide;
use std::io;
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE, REG_CREATED_NEW_KEY, REG_DWORD, REG_EXPAND_SZ,
    REG_OPTION_NON_VOLATILE, REG_SAM_FLAGS, REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegDeleteValueW,
    RegOpenKeyExW, RegQueryInfoKeyW, RegQueryValueExW, RegSetValueExW,
};

fn check(code: WIN32_ERROR) -> io::Result<()> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code as i32))
    }
}

/// A value exactly as stored: type and raw bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawValue {
    pub kind: u32,
    pub data: Vec<u8>,
}

impl RawValue {
    fn string(kind: u32, s: &str) -> Self {
        let data = wide(s).iter().flat_map(|c| c.to_le_bytes()).collect();
        RawValue { kind, data }
    }
    pub fn sz(s: &str) -> Self {
        Self::string(REG_SZ, s)
    }
    pub fn expand_sz(s: &str) -> Self {
        Self::string(REG_EXPAND_SZ, s)
    }
    pub fn dword(v: u32) -> Self {
        RawValue {
            kind: REG_DWORD,
            data: v.to_le_bytes().to_vec(),
        }
    }
    pub fn as_dword(&self) -> Option<u32> {
        (self.kind == REG_DWORD && self.data.len() == 4).then(|| u32::from_le_bytes(self.data[..4].try_into().unwrap()))
    }
    pub fn as_string(&self) -> Option<String> {
        if self.kind != REG_SZ && self.kind != REG_EXPAND_SZ {
            return None;
        }
        let units: Vec<u16> = self
            .data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_le_bytes(*b))
            .collect();
        Some(super::from_wide(&units))
    }
}

/// The registry hives this app reads or writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Root {
    CurrentUser,
    LocalMachine,
}

impl Root {
    fn hkey(self) -> HKEY {
        match self {
            Root::CurrentUser => HKEY_CURRENT_USER,
            Root::LocalMachine => HKEY_LOCAL_MACHINE,
        }
    }
}

pub struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}

impl Key {
    /// Opens or creates the key. The flag tells whether it was created.
    pub fn create(root: Root, path: &str) -> io::Result<(Key, bool)> {
        let mut key: HKEY = std::ptr::null_mut();
        let mut disposition = 0;
        let path = wide(path);
        check(unsafe {
            RegCreateKeyExW(
                root.hkey(),
                path.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_READ | KEY_WRITE,
                std::ptr::null(),
                &mut key,
                &mut disposition,
            )
        })?;
        Ok((Key(key), disposition == REG_CREATED_NEW_KEY))
    }

    /// `None` when the key does not exist.
    pub fn open(root: Root, path: &str, access: REG_SAM_FLAGS) -> io::Result<Option<Key>> {
        let mut key: HKEY = std::ptr::null_mut();
        let path = wide(path);
        match unsafe { RegOpenKeyExW(root.hkey(), path.as_ptr(), 0, access, &mut key) } {
            ERROR_SUCCESS => Ok(Some(Key(key))),
            ERROR_FILE_NOT_FOUND => Ok(None),
            e => Err(io::Error::from_raw_os_error(e as i32)),
        }
    }

    /// `None` when the value does not exist. `""` is the default value.
    pub fn get(&self, name: &str) -> io::Result<Option<RawValue>> {
        let name = wide(name);
        let mut kind = 0;
        let mut len = 0u32;
        loop {
            let mut data = vec![0u8; len as usize];
            let ptr = if data.is_empty() {
                std::ptr::null_mut()
            } else {
                data.as_mut_ptr()
            };
            let code = unsafe { RegQueryValueExW(self.0, name.as_ptr(), std::ptr::null(), &mut kind, ptr, &mut len) };
            match code {
                ERROR_FILE_NOT_FOUND => return Ok(None),
                ERROR_SUCCESS if !ptr.is_null() || len == 0 => {
                    data.truncate(len as usize);
                    return Ok(Some(RawValue { kind, data }));
                }
                // First call (size query) or the value grew in between: retry.
                ERROR_SUCCESS | windows_sys::Win32::Foundation::ERROR_MORE_DATA => continue,
                e => return Err(io::Error::from_raw_os_error(e as i32)),
            }
        }
    }

    pub fn set(&self, name: &str, value: &RawValue) -> io::Result<()> {
        let name = wide(name);
        check(unsafe {
            RegSetValueExW(
                self.0,
                name.as_ptr(),
                0,
                value.kind,
                value.data.as_ptr(),
                value.data.len() as u32,
            )
        })
    }

    /// Deleting a value that does not exist is not an error.
    pub fn delete(&self, name: &str) -> io::Result<()> {
        let name = wide(name);
        match unsafe { RegDeleteValueW(self.0, name.as_ptr()) } {
            ERROR_SUCCESS | ERROR_FILE_NOT_FOUND => Ok(()),
            e => Err(io::Error::from_raw_os_error(e as i32)),
        }
    }

    /// Restores a value captured earlier with [`Key::get`].
    pub fn restore(&self, name: &str, previous: &Option<RawValue>) -> io::Result<()> {
        match previous {
            Some(v) => self.set(name, v),
            None => self.delete(name),
        }
    }

    fn is_empty(&self) -> io::Result<bool> {
        let (mut subkeys, mut values) = (0u32, 0u32);
        check(unsafe {
            RegQueryInfoKeyW(
                self.0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
                &mut subkeys,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut values,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        })?;
        Ok(subkeys == 0 && values == 0)
    }
}

/// Removes a key only if it has no values and no subkeys.
pub fn delete_key_if_empty(root: Root, path: &str) -> io::Result<()> {
    let empty = match Key::open(root, path, KEY_READ)? {
        Some(key) => key.is_empty()?,
        None => return Ok(()),
    };
    if empty {
        let path = wide(path);
        check(unsafe { RegDeleteKeyW(root.hkey(), path.as_ptr()) })?;
    }
    Ok(())
}
