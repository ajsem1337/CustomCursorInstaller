//! Connects the Slint UI to the installer logic.

use custom_cursor_installer::inf_scheme::{find_in_dir, scheme_from_lines};
use custom_cursor_installer::mapping::{Slot, assign_by_name};
use custom_cursor_installer::roles::{ROLE_COUNT, ROLES};
use custom_cursor_installer::win::install::{self, InstallEnv, NameCheck};
use custom_cursor_installer::win::{dialog, inf, preview, set_dark_title_bar, settings};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::{ComponentHandle, Image, Model, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

slint::include_modules!();

/// Logical sizes; rendered at the window's scale factor and shown 1:1.
const THUMB_PX: f32 = 28.0;
const PREVIEW_PX: f32 = 96.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Info = 0,
    Success = 1,
    Warning = 2,
    Error = 3,
}

struct State {
    files: Vec<Option<PathBuf>>,
    ambiguous: Vec<bool>,
    last_dir: Option<PathBuf>,
    /// The name this app filled in; replaced on the next load unless edited.
    auto_name: Option<String>,
    frames: Vec<Image>,
    delays: Vec<u32>,
    frame: usize,
}

struct Ctx {
    ui: slint::Weak<App>,
    model: Rc<VecModel<RoleItem>>,
    state: RefCell<State>,
    timer: Timer,
    env: Option<InstallEnv>,
}

fn image_from(frame: &preview::Frame) -> Image {
    let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&frame.rgba, frame.width, frame.height);
    Image::from_rgba8(buffer)
}

fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn has_cursor_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("cur") || e.eq_ignore_ascii_case("ani"))
}

fn is_inf(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("inf"))
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Result of reading a selection; nothing is applied yet.
struct Loaded {
    files: Vec<Option<PathBuf>>,
    ambiguous: Vec<bool>,
    name: Option<String>,
    source: String,
    notes: Vec<String>,
    warn: bool,
}

fn by_file_name(paths: &[PathBuf], loaded: &mut Loaded) {
    let stems: Vec<String> = paths
        .iter()
        .map(|p| p.file_stem().unwrap_or_default().to_string_lossy().into_owned())
        .collect();
    let refs: Vec<&str> = stems.iter().map(String::as_str).collect();
    let result = assign_by_name(&refs);
    let mut ambiguous_roles = 0;
    for (role, slot) in result.slots.iter().enumerate() {
        match slot {
            Slot::Assigned(f) => loaded.files[role] = Some(paths[*f].clone()),
            Slot::Ambiguous(_) => {
                loaded.ambiguous[role] = true;
                ambiguous_roles += 1;
            }
            Slot::Empty => {}
        }
    }
    if ambiguous_roles > 0 {
        loaded.notes.push(format!(
            "{} several matching files; choose one.",
            plural(ambiguous_roles, "role has", "roles have")
        ));
        loaded.warn = true;
    }
    if !result.unmatched.is_empty() {
        loaded.notes.push(format!(
            "{} not recognized.",
            plural(result.unmatched.len(), "file was", "files were")
        ));
    }
}

