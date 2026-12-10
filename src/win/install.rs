//! Installs a scheme for the current user, all or nothing.
//!
//! Order: validate everything, snapshot the registry, copy files into a
//! staging folder, swap it in, write the registry, ask Windows to reload the
//! cursors. Any failure after the snapshot restores the previous files and
//! registry values.

use super::preview::is_valid_cursor;
use super::registry::{Key, RawValue, Root, delete_key_if_empty};
use crate::names;
use crate::roles::{ROLE_COUNT, ROLES};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use windows_sys::Win32::System::Registry::KEY_READ;
use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_SETCURSORS, SPIF_SENDCHANGE, SystemParametersInfoW};

/// Marks a folder as created by this app; contains the scheme name.
const MARKER: &str = ".customcursorinstaller";
const SYSTEM_SCHEMES: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Control Panel\Cursors\Schemes";

pub struct InstallEnv {
    /// Parent folder of all installed schemes.
    pub base_dir: PathBuf,
    pub root: Root,
    /// `Control Panel\Cursors` in normal use; a test key in tests.
    pub cursors_key: String,
    /// Read to refuse names of built-in schemes.
    pub system_schemes_key: Option<&'static str>,
    /// Makes Windows reload the cursors from the registry.
    pub refresh: fn() -> io::Result<()>,
}

pub fn refresh_cursors() -> io::Result<()> {
    if unsafe { SystemParametersInfoW(SPI_SETCURSORS, 0, std::ptr::null_mut(), SPIF_SENDCHANGE) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

impl InstallEnv {
    /// `%LOCALAPPDATA%\Cursors` and the current user's cursor settings.
    pub fn current_user() -> io::Result<InstallEnv> {
        let local = std::env::var_os("LOCALAPPDATA")
            .filter(|v| !v.is_empty())
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "LOCALAPPDATA is not set."))?;
        Ok(InstallEnv {
            base_dir: PathBuf::from(local).join("Cursors"),
            root: Root::CurrentUser,
            cursors_key: r"Control Panel\Cursors".into(),
            system_schemes_key: Some(SYSTEM_SCHEMES),
            refresh: refresh_cursors,
        })
    }

    fn schemes_key(&self) -> String {
        format!(r"{}\Schemes", self.cursors_key)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameCheck {
    New,
    /// A scheme with this name exists for the user and will be replaced.
    ReplacesExisting,
    /// The name belongs to a scheme that comes with Windows.
    Reserved,
    Invalid(names::NameError),
}

fn value_exists(root: Root, key: &str, name: &str) -> bool {
    matches!(Key::open(root, key, KEY_READ), Ok(Some(k)) if matches!(k.get(name), Ok(Some(_))))
}

pub fn check_name(env: &InstallEnv, raw: &str) -> NameCheck {
    let name = match names::validate(raw) {
        Ok(n) => n,
        Err(e) => return NameCheck::Invalid(e),
    };
    if env
        .system_schemes_key
        .is_some_and(|k| value_exists(Root::LocalMachine, k, &name))
    {
        NameCheck::Reserved
    } else if value_exists(env.root, &env.schemes_key(), &name) {
        NameCheck::ReplacesExisting
    } else {
        NameCheck::New
    }
}

#[derive(Debug)]
pub struct Installed {
    pub name: String,
    pub folder: PathBuf,
}

fn is_ours(folder: &Path, name: &str) -> bool {
    let is_dir = fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir());
    is_dir
        && fs::read_to_string(folder.join(MARKER)).is_ok_and(|owner| owner.trim().to_lowercase() == name.to_lowercase())
}

/// The scheme's own folder from an earlier run, or a free one. Folders made by
/// anything else (or for another scheme) are never touched.
fn choose_folder(base: &Path, name: &str) -> io::Result<PathBuf> {
    let stem = names::folder_name(name);
    for n in 1..=99 {
        let candidate = if n == 1 {
            base.join(&stem)
        } else {
            base.join(format!("{stem} ({n})"))
        };
        match fs::symlink_metadata(&candidate) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(candidate),
            Err(e) => return Err(e),
            Ok(_) if is_ours(&candidate, name) => return Ok(candidate),
            Ok(_) => {}
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "No free folder name for this scheme.",
    ))
}

fn cursor_extension(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "cur" => Some("cur"),
        "ani" => Some("ani"),
        _ => None,
    }
}

fn unique_tag() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!("{}-{nanos}", std::process::id())
}

