//! Reads `install.inf` with the Windows INF parser (SetupAPI).
//!
//! SetupAPI handles the encodings and `[Strings]` substitution. Only the
//! read functions are used; nothing from the INF is installed or executed.

use super::{from_wide, wide};
use crate::inf_scheme::RegLine;
use std::io;
use std::path::Path;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    INF_STYLE_OLDNT, INF_STYLE_WIN4, INFCONTEXT, SetupCloseInfFile, SetupEnumInfSectionsW, SetupFindFirstLineW,
    SetupFindNextLine, SetupGetFieldCount, SetupGetStringFieldW, SetupOpenInfFileW,
};
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;

struct Inf(*mut core::ffi::c_void);

impl Drop for Inf {
    fn drop(&mut self) {
        unsafe { SetupCloseInfFile(self.0) };
    }
}

fn field(ctx: &INFCONTEXT, index: u32) -> String {
    let mut needed = 0u32;
    unsafe {
        if SetupGetStringFieldW(ctx, index, std::ptr::null_mut(), 0, &mut needed) == 0 || needed == 0 {
            return String::new();
        }
        let mut buf = vec![0u16; needed as usize];
        if SetupGetStringFieldW(ctx, index, buf.as_mut_ptr(), needed, &mut needed) == 0 {
            return String::new();
        }
        from_wide(&buf)
    }
}

fn section_names(inf: &Inf) -> Vec<String> {
    let mut names = Vec::new();
    for index in 0.. {
        let mut buf = [0u16; 256];
        let mut needed = 0u32;
        if unsafe { SetupEnumInfSectionsW(inf.0, index, buf.as_mut_ptr(), buf.len() as u32, &mut needed) } == 0 {
            break;
        }
        names.push(from_wide(&buf));
    }
    names
}

/// All registry lines (`root, subkey, name, flags, value`) from every section.
pub fn read_reg_lines(path: &Path) -> io::Result<Vec<RegLine>> {
    let path_w = wide(path);
    let mut error_line = 0u32;
    let handle = unsafe {
        SetupOpenInfFileW(
            path_w.as_ptr(),
            std::ptr::null(),
            INF_STYLE_WIN4 | INF_STYLE_OLDNT,
            &mut error_line,
        )
    };
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        let err = io::Error::last_os_error();
        return Err(io::Error::new(
            err.kind(),
            format!("The INF file could not be read: {err}"),
        ));
    }
    let inf = Inf(handle);

    let mut lines = Vec::new();
    for section in section_names(&inf) {
        let section_w = wide(&section);
        let mut ctx: INFCONTEXT = unsafe { std::mem::zeroed() };
        if unsafe { SetupFindFirstLineW(inf.0, section_w.as_ptr(), std::ptr::null(), &mut ctx) } == 0 {
            continue;
        }
        loop {
            if unsafe { SetupGetFieldCount(&ctx) } >= 3 {
                let root = field(&ctx, 1);
                if root.eq_ignore_ascii_case("HKCU") || root.eq_ignore_ascii_case("HKEY_CURRENT_USER") {
                    lines.push(RegLine {
                        root,
                        subkey: field(&ctx, 2),
                        value_name: field(&ctx, 3),
                        value: field(&ctx, 5),
                    });
                }
            }
            let current = ctx;
            if unsafe { SetupFindNextLine(&current, &mut ctx) } == 0 {
                break;
            }
        }
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inf_scheme::scheme_from_lines;

    #[test]
    fn reads_a_typical_cursor_inf() {
        let dir = std::env::temp_dir().join(format!("cci-inf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let inf = dir.join("install.inf");
        let names = [
            "pointer",
            "help",
            "work",
            "busy",
            "cross",
            "text",
            "hand",
            "unavailable",
            "vert",
            "horz",
            "dgn1",
            "dgn2",
            "move",
            "alternate",
            "link",
            "pin",
            "person",
        ];
        let list = names
            .iter()
            .map(|n| format!("%10%\\%CUR_DIR%\\%{n}%"))
            .collect::<Vec<_>>()
            .join(",");
        let strings = names
            .iter()
            .map(|n| format!("{n} = \"{n} file.ani\""))
            .collect::<Vec<_>>()
            .join("\r\n");
        let text = format!(
            "[Version]\r\nsignature=\"$CHICAGO$\"\r\n\r\n[DefaultInstall]\r\nCopyFiles = Scheme.Cur\r\nAddReg = Scheme.Reg, Wreg\r\n\r\n\
             [DestinationDirs]\r\nScheme.Cur = 10,\"%CUR_DIR%\"\r\n\r\n\
             [Scheme.Reg]\r\nHKCU,\"Control Panel\\Cursors\\Schemes\",\"%SCHEME_NAME%\",,\"{list}\"\r\n\r\n\
             [Wreg]\r\nHKCU,\"Control Panel\\Cursors\",,0x00020000,\"%SCHEME_NAME%\"\r\n\
             HKCU,\"Control Panel\\Cursors\",Arrow,0x00020000,\"%10%\\%CUR_DIR%\\%pointer%\"\r\n\r\n\
             [Scheme.Cur]\r\npointer file.ani\r\n\r\n\
             [Strings]\r\nCUR_DIR = \"Cursors\\Test Pack\"\r\nSCHEME_NAME = \"Test Pack\"\r\n{strings}\r\n"
        );
        // ANSI text; SetupAPI also reads UTF-16 with a BOM.
        std::fs::write(&inf, text).unwrap();

        let lines = read_reg_lines(&inf).unwrap();
        let scheme = scheme_from_lines(&lines).expect("scheme lines");
        assert_eq!(scheme.name.as_deref(), Some("Test Pack"));
        assert_eq!(scheme.files[0].as_deref(), Some("pointer file.ani"));
        assert_eq!(scheme.files[16].as_deref(), Some("person file.ani"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_inf_is_an_error() {
        assert!(read_reg_lines(Path::new("C:\\does-not-exist\\install.inf")).is_err());
    }
}
