//! The window of the panel under the menu bar item.

use super::{PANEL_EDGE, PANEL_WIDTH, Running, open_window};
use crate::app::shell::Page;
use gpui::{
    App, Bounds, DisplayId, Pixels, Size, Window, WindowBackgroundAppearance, WindowBounds,
    WindowKind, WindowOptions, point, px, size,
};
use objc2_app_kit::NSView;
use sheprd_vm_menubar::macos::Anchor;
use std::time::{Duration, Instant};

/// The panel is as tall as what it shows, up to this.
const PANEL_HEIGHT: Pixels = px(560.);
/// A press on the item that closed the panel must not open it again.
const REOPEN: Duration = Duration::from_millis(250);

/// Opens the panel under the menu bar item, or closes it.
pub(crate) fn toggle_panel(anchor: Option<Anchor>, cx: &mut App) {
    let windows = &mut cx.global_mut::<Running>().windows;
    if let Some(open) = windows.panel.take() {
        windows.panel_closed = Some(Instant::now());
        let _ = open
            .window
            .update(cx, |_, window, _| window.remove_window());
        return;
    }
    if windows
        .panel_closed
        .is_some_and(|closed| closed.elapsed() < REOPEN)
    {
        return;
    }
    let wanted = size(
        PANEL_WIDTH + PANEL_EDGE * 2.,
        PANEL_HEIGHT + PANEL_EDGE * 2.,
    );
    let display = anchor.and_then(|anchor| {
        let id = DisplayId::new(u64::from(anchor.display));
        Some((anchor, cx.find_display(id)?.bounds().size, id))
    });
    let bounds = match &display {
        Some((anchor, screen, _)) => under(anchor, *screen, wanted),
        None => Bounds::centered(None, wanted, cx),
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        display_id: display.map(|(.., id)| id),
        titlebar: None,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..WindowOptions::default()
    };
    open_window(
        options,
        Page::Panel,
        |windows, open| {
            windows.panel = Some(open);
        },
        Box::new(|_, window, cx| {
            bare(window);
            // It is for a glance: anything else pressed closes it.
            cx.observe_window_activation(window, |_, window, _| {
                if !window.is_window_active() {
                    window.remove_window();
                }
            })
            .detach();
        }),
        cx,
    );
}

/// Takes the outline and shadow off the window, which is larger than the card
/// in it. The card brings its own.
fn bare(window: &Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    if let RawWindowHandle::AppKit(handle) = handle.as_raw() {
        // SAFETY: the window's own view, on the main thread, for as long as
        // `window` is borrowed.
        #[allow(unsafe_code)]
        let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
        if let Some(window) = view.window() {
            window.setHasShadow(false);
        }
    }
}

/// Centered under the item, within its display.
fn under(anchor: &Anchor, screen: Size<Pixels>, wanted: Size<Pixels>) -> Bounds<Pixels> {
    let furthest = (screen.width - wanted.width + PANEL_EDGE).max(px(0.));
    let left = (px(anchor.center as f32) - wanted.width / 2.).clamp(px(0.) - PANEL_EDGE, furthest);
    // Its card starts just below the menu bar.
    let top = px(anchor.bottom as f32) - PANEL_EDGE + px(5.);
    Bounds::new(point(left, top), wanted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_stays_on_the_display_it_was_asked_for_on() {
        let screen = size(px(1440.), px(900.));
        let wanted = size(px(416.), px(500.));
        let at = |center| {
            let anchor = Anchor {
                display: 1,
                center,
                bottom: 24.,
            };
            under(&anchor, screen, wanted)
        };
        assert_eq!(at(700.).origin, point(px(492.), px(15.)));
        // Its card, which the edge surrounds, ends at the display's.
        assert_eq!(at(1430.).right() - PANEL_EDGE, screen.width);
        assert_eq!(at(5.).origin.x + PANEL_EDGE, px(0.));
    }
}
