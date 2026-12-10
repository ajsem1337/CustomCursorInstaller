#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod app;

#[cfg(windows)]
fn main() {
    if let Err(e) = app::run() {
        custom_cursor_installer::win::show_error(&format!("Custom Cursor Installer could not start.\n\n{e}"));
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Custom Cursor Installer runs on Windows only.");
    std::process::exit(1);
}
