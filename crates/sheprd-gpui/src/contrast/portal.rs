//! Portal state combining the standard freedesktop `contrast` preference and
//! GNOME's `high-contrast` fallback. Kept independent of D-Bus so state
//! transitions and value parsing test on every platform.

/// A parsed high-contrast update from one desktop setting key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SettingUpdate {
    /// `org.freedesktop.appearance` / `contrast` (`u32`: `0` = no preference,
    /// `1` = prefer higher contrast; unknown values treated as `0` per spec).
    Appearance(bool),
    /// GNOME fallback `org.gnome.desktop.a11y.interface` / `high-contrast`.
    GnomeFallback(bool),
}

/// Last known high-contrast state from the freedesktop Settings portal.
///
/// `org.freedesktop.appearance` `contrast` takes precedence whenever present;
/// GNOME's `high-contrast` key is used only while it is absent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct PortalContrast {
    appearance: Option<bool>,
    gnome_fallback: Option<bool>,
}

impl PortalContrast {
    /// Whether the desktop currently prefers higher contrast.
    pub(super) fn high_contrast(self) -> bool {
        self.appearance.or(self.gnome_fallback).unwrap_or(false)
    }

    /// Whether the standard `org.freedesktop.appearance` `contrast` key has
    /// been observed.
    pub(super) fn has_appearance(self) -> bool {
        self.appearance.is_some()
    }

    /// Applies `update` and returns the new effective state when it changed.
    pub(super) fn apply(&mut self, update: SettingUpdate) -> Option<bool> {
        let before = self.high_contrast();
        match update {
            SettingUpdate::Appearance(high) => self.appearance = Some(high),
            SettingUpdate::GnomeFallback(high) => self.gnome_fallback = Some(high),
        }
        let after = self.high_contrast();
        (before != after).then_some(after)
    }
}

/// Interprets an XDG Desktop Portal `org.freedesktop.appearance` `contrast`
/// `u32` value: `1` requests higher contrast, while `0` and any unknown value
/// mean no preference.
pub(super) fn parse_appearance_contrast(value: u32) -> bool {
    value == 1
}

#[cfg(test)]
mod tests;
