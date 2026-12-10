//! Custom Cursor Installer: choose cursor files, name the scheme, apply it.
//!
//! The platform-independent logic lives at the top level and is tested on any
//! host. Everything that talks to Windows is in [`win`].

pub mod ani;
pub mod inf_scheme;
pub mod mapping;
pub mod names;
pub mod roles;

#[cfg(windows)]
pub mod win;
