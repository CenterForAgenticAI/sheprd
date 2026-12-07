//! Linux X11/XWayland WebKitGTK popup adoption.
//!
//! WebKitGTK links a popup to its opener (`window.opener`, shared web process,
//! session, and cookies) only when `WebKitWebView::create` returns a new
//! `WebKitWebView` built with `related-view` set to the opener. `lb-wry`
//! wires `connect_create` through `with_new_window_req_handler`, passes the
//! opener's `webkit2gtk::WebView`, and supports `with_related_view`.
//!
//! Two `lb-wry 0.53.3` behaviors need care:
//! - `InnerWebView::new_x11` calls `gtk_window.show_all()` and then
//!   `set_visible(false)` before populating `w.x11`, leaving the child X11
//!   window mapped until a second `set_visible(false)` runs.
//! - `InnerWebView::attach_handlers` connects `connect_close` to call
//!   `webview.destroy()` first, which disposes the widget and may skip
//!   later `close` handlers; connecting both `connect_close` and
//!   `connect_destroy` through an idempotent [`CloseGuard`] catches
//!   `window.close()` reliably while suppressing callbacks when Sheprd itself
//!   closes or drops the tab.

use super::super::linux::{self, X11Parent};
use gtk::{glib::thread_guard::ThreadGuard, prelude::WidgetExt as _};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use webkit2gtk::WebViewExt as _;
use wry::{WebViewBuilderExtUnix as _, WebViewExtUnix as _};

/// A Linux X11 popup's page before the window adopts it. Only created,
/// inspected, adopted, and dropped on the GTK/GPUI main thread.
pub(crate) struct Popup(ThreadGuard<Box<Built>>);

impl std::fmt::Debug for Popup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // i18n: data
        f.write_str("Popup")
    }
}

struct Built {
    view: Option<wry::WebView>,
    close_guard: Option<CloseGuard>,
}

impl Drop for Built {
    fn drop(&mut self) {
        // Disarm close/destroy callbacks before dropping the native view so an
        // unadopted popup never feeds a stale close into the outbox.
        self.close_guard.take();
        if let Some(view) = self.view.take() {
            linux::drop_webview(view, false);
        }
    }
}

/// Keeps a popup's `close`/`destroy` notifications armed while the popup tab is
/// owned by WebKitGTK, and disarms them once Sheprd closes or drops the tab so
/// teardown never queues a spurious `Event::Closed` or touches dead state.
pub(in crate::browser) struct CloseGuard {
    armed: Arc<AtomicBool>,
}

impl CloseGuard {
    pub(in crate::browser) fn arm(
        closed: impl Fn() + 'static,
    ) -> (Self, impl Fn() + Clone + 'static) {
        let armed = Arc::new(AtomicBool::new(true));
        let closed = Arc::new(closed);
        let guard = Self {
            armed: armed.clone(),
        };
        let trigger = move || {
            if armed.swap(false, Ordering::AcqRel) {
                closed();
            }
        };
        (guard, trigger)
    }

    pub(super) fn disarm(&self) {
        self.armed.store(false, Ordering::Release);
    }

    #[cfg(test)]
    pub(super) fn is_armed(&self) -> bool {
        self.armed.load(Ordering::Acquire)
    }
}

impl Drop for CloseGuard {
    fn drop(&mut self) {
        self.disarm();
    }
}

impl Popup {
    /// The native WebKitGTK view returned to `WebKitWebView::create`.
    pub(in crate::browser) fn webview(&self) -> Option<webkit2gtk::WebView> {
        if !self.0.is_owner() {
            return None;
        }
        Some(self.0.get_ref().view.as_ref()?.webview())
    }

    /// The wry view and its close-signal guard once the window adopts the tab.
    pub(in crate::browser) fn into_parts(mut self) -> crate::Result<(wry::WebView, CloseGuard)> {
        if !self.0.is_owner() {
            return Err(crate::Error::PopupOpener);
        }
        let built = self.0.get_mut();
        let view = built.view.take().ok_or(crate::Error::PopupOpener)?;
        let close_guard = built.close_guard.take().ok_or(crate::Error::PopupOpener)?;
        Ok((view, close_guard))
    }
}