/// Registry state touched by an installation.
struct Snapshot {
    cursors_existed: bool,
    schemes_existed: bool,
    cursor_values: Vec<(String, Option<RawValue>)>,
    scheme_value: Option<RawValue>,
}

fn cursor_value_names() -> Vec<String> {
    let mut names: Vec<String> = ROLES.iter().map(|r| r.reg_name.to_string()).collect();
    names.push(String::new()); // default value: active scheme name
    names.push("Scheme Source".into());
    names
}

impl Snapshot {
    fn take(env: &InstallEnv, name: &str) -> io::Result<Snapshot> {
        let cursors = Key::open(env.root, &env.cursors_key, KEY_READ)?;
        let mut cursor_values = Vec::new();
        for value in cursor_value_names() {
            let previous = match &cursors {
                Some(k) => k.get(&value)?,
                None => None,
            };
            cursor_values.push((value, previous));
        }
        let schemes = Key::open(env.root, &env.schemes_key(), KEY_READ)?;
        let scheme_value = match &schemes {
            Some(k) => k.get(name)?,
            None => None,
        };
        Ok(Snapshot {
            cursors_existed: cursors.is_some(),
            schemes_existed: schemes.is_some(),
            cursor_values,
            scheme_value,
        })
    }

    /// Puts every value back. Returns the problems it could not fix.
    fn restore(&self, env: &InstallEnv, name: &str) -> Vec<String> {
        let mut problems = Vec::new();
        match Key::create(env.root, &env.schemes_key()) {
            Ok((k, _)) => {
                if let Err(e) = k.restore(name, &self.scheme_value) {
                    problems.push(format!("scheme entry: {e}"));
                }
            }
            Err(e) => problems.push(format!("scheme list: {e}")),
        }
        match Key::create(env.root, &env.cursors_key) {
            Ok((k, _)) => {
                for (value, previous) in &self.cursor_values {
                    if let Err(e) = k.restore(value, previous) {
                        problems.push(format!("{value}: {e}"));
                    }
                }
            }
            Err(e) => problems.push(format!("cursor settings: {e}")),
        }
        if !self.schemes_existed
            && let Err(e) = delete_key_if_empty(env.root, &env.schemes_key())
        {
            problems.push(format!("scheme list key: {e}"));
        }
        if !self.cursors_existed
            && let Err(e) = delete_key_if_empty(env.root, &env.cursors_key)
        {
            problems.push(format!("cursor settings key: {e}"));
        }
        problems
    }
}

fn write_registry(env: &InstallEnv, name: &str, paths: &[Option<PathBuf>]) -> io::Result<()> {
    let text = |p: &Option<PathBuf>| p.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let list = paths.iter().map(text).collect::<Vec<_>>().join(",");
    let (schemes, _) = Key::create(env.root, &env.schemes_key())?;
    schemes.set(name, &RawValue::sz(&list))?;
    let (cursors, _) = Key::create(env.root, &env.cursors_key)?;
    for (role, path) in ROLES.iter().zip(paths) {
        // An empty value means the Windows default cursor for that role.
        cursors.set(role.reg_name, &RawValue::expand_sz(&text(path)))?;
    }
    cursors.set("", &RawValue::sz(name))?;
    // 1 = scheme defined by the user.
    cursors.set("Scheme Source", &RawValue::dword(1))?;
    Ok(())
}

/// Copies the files into a new folder and checks the copies.
fn stage(staging: &Path, name: &str, sources: &[Option<PathBuf>], targets: &[Option<String>]) -> io::Result<()> {
    fs::create_dir(staging)?;
    for (source, target) in sources.iter().zip(targets) {
        if let (Some(source), Some(target)) = (source, target) {
            let copy = staging.join(target);
            fs::copy(source, &copy)?;
            if !is_valid_cursor(&copy) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("The copy of {target} is not readable."),
                ));
            }
        }
    }
    fs::write(staging.join(MARKER), name)
}

/// Undoes the folder swap: the new folder goes, the previous one comes back.
fn restore_files(folder: &Path, backup: Option<&Path>) -> Vec<String> {
    let mut problems = Vec::new();
    if folder.exists()
        && let Err(e) = fs::remove_dir_all(folder)
    {
        problems.push(format!("new files: {e}"));
    }
    if let Some(backup) = backup
        && let Err(e) = fs::rename(backup, folder)
    {
        problems.push(format!("previous files ({}): {e}", backup.display()));
    }
    problems
}

fn rollback_message(error: impl std::fmt::Display, problems: Vec<String>) -> String {
    if problems.is_empty() {
        format!("{error} Nothing was changed.")
    } else {
        format!(
            "{error} Restoring the previous state was incomplete: {}.",
            problems.join("; ")
        )
    }
}