fn cursor_files_in(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|it| {
            it.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.is_file() && has_cursor_ext(p))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

fn load_selection(paths: &[PathBuf]) -> Result<Loaded, String> {
    let infs: Vec<&PathBuf> = paths.iter().filter(|p| is_inf(p)).collect();
    let dir = paths
        .first()
        .and_then(|p| p.parent())
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let folder_name = dir.file_name().map(|n| n.to_string_lossy().into_owned());
    let mut loaded = Loaded {
        files: vec![None; ROLE_COUNT],
        ambiguous: vec![false; ROLE_COUNT],
        name: folder_name.clone(),
        source: String::new(),
        notes: Vec::new(),
        warn: false,
    };

    match infs.as_slice() {
        [] => {
            let cursors: Vec<PathBuf> = paths.iter().filter(|p| has_cursor_ext(p)).cloned().collect();
            if cursors.is_empty() {
                return Err("Choose an install.inf or .cur / .ani files.".into());
            }
            let skipped = paths.len() - cursors.len();
            if skipped > 0 {
                loaded.notes.push(format!(
                    "{} skipped.",
                    plural(skipped, "other file was", "other files were")
                ));
            }
            loaded.source = format!(
                "{} · {}",
                folder_name.unwrap_or_default(),
                plural(cursors.len(), "file", "files")
            );
            by_file_name(&cursors, &mut loaded);
        }
        [inf_path] => {
            let lines = inf::read_reg_lines(inf_path).map_err(|e| e.to_string())?;
            loaded.source = format!("{} · {}", folder_name.unwrap_or_default(), file_label(inf_path));
            match scheme_from_lines(&lines) {
                Some(scheme) => {
                    if scheme.name.is_some() {
                        loaded.name = scheme.name;
                    }
                    let mut missing = 0;
                    for (role, file) in scheme.files.iter().enumerate() {
                        if let Some(name) = file {
                            match find_in_dir(&dir, name) {
                                Some(p) => loaded.files[role] = Some(p),
                                None => missing += 1,
                            }
                        }
                    }
                    if missing > 0 {
                        loaded.notes.push(format!(
                            "{} listed in the INF {} missing.",
                            plural(missing, "file", "files"),
                            if missing == 1 { "is" } else { "are" }
                        ));
                        loaded.warn = true;
                    }
                }
                None => {
                    loaded
                        .notes
                        .push("The INF does not describe a cursor scheme; files were matched by name.".into());
                    loaded.warn = true;
                    by_file_name(&cursor_files_in(&dir), &mut loaded);
                }
            }
        }
        _ => return Err("Choose only one INF file.".into()),
    }

    // Only files Windows can actually load are kept.
    let mut invalid = 0;
    for file in loaded.files.iter_mut() {
        if file.as_ref().is_some_and(|f| !preview::is_valid_cursor(f)) {
            *file = None;
            invalid += 1;
        }
    }
    if invalid > 0 {
        loaded.notes.push(format!(
            "{} not a valid cursor.",
            plural(invalid, "file is", "files are")
        ));
        loaded.warn = true;
    }
    Ok(loaded)
}

impl Ctx {
    fn ui(&self) -> App {
        self.ui.upgrade().expect("UI alive while callbacks run")
    }

    fn hwnd(&self) -> isize {
        let ui = self.ui();
        let handle = ui.window().window_handle();
        match handle.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
            _ => 0,
        }
    }

    fn set_status(&self, text: &str, tone: Tone) {
        let ui = self.ui();
        ui.set_status(text.into());
        ui.set_status_kind(tone as i32);
    }

    /// Physical pixels for a logical size at the current scale factor.
    fn px(&self, logical: f32) -> u32 {
        (logical * self.ui().window().scale_factor()).round().max(16.0) as u32
    }

    fn render(&self, path: &Path, logical: f32, animate: bool) -> Option<preview::Preview> {
        let mut preview = preview::render(path, self.px(logical), animate).ok()?;
        preview::crop_to_content(&mut preview.frames);
        Some(preview)
    }

    fn row(&self, role: usize) -> RoleItem {
        let st = self.state.borrow();
        let (state, file, thumb) = match &st.files[role] {
            Some(path) => {
                let thumb = self
                    .render(path, THUMB_PX, false)
                    .and_then(|p| p.frames.first().map(image_from))
                    .unwrap_or_default();
                (1, file_label(path), thumb)
            }
            None => (if st.ambiguous[role] { 2 } else { 0 }, String::new(), Image::default()),
        };
        RoleItem {
            label: ROLES[role].label.into(),
            file: file.into(),
            state,
            thumb,
        }
    }

    fn refresh_rows(&self) {
        for role in 0..ROLE_COUNT {
            self.model.set_row_data(role, self.row(role));
        }
        self.update_apply();
    }

    /// Re-checks the name and whether Apply is possible.
    fn update_apply(&self) {
        let ui = self.ui();
        let assigned = self.state.borrow().files.iter().filter(|f| f.is_some()).count();
        ui.set_assigned(assigned as i32);
        let name = ui.get_scheme_name();
        let (note, tone, name_ok) = match self.env.as_ref().map(|env| install::check_name(env, &name)) {
            None => (
                "The user profile folder is not available.".to_string(),
                Tone::Error,
                false,
            ),
            Some(NameCheck::New) => (String::new(), Tone::Info, true),
            Some(NameCheck::ReplacesExisting) => (
                "A scheme with this name exists and will be replaced.".into(),
                Tone::Warning,
                true,
            ),
            Some(NameCheck::Reserved) => (
                "This name belongs to a scheme that comes with Windows.".into(),
                Tone::Error,
                false,
            ),
            Some(NameCheck::Invalid(custom_cursor_installer::names::NameError::Empty)) => {
                (String::new(), Tone::Info, false)
            }
            Some(NameCheck::Invalid(e)) => (e.to_string(), Tone::Error, false),
        };
        ui.set_name_note(note.into());
        ui.set_name_note_kind(tone as i32);
        ui.set_can_apply(name_ok && assigned > 0);
    }

    fn select(self: &Rc<Self>, role: usize) {
        let ui = self.ui();
        ui.set_selected(role as i32);
        self.timer.stop();
        let path = self.state.borrow().files[role].clone();
        let rendered = path.as_ref().and_then(|p| self.render(p, PREVIEW_PX, true));
        {
            let mut st = self.state.borrow_mut();
            st.frame = 0;
            match &rendered {
                Some(p) => {
                    st.frames = p.frames.iter().map(image_from).collect();
                    st.delays = p.delays_ms.clone();
                }
                None => {
                    st.frames.clear();
                    st.delays.clear();
                }
            }
        }
        let st = self.state.borrow();
        ui.set_has_preview(!st.frames.is_empty());
        ui.set_preview_frame(st.frames.first().cloned().unwrap_or_default());
        ui.set_preview_file(match (&path, st.ambiguous[role]) {
            (Some(p), _) => file_label(p).into(),
            (None, true) => "Several files match. Choose one with the folder button.".into(),
            (None, false) => "Not assigned. Windows will use its default cursor.".into(),
        });
        if st.frames.len() > 1 {
            let ctx = Rc::downgrade(self);
            self.timer.start(
                TimerMode::Repeated,
                Duration::from_millis(st.delays[0].max(16) as u64),
                move || {
                    let Some(ctx) = ctx.upgrade() else { return };
                    let mut st = ctx.state.borrow_mut();
                    st.frame = (st.frame + 1) % st.frames.len();
                    ctx.ui().set_preview_frame(st.frames[st.frame].clone());
                    ctx.timer
                        .set_interval(Duration::from_millis(st.delays[st.frame].max(16) as u64));
                },
            );
        }
    }

    fn choose_files(self: &Rc<Self>) {
        let initial = self.state.borrow().last_dir.clone();
        let Some(paths) = dialog::open_files(
            self.hwnd(),
            "Choose an install.inf or cursor files",
            &[
                ("Cursor packs (*.inf, *.cur, *.ani)", "*.inf;*.cur;*.ani"),
                ("All files", "*.*"),
            ],
            initial.as_deref(),
            true,
        ) else {
            return;
        };
        let loaded = match load_selection(&paths) {
            Ok(l) => l,
            Err(e) => return self.set_status(&e, Tone::Error),
        };
        let ui = self.ui();
        {
            let mut st = self.state.borrow_mut();
            st.files = loaded.files;
            st.ambiguous = loaded.ambiguous;
            st.last_dir = paths.first().and_then(|p| p.parent()).map(Path::to_path_buf);
            let current = ui.get_scheme_name().to_string();
            if current.trim().is_empty() || Some(current.as_str()) == st.auto_name.as_deref() {
                let name = loaded.name.unwrap_or_default();
                ui.set_scheme_name(name.as_str().into());
                st.auto_name = Some(name);
            }
        }
        ui.set_source(loaded.source.into());
        ui.set_loaded(true);
        self.refresh_rows();

        let assigned = self.state.borrow().files.iter().filter(|f| f.is_some()).count();
        let mut message = format!("{} of 17 roles assigned.", assigned);
        for note in &loaded.notes {
            message.push(' ');
            message.push_str(note);
        }
        self.set_status(&message, if loaded.warn { Tone::Warning } else { Tone::Info });
        let first = (0..ROLE_COUNT)
            .find(|&r| self.state.borrow().files[r].is_some())
            .unwrap_or(0);
        self.select(first);
    }

    fn pick_role(self: &Rc<Self>, role: usize) {
        let initial = self.state.borrow().last_dir.clone();
        let title = format!("Choose a cursor for {}", ROLES[role].label);
        let Some(paths) = dialog::open_files(
            self.hwnd(),
            &title,
            &[("Cursors (*.cur, *.ani)", "*.cur;*.ani")],
            initial.as_deref(),
            false,
        ) else {
            return;
        };
        let Some(path) = paths.into_iter().next() else { return };
        if !has_cursor_ext(&path) || !preview::is_valid_cursor(&path) {
            return self.set_status(
                &format!("{} is not a valid .cur or .ani cursor.", file_label(&path)),
                Tone::Error,
            );
        }
        {
            let mut st = self.state.borrow_mut();
            st.last_dir = path.parent().map(Path::to_path_buf);
            st.files[role] = Some(path);
            st.ambiguous[role] = false;
        }
        let ui = self.ui();
        if ui.get_source().is_empty() {
            ui.set_source("Chosen by hand".into());
        }
        ui.set_loaded(true);
        self.model.set_row_data(role, self.row(role));
        self.update_apply();
        self.set_status("", Tone::Info);
        self.select(role);
    }

    fn clear_role(self: &Rc<Self>, role: usize) {
        {
            let mut st = self.state.borrow_mut();
            st.files[role] = None;
            st.ambiguous[role] = false;
        }
        self.model.set_row_data(role, self.row(role));
        self.update_apply();
        self.set_status("", Tone::Info);
        if self.ui().get_selected() == role as i32 {
            self.select(role);
        }
    }

    fn apply(&self) {
        let Some(env) = &self.env else { return };
        let ui = self.ui();
        let files = self.state.borrow().files.clone();
        match install::install(env, &ui.get_scheme_name(), &files) {
            Ok(done) => {
                self.update_apply();
                // Replacing now refers to the scheme just saved; no need to warn.
                ui.set_name_note("".into());
                self.set_status(
                    &format!("“{}” is now active. You can close the app.", done.name),
                    Tone::Success,
                );
            }
            Err(e) => self.set_status(&e, Tone::Error),
        }
    }

    fn apply_title_bar(&self) {
        let hwnd = self.hwnd();
        if hwnd != 0 {
            set_dark_title_bar(hwnd, Theme::get(&self.ui()).get_dark());
        }
    }
}

