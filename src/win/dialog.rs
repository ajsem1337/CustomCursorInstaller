//! The Windows file picker.

use super::wide;
use std::path::{Path, PathBuf};
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR,
    OFN_PATHMUSTEXIST, OPENFILENAMEW,
};

/// `filter` pairs: (description, `*.a;*.b`). `None` when the user cancels.
pub fn open_files(
    // Owner window as given by `raw-window-handle`; 0 for none.
    owner: isize,
    title: &str,
    filter: &[(&str, &str)],
    initial_dir: Option<&Path>,
    multiple: bool,
) -> Option<Vec<PathBuf>> {
    let mut filter_w: Vec<u16> = Vec::new();
    for (label, pattern) in filter {
        filter_w.extend(wide(label));
        filter_w.extend(wide(pattern));
    }
    filter_w.push(0);
    let title_w = wide(title);
    let dir_w = initial_dir.map(wide);
    let mut buffer = vec![0u16; 64 * 1024];

    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner as _;
    ofn.lpstrFilter = filter_w.as_ptr();
    ofn.nFilterIndex = 1;
    ofn.lpstrFile = buffer.as_mut_ptr();
    ofn.nMaxFile = buffer.len() as u32;
    ofn.lpstrTitle = title_w.as_ptr();
    ofn.lpstrInitialDir = dir_w.as_ref().map_or(std::ptr::null(), |d| d.as_ptr());
    ofn.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR;
    if multiple {
        ofn.Flags |= OFN_ALLOWMULTISELECT;
    }

    if unsafe { GetOpenFileNameW(&mut ofn) } == 0 {
        return None;
    }
    Some(parse_selection(&buffer))
}

/// One file: its full path. Several: the folder, then each name, NUL-separated.
fn parse_selection(buffer: &[u16]) -> Vec<PathBuf> {
    let parts: Vec<String> = buffer
        .split(|&c| c == 0)
        .take_while(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        .collect();
    match parts.as_slice() {
        [] => Vec::new(),
        [single] => vec![PathBuf::from(single)],
        [dir, names @ ..] => names.iter().map(|n| Path::new(dir).join(n)).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buf(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn parses_single_and_multiple_selections() {
        assert_eq!(
            parse_selection(&buf("C:\\a\\x.inf\0\0")),
            [PathBuf::from("C:\\a\\x.inf")]
        );
        assert_eq!(
            parse_selection(&buf("C:\\a\0x.cur\0y.ani\0\0")),
            [PathBuf::from("C:\\a\\x.cur"), PathBuf::from("C:\\a\\y.ani")]
        );
        assert!(parse_selection(&buf("\0\0")).is_empty());
    }
}
