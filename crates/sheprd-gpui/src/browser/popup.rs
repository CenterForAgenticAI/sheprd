//! Pages a page opens itself, with `window.open` or a link to a new window.
//!
//! WebKit links a popup to its opener only when the opener's request is
//! answered with a web view built, there and then, from the opener's
//! configuration (macOS) or related view (Linux X11/XWayland). Sign-in flows
//! depend on that link: the popup reports back through `window.opener` and
//! then calls `window.close()`. So the popup is built here while WebKit waits,
//! and the window adopts it as a tab on its next tick.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "linux")]
pub(crate) use linux::Popup;
#[cfg(target_os = "linux")]
pub(super) use linux::{CloseGuard, build, opener_allows_popup};
#[cfg(target_os = "macos")]
pub(crate) use macos::Popup;
#[cfg(target_os = "macos")]
pub(super) use macos::{Closer, build};

#[cfg(all(test, target_os = "linux"))]
mod tests;