/// `files` has one entry per role, in [`ROLES`] order.
pub fn install(env: &InstallEnv, raw_name: &str, files: &[Option<PathBuf>]) -> Result<Installed, String> {
    assert_eq!(files.len(), ROLE_COUNT);
    let name = match check_name(env, raw_name) {
        NameCheck::Invalid(e) => return Err(e.to_string()),
        NameCheck::Reserved => return Err("This name belongs to a scheme that comes with Windows.".into()),
        NameCheck::New | NameCheck::ReplacesExisting => names::validate(raw_name).unwrap(),
    };
    if files.iter().all(Option::is_none) {
        return Err("Assign at least one cursor.".into());
    }

    // Validate every source before touching anything.
    let mut targets = Vec::with_capacity(ROLE_COUNT);
    for (role, file) in ROLES.iter().zip(files) {
        let Some(file) = file else {
            targets.push(None);
            continue;
        };
        let file_name = file.file_name().unwrap_or_default().to_string_lossy();
        let Some(ext) = cursor_extension(file) else {
            return Err(format!("{}: {file_name} is not a .cur or .ani file.", role.label));
        };
        if !is_valid_cursor(file) {
            return Err(format!("{}: Windows cannot load {file_name} as a cursor.", role.label));
        }
        targets.push(Some(format!("{}.{ext}", role.reg_name)));
    }

    let base_existed = env.base_dir.exists();
    fs::create_dir_all(&env.base_dir).map_err(|e| format!("Cannot create {}: {e}", env.base_dir.display()))?;
    let remove_empty_base = || {
        if !base_existed {
            let _ = fs::remove_dir(&env.base_dir);
        }
    };

    let folder = choose_folder(&env.base_dir, &name).map_err(|e| {
        remove_empty_base();
        format!("Cannot choose a folder for the scheme: {e}")
    })?;
    let final_paths: Vec<Option<PathBuf>> = targets.iter().map(|t| t.as_ref().map(|t| folder.join(t))).collect();
    // Windows separates the files of a scheme with commas and expands %VARS%.
    if final_paths
        .iter()
        .flatten()
        .any(|p| p.to_string_lossy().contains([',', '%']))
    {
        remove_empty_base();
        return Err(format!(
            "The install folder path contains ',' or '%': {}",
            folder.display()
        ));
    }

    let snapshot = Snapshot::take(env, &name).map_err(|e| {
        remove_empty_base();
        format!("Cannot read the current cursor settings: {e}")
    })?;

    let tag = unique_tag();
    let staging = env.base_dir.join(format!(".staging-{tag}"));
    if let Err(e) = stage(&staging, &name, files, &targets) {
        let _ = fs::remove_dir_all(&staging);
        remove_empty_base();
        return Err(rollback_message(
            format!("Copying the cursors failed: {e}."),
            Vec::new(),
        ));
    }

    let backup = if folder.exists() {
        let backup = env.base_dir.join(format!(".backup-{tag}"));
        if let Err(e) = fs::rename(&folder, &backup) {
            let _ = fs::remove_dir_all(&staging);
            return Err(rollback_message(
                format!("The previous files are in use: {e}."),
                Vec::new(),
            ));
        }
        Some(backup)
    } else {
        None
    };
    if let Err(e) = fs::rename(&staging, &folder) {
        let _ = fs::remove_dir_all(&staging);
        let problems = restore_files(&folder, backup.as_deref());
        remove_empty_base();
        return Err(rollback_message(
            format!("Moving the cursors into place failed: {e}."),
            problems,
        ));
    }

    let undo = |error: String| {
        let mut problems = snapshot.restore(env, &name);
        problems.extend(restore_files(&folder, backup.as_deref()));
        remove_empty_base();
        rollback_message(error, problems)
    };

    // Registry values take effect only on refresh, so until then the cursors
    // on screen are still the previous ones.
    if let Err(e) = write_registry(env, &name, &final_paths) {
        return Err(undo(format!("Saving the scheme failed: {e}.")));
    }
    if let Err(e) = (env.refresh)() {
        let message = undo(format!("Windows did not apply the cursors: {e}."));
        // In case Windows applied part of it, reload the restored settings.
        let _ = (env.refresh)();
        return Err(message);
    }

    if let Some(backup) = backup {
        // The old copy is no longer needed; a leftover is harmless.
        let _ = fs::remove_dir_all(backup);
    }
    Ok(Installed { name, folder })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win::preview::tests::{build_cur, temp_dir};
    use crate::win::wide;
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteTreeW};

    fn ok() -> io::Result<()> {
        Ok(())
    }
    fn fail() -> io::Result<()> {
        Err(io::Error::other("refresh refused"))
    }

    struct Fixture {
        env: InstallEnv,
        root_key: String,
        src: PathBuf,
    }

    impl Fixture {
        fn new(tag: &str) -> Fixture {
            let dir = temp_dir(tag);
            let src = dir.join("src");
            fs::create_dir_all(&src).unwrap();
            let root_key = format!(r"Software\CustomCursorInstallerTest\{tag}-{}", unique_tag());
            let env = InstallEnv {
                base_dir: dir.join("Cursors"),
                root: Root::CurrentUser,
                cursors_key: format!(r"{root_key}\Cursors"),
                system_schemes_key: None,
                refresh: ok,
            };
            Fixture { env, root_key, src }
        }

        fn cursor(&self, name: &str) -> Option<PathBuf> {
            let p = self.src.join(name);
            fs::write(&p, build_cur()).unwrap();
            Some(p)
        }

        fn value(&self, key: &str, name: &str) -> Option<RawValue> {
            Key::open(Root::CurrentUser, key, KEY_READ)
                .unwrap()
                .and_then(|k| k.get(name).unwrap())
        }

        fn files_in(&self, folder: &Path) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(folder)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let key = wide(&self.root_key);
            unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, key.as_ptr()) };
            let _ = fs::remove_dir_all(self.src.parent().unwrap());
        }
    }

    fn files_with(entries: &[(usize, Option<PathBuf>)]) -> Vec<Option<PathBuf>> {
        let mut files = vec![None; ROLE_COUNT];
        for (i, f) in entries {
            files[*i] = f.clone();
        }
        files
    }

    #[test]
    fn installs_files_and_registry() {
        let fx = Fixture::new("fresh");
        let files = files_with(&[(0, fx.cursor("normal.cur")), (5, fx.cursor("Text.CUR"))]);
        assert_eq!(check_name(&fx.env, "My Pack"), NameCheck::New);
        let done = install(&fx.env, "  My Pack ", &files).unwrap();
        assert_eq!(done.name, "My Pack");
        assert_eq!(done.folder, fx.env.base_dir.join("My Pack"));
        assert_eq!(
            fx.files_in(&done.folder),
            [".customcursorinstaller", "Arrow.cur", "IBeam.cur"]
        );

        let cursors = &fx.env.cursors_key;
        let arrow = done.folder.join("Arrow.cur").to_string_lossy().into_owned();
        assert_eq!(fx.value(cursors, "Arrow"), Some(RawValue::expand_sz(&arrow)));
        assert_eq!(fx.value(cursors, "Help"), Some(RawValue::expand_sz("")));
        assert_eq!(fx.value(cursors, ""), Some(RawValue::sz("My Pack")));
        assert_eq!(fx.value(cursors, "Scheme Source").and_then(|v| v.as_dword()), Some(1));
        let list = fx.value(&fx.env.schemes_key(), "My Pack").unwrap().as_string().unwrap();
        let entries: Vec<&str> = list.split(',').collect();
        assert_eq!(entries.len(), ROLE_COUNT);
        assert_eq!(entries[0], arrow);
        assert!(entries[5].ends_with("IBeam.cur"));
        assert_eq!(entries[1], "");
        assert_eq!(check_name(&fx.env, "my pack"), NameCheck::ReplacesExisting);
    }

    #[test]
    fn reinstall_replaces_own_folder_without_leftovers() {
        let fx = Fixture::new("replace");
        install(
            &fx.env,
            "Pack",
            &files_with(&[(0, fx.cursor("a.cur")), (3, fx.cursor("b.cur"))]),
        )
        .unwrap();
        let done = install(&fx.env, "Pack", &files_with(&[(14, fx.cursor("c.cur"))])).unwrap();
        assert_eq!(done.folder, fx.env.base_dir.join("Pack"));
        assert_eq!(fx.files_in(&done.folder), [".customcursorinstaller", "Hand.cur"]);
        assert_eq!(fx.files_in(&fx.env.base_dir), ["Pack"]);
    }

    #[test]
    fn foreign_folder_with_the_same_name_is_left_alone() {
        let fx = Fixture::new("foreign");
        let foreign = fx.env.base_dir.join("Pack");
        fs::create_dir_all(&foreign).unwrap();
        fs::write(foreign.join("mine.txt"), b"keep").unwrap();
        let done = install(&fx.env, "Pack", &files_with(&[(0, fx.cursor("a.cur"))])).unwrap();
        assert_eq!(done.folder, fx.env.base_dir.join("Pack (2)"));
        assert_eq!(fx.files_in(&foreign), ["mine.txt"]);
        // Two names that map to the same folder name get separate folders.
        let a = install(&fx.env, "Pack:", &files_with(&[(0, fx.cursor("a.cur"))])).unwrap();
        let b = install(&fx.env, "Pack_", &files_with(&[(0, fx.cursor("a.cur"))])).unwrap();
        assert_eq!(a.folder, fx.env.base_dir.join("Pack_"));
        assert_eq!(b.folder, fx.env.base_dir.join("Pack_ (2)"));
        assert_eq!(
            fx.files_in(&fx.env.base_dir),
            ["Pack", "Pack (2)", "Pack_", "Pack_ (2)"]
        );
    }

    #[test]
    fn failed_refresh_restores_files_and_registry() {
        let mut fx = Fixture::new("rollback");
        // Existing settings that must survive.
        let (cursors, _) = Key::create(Root::CurrentUser, &fx.env.cursors_key).unwrap();
        cursors.set("Arrow", &RawValue::expand_sz(r"C:\old\arrow.cur")).unwrap();
        cursors.set("", &RawValue::sz("Old")).unwrap();
        let first = install(
            &fx.env,
            "Pack",
            &files_with(&[(0, fx.cursor("a.cur")), (1, fx.cursor("b.cur"))]),
        )
        .unwrap();
        let before_values: Vec<_> = cursor_value_names()
            .iter()
            .map(|n| (n.clone(), fx.value(&fx.env.cursors_key, n)))
            .collect();
        let before_list = fx.value(&fx.env.schemes_key(), "Pack");

        fx.env.refresh = fail;
        let err = install(&fx.env, "Pack", &files_with(&[(12, fx.cursor("c.cur"))])).unwrap_err();
        assert!(
            err.contains("refresh refused") && err.contains("Nothing was changed"),
            "{err}"
        );
        assert_eq!(
            fx.files_in(&first.folder),
            [".customcursorinstaller", "Arrow.cur", "Help.cur"]
        );
        assert_eq!(fx.files_in(&fx.env.base_dir), ["Pack"]);
        for (name, before) in before_values {
            assert_eq!(fx.value(&fx.env.cursors_key, &name), before, "value {name:?}");
        }
        assert_eq!(fx.value(&fx.env.schemes_key(), "Pack"), before_list);

        // A new scheme that fails leaves no folder, value or key behind.
        let err = install(&fx.env, "Brand New", &files_with(&[(0, fx.cursor("a.cur"))])).unwrap_err();
        assert!(err.contains("Nothing was changed"), "{err}");
        assert!(!fx.env.base_dir.join("Brand New").exists());
        assert_eq!(fx.value(&fx.env.schemes_key(), "Brand New"), None);
    }

    #[test]
    fn failure_on_a_clean_profile_removes_created_keys_and_folders() {
        let mut fx = Fixture::new("clean");
        fx.env.refresh = fail;
        install(&fx.env, "Pack", &files_with(&[(0, fx.cursor("a.cur"))])).unwrap_err();
        assert!(
            Key::open(Root::CurrentUser, &fx.env.cursors_key, KEY_READ)
                .unwrap()
                .is_none()
        );
        assert!(!fx.env.base_dir.exists());
    }

    #[test]
    fn invalid_input_changes_nothing() {
        let fx = Fixture::new("invalid");
        let bad = fx.src.join("bad.cur");
        fs::write(&bad, b"nope").unwrap();
        let err = install(&fx.env, "Pack", &files_with(&[(0, Some(bad))])).unwrap_err();
        assert!(err.contains("Normal Select"), "{err}");
        let txt = fx.src.join("a.txt");
        fs::write(&txt, build_cur()).unwrap();
        assert!(install(&fx.env, "Pack", &files_with(&[(0, Some(txt))])).is_err());
        assert!(install(&fx.env, "Pack", &files_with(&[])).is_err());
        assert!(install(&fx.env, "  ", &files_with(&[(0, fx.cursor("a.cur"))])).is_err());
        assert!(!fx.env.base_dir.exists());
        assert!(
            Key::open(Root::CurrentUser, &fx.env.cursors_key, KEY_READ)
                .unwrap()
                .is_none()
        );
    }
}
