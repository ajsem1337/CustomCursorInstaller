//! Everything that talks to Windows.

pub mod dialog;
pub mod inf;
pub mod install;
pub mod preview;
pub mod registry;
pub mod settings;

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};

/// NUL-terminated UTF-16 for Win32 calls.
pub fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(Some(0)).collect()
}

/// Text from a UTF-16 buffer, up to the first NUL.
pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// Last-resort error report when the UI cannot be shown.
pub fn show_error(message: &str) {
    let text = wide(message);
    let title = wide("Custom Cursor Installer");
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

/// Makes the native title bar match the app theme. `hwnd` as given by
/// `raw-window-handle`.
pub fn set_dark_title_bar(hwnd: isize, dark: bool) {
    let value: i32 = dark.into();
    unsafe {
        DwmSetWindowAttribute(
            hwnd as _,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&raw const value).cast(),
            size_of::<i32>() as u32,
        );
    }
}