/// Whether `opener`'s native widget is currently visible and mapped on screen,
/// so background or hidden tabs cannot silently spawn popups, and is not a
/// local preview page whose `WebContext` serves `herdr-preview://`.
pub(in crate::browser) fn opener_allows_popup(webview: &webkit2gtk::WebView) -> bool {
    if !linux::embedded() || !gtk::is_initialized_main_thread() {
        return false;
    }
    if !webview.is_visible() || !webview.is_mapped() {
        return false;
    }
    opener_uri_allows_popup(webview.uri().as_deref())
}

/// Pure policy check on an opener's current URI: local preview pages must not
/// share their `WebContext` (and `herdr-preview://` scheme handler) with a
/// web popup.
pub(super) fn opener_uri_allows_popup(uri: Option<&str>) -> bool {
    uri.is_none_or(|uri| super::super::PostedFrom::of(uri) != super::super::PostedFrom::Preview)
}

/// RAII guard for GDK's X11 error trap so the trap stack stays balanced even
/// if child-view creation fails or unwinds.
struct X11ErrorTrap {
    active: bool,
}

impl X11ErrorTrap {
    fn push() -> Self {
        gdk::error_trap_push();
        Self { active: true }
    }

    /// Syncs the X11 display and pops the trap, returning the X11 error code
    /// (`0` when no X11 error occurred).
    fn finish(mut self) -> i32 {
        if let Some(display) = gdk::Display::default() {
            display.sync();
        }
        self.active = false;
        gdk::error_trap_pop()
    }
}

impl Drop for X11ErrorTrap {
    fn drop(&mut self) {
        if self.active {
            if let Some(display) = gdk::Display::default() {
                display.sync();
            }
            gdk::error_trap_pop_ignored();
        }
    }
}

/// Builds the popup `opener` asked for as a hidden child of the GPUI X11
/// `parent`, sharing `opener`'s WebKitGTK web process and session via
/// `related-view`. `closed` runs at most once when the popup's script closes
/// it via `window.close()`.
pub(in crate::browser) fn build(
    builder: wry::WebViewBuilder<'_>,
    opener: wry::NewWindowOpener,
    parent: &X11Parent,
    closed: impl Fn() + 'static,
) -> crate::Result<Popup> {
    if !linux::embedded() || !gtk::is_initialized_main_thread() {
        return Err(crate::Error::PopupOpener);
    }
    // Trap X11 errors while creating the child window: if the GPUI parent
    // window's XID was already destroyed during teardown before `Pages::drop`
    // cleared `Outbox::parent_xid`, untrapped X11 requests (`BadWindow`) would
    // otherwise abort the process.
    let trap = X11ErrorTrap::push();
    let built_view = builder
        .with_related_view(opener.webview)
        // Hidden and unfocused until the window adopts and presents the tab.
        // Keep at least 1x1 so X11/GDK never rejects a 0x0 child window.
        .with_visible(false)
        .with_focused(false)
        .with_bounds(wry::Rect {
            size: wry::dpi::Size::Logical(wry::dpi::LogicalSize::new(1., 1.)),
            position: wry::dpi::Position::Logical(wry::dpi::LogicalPosition::new(0., 0.)),
        })
        .build_as_child(parent);
    if let Ok(ref view) = built_view {
        // `lb-wry 0.53.3`'s `new_x11` runs `set_visible(false)` before `x11` is
        // stored, leaving the child X11 window mapped until called again here.
        let _ = view.set_visible(false);
    }
    let x11_error = trap.finish();
    let view = built_view?;
    if x11_error != 0 {
        tracing::debug!(
            x11_error,
            "Rejecting popup built against a stale X11 parent"
        );
        linux::drop_webview(view, false);
        return Err(crate::Error::PopupOpener);
    }

    let webview = view.webview();
    let (close_guard, notify_close) = CloseGuard::arm(closed);
    // Keep visibility strictly governed by `Pages::present()` (which handles
    // group switching and overlay hiding) rather than showing eagerly on
    // `ready-to-show`.
    webview.connect_ready_to_show(|_| {
        tracing::trace!("Linux browser popup webview ready to show");
    });
    // Wire both `close` and `destroy`: `lb-wry`'s own `close` handler runs
    // first and destroys the widget, so `destroy` guarantees delivery even
    // when disposal stops later `close` handlers.
    let on_close = notify_close.clone();
    webview.connect_close(move |_| on_close());
    webview.connect_destroy(move |_| notify_close());

    let built = Box::new(Built {
        view: Some(view),
        close_guard: Some(close_guard),
    });
    Ok(Popup(ThreadGuard::new(built)))
}
