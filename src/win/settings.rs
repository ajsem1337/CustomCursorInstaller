//! The only app setting: the theme the user picked by hand.

use super::registry::{Key, RawValue, Root};
use windows_sys::Win32::System::Registry::KEY_READ;

const KEY: &str = r"Software\CustomCursorInstaller";
const THEME: &str = "Theme";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    System = 0,
    Light = 1,
    Dark = 2,
}

impl Theme {
    pub fn from_index(i: i32) -> Theme {
        match i {
            1 => Theme::Light,
            2 => Theme::Dark,
            _ => Theme::System,
        }
    }
}

/// Defaults to following the system.
pub fn load_theme() -> Theme {
    let stored = Key::open(Root::CurrentUser, KEY, KEY_READ)
        .ok()
        .flatten()
        .and_then(|k| k.get(THEME).ok().flatten())
        .and_then(|v| v.as_dword());
    Theme::from_index(stored.unwrap_or(0) as i32)
}

pub fn save_theme(theme: Theme) -> std::io::Result<()> {
    let (key, _) = Key::create(Root::CurrentUser, KEY)?;
    key.set(THEME, &RawValue::dword(theme as u32))
}
