//! Interprets the registry lines of a cursor `install.inf`.
//!
//! The INF is only read. Its instructions (file copies, registry writes) are
//! never carried out: installing it the classic way would write to
//! `C:\Windows\Cursors`, which needs administrator rights.

use crate::roles::{self, ROLE_COUNT};
use std::path::{Path, PathBuf};

/// One `AddReg`-style line: `root, subkey, value name, flags, value`,
/// with `[Strings]` substitutions already applied.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RegLine {
    pub root: String,
    pub subkey: String,
    pub value_name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfScheme {
    pub name: Option<String>,
    /// File name for each role, as written in the INF.
    pub files: Vec<Option<String>>,
}

fn is_current_user(root: &str) -> bool {
    let root = root.trim();
    root.eq_ignore_ascii_case("HKCU") || root.eq_ignore_ascii_case("HKEY_CURRENT_USER")
}

fn normalize_key(key: &str) -> String {
    key.trim().replace('/', "\\").trim_matches('\\').to_ascii_lowercase()
}

/// The last path component of an INF file reference such as
/// `%10%\Cursors\Foo\normal.ani`.
pub fn file_name_of(entry: &str) -> Option<String> {
    let entry = entry.trim().trim_matches('"').trim();
    let name = entry.rsplit(['\\', '/']).next().unwrap_or("").trim();
    if name.is_empty() || name.contains('%') {
        None
    } else {
        Some(name.to_string())
    }
}

pub fn scheme_from_lines(lines: &[RegLine]) -> Option<InfScheme> {
    let mut list: Option<(&RegLine, Vec<Option<String>>)> = None;
    let mut per_role: Vec<Option<String>> = vec![None; ROLE_COUNT];
    let mut per_role_found = false;
    let mut default_name: Option<String> = None;

    for line in lines.iter().filter(|l| is_current_user(&l.root)) {
        match normalize_key(&line.subkey).as_str() {
            "control panel\\cursors\\schemes" if list.is_none() => {
                // Older packs list 15 roles (no Location and Person Select).
                let files: Vec<Option<String>> = line.value.split(',').take(ROLE_COUNT).map(file_name_of).collect();
                if files.iter().any(Option::is_some) {
                    list = Some((line, files));
                }
            }
            "control panel\\cursors" => {
                if line.value_name.trim().is_empty() {
                    let v = line.value.trim();
                    if !v.is_empty() && !v.contains('%') {
                        default_name = Some(v.to_string());
                    }
                } else if let Some(role) = roles::by_reg_name(&line.value_name)
                    && let Some(file) = file_name_of(&line.value)
                {
                    per_role[role] = Some(file);
                    per_role_found = true;
                }
            }
            _ => {}
        }
    }

    let clean_name = |n: &str| {
        let n = n.trim();
        (!n.is_empty() && !n.contains('%')).then(|| n.to_string())
    };

    if let Some((line, mut files)) = list {
        files.resize(ROLE_COUNT, None);
        let name = clean_name(&line.value_name).or(default_name);
        Some(InfScheme { name, files })
    } else if per_role_found {
        Some(InfScheme {
            name: default_name,
            files: per_role,
        })
    } else {
        None
    }
}

/// Finds `file_name` in `dir`, ignoring case like Windows does.
pub fn find_in_dir(dir: &Path, file_name: &str) -> Option<PathBuf> {
    let exact = dir.join(file_name);
    if exact.is_file() {
        return Some(exact);
    }
    let wanted = file_name.to_lowercase();
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .find(|e| e.file_name().to_string_lossy().to_lowercase() == wanted)
        .map(|e| e.path())
        .filter(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(root: &str, subkey: &str, name: &str, value: &str) -> RegLine {
        RegLine {
            root: root.into(),
            subkey: subkey.into(),
            value_name: name.into(),
            value: value.into(),
        }
    }

    #[test]
    fn reads_scheme_list_in_windows_order() {
        let value = (1..=17)
            .map(|i| format!("%10%\\Cursors\\Pack\\file{i}.ani"))
            .collect::<Vec<_>>()
            .join(",");
        let lines = [
            line("HKCU", "Control Panel\\Cursors\\Schemes", "Pack", &value),
            line("HKLM", "Control Panel\\Cursors\\Schemes", "Ignored", "x.ani"),
        ];
        let scheme = scheme_from_lines(&lines).unwrap();
        assert_eq!(scheme.name.as_deref(), Some("Pack"));
        assert_eq!(scheme.files[0].as_deref(), Some("file1.ani"));
        assert_eq!(scheme.files[16].as_deref(), Some("file17.ani"));
    }

    #[test]
    fn older_fifteen_entry_lists_and_gaps() {
        let mut entries: Vec<String> = (1..=15).map(|i| format!("C:\\c\\f{i}.cur")).collect();
        entries[2] = String::new();
        let lines = [line(
            "hkey_current_user",
            "control panel/cursors/schemes/",
            "Old",
            &entries.join(","),
        )];
        let scheme = scheme_from_lines(&lines).unwrap();
        assert_eq!(scheme.files.len(), 17);
        assert_eq!(scheme.files[2], None);
        assert_eq!(scheme.files[14].as_deref(), Some("f15.cur"));
        assert_eq!(scheme.files[15], None);
        assert_eq!(scheme.files[16], None);
    }

    #[test]
    fn per_role_lines_and_default_value_name() {
        let lines = [
            line("HKCU", "Control Panel\\Cursors", "", "Blue Pack"),
            line(
                "HKCU",
                "Control Panel\\Cursors",
                "IBeam",
                "%10%\\Cursors\\Blue\\beam.cur",
            ),
            line(
                "HKCU",
                "Control Panel\\Cursors",
                "hand",
                "%10%\\Cursors\\Blue\\link.ani",
            ),
            line("HKCU", "Control Panel\\Cursors", "Scheme Source", "2"),
        ];
        let scheme = scheme_from_lines(&lines).unwrap();
        assert_eq!(scheme.name.as_deref(), Some("Blue Pack"));
        assert_eq!(scheme.files[5].as_deref(), Some("beam.cur"));
        assert_eq!(scheme.files[14].as_deref(), Some("link.ani"));
        assert_eq!(scheme.files.iter().filter(|f| f.is_some()).count(), 2);
    }

    #[test]
    fn unresolved_names_and_unrelated_lines() {
        assert_eq!(file_name_of("%10%\\%CUR_DIR%\\%pointer%"), None);
        assert_eq!(file_name_of(" \"busy.ani\" "), Some("busy.ani".into()));
        let lines = [line("HKCU", "Software\\Other", "Arrow", "x.cur")];
        assert_eq!(scheme_from_lines(&lines), None);
        let lines = [line("HKCU", "Control Panel\\Cursors\\Schemes", "%SCHEME%", "a.cur")];
        assert_eq!(scheme_from_lines(&lines).unwrap().name, None);
    }

    #[test]
    fn find_in_dir_ignores_case() {
        let dir = std::env::temp_dir().join(format!("cci-find-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Normal Select.ANI"), b"x").unwrap();
        let found = find_in_dir(&dir, "normal select.ani").expect("found regardless of case");
        assert!(found.is_file());
        assert_eq!(
            found.file_name().unwrap().to_string_lossy().to_lowercase(),
            "normal select.ani"
        );
        assert_eq!(find_in_dir(&dir, "missing.ani"), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
