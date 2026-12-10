//! Window options shared by the auxiliary singleton windows: Settings, the
//! log window, the remote pairing dialog, and host setup.
use gpui::{Bounds, Pixels, Size, WindowBounds, WindowOptions};

/// Builds the `WindowOptions` for an auxiliary window opened as a singleton.
///
/// The app id is not decoration: Wayland only honours activation tokens for
/// windows that carry one, so without it `Window::activate_window` silently
/// does nothing and a singleton hidden behind another window can never be
/// brought back to the front.
pub(crate) fn options(
    bounds: Bounds<Pixels>,
    min_size: Size<Pixels>,
    title: &str,
) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(min_size),
        titlebar: Some(crate::titlebar::options(title)),
        app_owns_titlebar_drag: cfg!(target_os = "macos"),
        app_id: Some(crate::constants::LINUX_APP_ID.into()),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::options;
    use gpui::{Bounds, px, size};

    /// The app id is what lets the compositor raise an already-open singleton,
    /// so dropping it silently breaks "bring to front" on Wayland.
    #[test]
    fn aux_window_options_carry_the_app_id() {
        let options = options(Bounds::default(), size(px(1.), px(1.)), "title");
        assert_eq!(
            options.app_id.as_deref(),
            Some(crate::constants::LINUX_APP_ID),
        );
    }
}
