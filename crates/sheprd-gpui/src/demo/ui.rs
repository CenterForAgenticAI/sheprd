//! What the demo shows of itself: the strip at the foot of the demo app's
//! windows, and the menu actions that start a demo, start a fresh one, and
//! leave it.

use crate::{
    i18n::{Localize, fl},
    window::{Flash, main_window::MainWindow},
};
use gpui::{prelude::*, *};
use std::sync::atomic::{AtomicBool, Ordering};

/// The strip's height in the demo app; nothing is reserved elsewhere.
pub(crate) const HEIGHT: f32 = 24.;

/// Set while Reset starts the next demo, so a second press does nothing.
static RESETTING: AtomicBool = AtomicBool::new(false);

/// The strip's height in this app: [`HEIGHT`] in the demo, else nothing.
pub(crate) fn height() -> f32 {
    if super::active() { HEIGHT } else { 0. }
}

/// The strip that says this is a demo, with Reset and Exit; `None` outside
/// the demo.
pub(crate) fn banner() -> Option<Div> {
    super::active().then(|| {
        let resetting = RESETTING.load(Ordering::Acquire);
        div()
            .debug_selector(|| "demo-banner".into())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .px(px(12.))
            .w_full()
            .h(px(HEIGHT))
            .overflow_hidden()
            .bg(rgb(0x5b4bdb))
            .text_color(rgb(0xffffff))
            .text_size(px(12.))
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::BOLD)
                    .child(fl!("demo-banner-title")),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(fl!("demo-banner-detail")),
            )
            .child(if resetting {
                div().flex_none().child(fl!("demo-resetting"))
            } else {
                button("demo-reset", fl!("demo-reset"), |_, _, cx| reset(cx))
            })
            .child(button("demo-exit", fl!("demo-exit"), |_, _, cx| cx.quit()))
    })
}

fn button(
    id: &'static str,
    label: String,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    div().flex_none().child(
        div()
            .id(id)
            .debug_selector(move || id.into())
            .px(px(8.))
            .rounded(px(4.))
            .cursor_pointer()
            .bg(rgba(0xffffff26))
            .hover(|style| style.bg(rgba(0xffffff40)))
            .child(label)
            .on_click(on_click),
    )
}

/// The app menu's demo items, under About.
pub(crate) fn menu_items() -> Vec<MenuItem> {
    if super::active() {
        vec![
            MenuItem::action(fl!("demo-reset"), crate::actions::ResetDemo),
            MenuItem::action(fl!("demo-exit"), crate::actions::ExitDemo),
        ]
    } else {
        vec![MenuItem::action(fl!("demo-try"), crate::actions::TryDemo)]
    }
}

/// Shows `flash` in every main window.
fn flash_all(flash: &Flash, cx: &mut App) {
    for window in MainWindow::all(cx) {
        let flash = flash.clone();
        let _ = window.update(cx, |view, _, cx| view.show_flash(flash, cx));
    }
}

/// Starts a demo beside this app: says so at once, then reports whether it
/// started.
pub(crate) fn try_demo(cx: &mut App) {
    flash_all(&Flash::hint(fl!("demo-starting")), cx);
    let started =
        cx.background_spawn(async { super::home().and_then(|home| super::launch(&home)) });
    cx.spawn(async move |cx| {
        let result = started.await;
        cx.update(|cx| match result {
            Ok(_) => flash_all(&Flash::success(fl!("demo-started")), cx),
            Err(error) => {
                tracing::warn!(%error, "Could not start the demo");
                flash_all(&Flash::warning(error.localize()), cx);
            }
        });
    })
    .detach();
}

/// In the demo: starts a fresh demo, then quits this one once it has. A
/// failure keeps this demo open and says why.
pub(crate) fn reset(cx: &mut App) {
    if !super::active() || RESETTING.swap(true, Ordering::AcqRel) {
        return;
    }
    cx.refresh_windows();
    let started =
        cx.background_spawn(async { super::home().and_then(|home| super::launch(&home)) });
    cx.spawn(async move |cx| {
        let result = started.await;
        cx.update(|cx| match result {
            Ok(_) => cx.quit(),
            Err(error) => {
                tracing::warn!(%error, "Could not start a fresh demo");
                RESETTING.store(false, Ordering::Release);
                flash_all(&Flash::warning(error.localize()), cx);
                cx.refresh_windows();
            }
        });
    })
    .detach();
}
