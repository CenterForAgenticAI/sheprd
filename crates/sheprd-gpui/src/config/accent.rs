//! `accent`: whether the app's own accent color — selected tabs, rows, and
//! focus marks, [`super::Theme::primary`] — comes from the theme or from the
//! system. Terminal colors never change with it.
use serde::Deserialize;

#[cfg(any(target_os = "linux", test))]
mod linux;
#[cfg(windows)]
mod windows;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Accent {
    /// The theme's own accent: a desktop theme's or Herdr's `accent`, else
    /// its palette's magenta.
    #[default]
    Theme,
    /// The desktop's accent color: Windows Settings > Personalization > Colors,
    /// or Linux's Freedesktop Settings portal (`org.freedesktop.appearance` →
    /// `accent-color`). Other platforms have no such lookup yet and keep the
    /// theme's.
    System,
}

impl Accent {
    /// The color to use in place of the theme's accent, if any. Reads the
    /// system setting on Windows and the cached Freedesktop portal value on
    /// Linux without blocking the UI thread.
    pub(crate) fn color(self) -> Option<u32> {
        match self {
            Self::Theme => None,
            #[cfg(windows)]
            Self::System => windows::accent(),
            #[cfg(target_os = "linux")]
            Self::System => linux::accent(),
            #[cfg(not(any(windows, target_os = "linux")))]
            Self::System => None,
        }
    }
}

/// Follows the desktop's accent color from now on: reads it once off the UI
/// thread, then again each time the desktop reports a change. Reads Linux's
/// Freedesktop Settings portal; other platforms read on demand or leave the
/// theme's accent untouched.
pub(crate) fn follow_system(cx: &mut gpui::App) {
    #[cfg(target_os = "linux")]
    linux::follow(cx);
    #[cfg(not(target_os = "linux"))]
    let _ = cx;
}
