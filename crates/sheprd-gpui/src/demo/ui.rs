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

/// The strip's height in this app: [`HEIGHT`] in the demo (unless `--bare`),
/// else nothing.
pub(crate) fn height() -> f32 {
    if super::active() && !super::bare() {
        HEIGHT
    } else {
        0.
    }
}

/// The strip that says this is a demo, with Journal, Reset and Exit; `None`
/// outside the demo or when `--bare` hides it for captures.
pub(crate) fn banner() -> Option<Div> {
    (super::active() && !super::bare()).then(|| {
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
            .child(div().flex_none().font_weight(FontWeight::BOLD).child(fl!(
                "demo-banner-title",
                preset = preset_name(super::preset().unwrap_or_default())
            )))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(fl!("demo-banner-detail")),
            )
            .child(button(
                "demo-journal",
                fl!("demo-journal-button"),
                |_, window, cx| {
                    window.dispatch_action(
                        Box::new(crate::RunCommand {
                            command: crate::controls::Command::DemoJournal,
                        }),
                        cx,
                    );
                },
            ))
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

/// The app menu's demo items, under About: in the demo, starting over and
/// leaving; elsewhere, Try the Demo with a preset to pick.
pub(crate) fn menu_items() -> Vec<MenuItem> {
    if super::active() {
        return vec![
            MenuItem::action(
                fl!("demo-journal-menu"),
                crate::RunCommand {
                    command: crate::controls::Command::DemoJournal,
                },
            ),
            MenuItem::action(fl!("demo-reset"), crate::actions::ResetDemo),
            MenuItem::action(fl!("demo-exit"), crate::actions::ExitDemo),
        ];
    }
    let presets = sheprd_demo::Preset::ALL
        .into_iter()
        .map(|preset| MenuItem::action(preset_label(preset), crate::actions::TryDemo { preset }));
    vec![MenuItem::submenu(Menu::new(fl!("demo-try")).items(presets))]
}

/// A preset's name, as the banner shows it.
pub(crate) fn preset_name(preset: sheprd_demo::Preset) -> String {
    match preset {
        sheprd_demo::Preset::Starter => fl!("demo-preset-starter"),
        sheprd_demo::Preset::Team => fl!("demo-preset-team"),
        sheprd_demo::Preset::Warrior => fl!("demo-preset-warrior"),
        sheprd_demo::Preset::Stress => fl!("demo-preset-stress"),
    }
}

/// A preset's menu item: its name and what it shows.
fn preset_label(preset: sheprd_demo::Preset) -> String {
    match preset {
        sheprd_demo::Preset::Starter => fl!("demo-preset-starter-item"),
        sheprd_demo::Preset::Team => fl!("demo-preset-team-item"),
        sheprd_demo::Preset::Warrior => fl!("demo-preset-warrior-item"),
        sheprd_demo::Preset::Stress => fl!("demo-preset-stress-item"),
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
pub(crate) fn try_demo(preset: sheprd_demo::Preset, cx: &mut App) {
    flash_all(&Flash::hint(fl!("demo-starting")), cx);
    let started = cx.background_spawn(async move {
        super::home().and_then(|home| super::launch(&home, preset, None))
    });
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
    let options = super::launch_options().cloned().unwrap_or_default();
    // A fresh demo shows on phones as this one did.
    let phone = super::current().and_then(super::Profile::phone);
    let started = cx.background_spawn(async move {
        super::home().and_then(|home| super::launch_with(&home, &options, phone, None))
    });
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
