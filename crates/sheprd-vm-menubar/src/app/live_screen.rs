//! The large live screen of the open machine, which the person can use.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "linux")]
pub(crate) use linux::{LiveScreen, bindings};
#[cfg(target_os = "macos")]
pub(crate) use macos::LiveScreen;