pub fn run() -> Result<(), slint::PlatformError> {
    let ui = App::new()?;
    let model = Rc::new(VecModel::from(
        ROLES
            .iter()
            .map(|r| RoleItem {
                label: r.label.into(),
                file: "".into(),
                state: 0,
                thumb: Image::default(),
            })
            .collect::<Vec<_>>(),
    ));
    ui.set_roles(model.clone().into());
    ui.global::<Theme>().set_mode(settings::load_theme() as i32);

    let ctx = Rc::new(Ctx {
        ui: ui.as_weak(),
        model,
        state: RefCell::new(State {
            files: vec![None; ROLE_COUNT],
            ambiguous: vec![false; ROLE_COUNT],
            last_dir: None,
            auto_name: None,
            frames: Vec::new(),
            delays: Vec::new(),
            frame: 0,
        }),
        timer: Timer::default(),
        env: InstallEnv::current_user().ok(),
    });

    let c = ctx.clone();
    ui.on_choose_files(move || c.choose_files());
    let c = ctx.clone();
    ui.on_select_role(move |i| c.select(i as usize));
    let c = ctx.clone();
    ui.on_pick_role(move |i| c.pick_role(i as usize));
    let c = ctx.clone();
    ui.on_clear_role(move |i| c.clear_role(i as usize));
    let c = ctx.clone();
    ui.on_name_edited(move |_| c.update_apply());
    let c = ctx.clone();
    ui.on_apply(move || c.apply());
    let c = ctx.clone();
    ui.on_theme_picked(move |mode| {
        let ui = c.ui();
        ui.global::<Theme>().set_mode(mode);
        c.apply_title_bar();
        if settings::save_theme(settings::Theme::from_index(mode)).is_err() {
            c.set_status("The theme choice could not be saved.", Tone::Warning);
        }
    });
    let c = ctx.clone();
    ui.on_title_bar_dark(move |_| c.apply_title_bar());

    ctx.update_apply();
    // The native window exists once the event loop runs.
    let c = ctx.clone();
    Timer::single_shot(Duration::ZERO, move || c.apply_title_bar());
    ui.run()
}
