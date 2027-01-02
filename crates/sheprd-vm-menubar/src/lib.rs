//! The Sheprd VM app, for macOS and Linux: managing local virtual machines and
//! authenticated MCP access through `sheprd-machine-broker`.
//!
//! Host desktop control is impossible by construction: neither this app nor
//! `sheprd-machine-broker` requests Accessibility or Screen Recording
//! permissions on the host.

pub mod activity;
pub mod agent_log;
pub mod agents;
pub mod capture;
pub mod clock;
pub mod controller;
#[cfg(target_os = "macos")]
pub mod guest_view;
#[cfg(target_os = "macos")]
pub mod macos;
pub mod model;
pub mod names;
pub mod overview;
pub mod prefs;
pub mod remote_install;
pub mod updates;
pub mod viewer;
