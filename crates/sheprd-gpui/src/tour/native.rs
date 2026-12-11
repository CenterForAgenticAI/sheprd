//! The welcome tour in a real window, over the sidebar fixture: the deck in
//! dark and light, a spotlight, and a narrow window. With the `mockup`
//! feature and `HERDR_TEST_TOUR_CAPTURE` set, each state is saved as a PNG
//! beside that path. It starts no daemon and reads no person's data.
use super::{Chapter, Spot, Stage};
use crate::SheprdWindow;
#[cfg(feature = "mockup")]
use anyhow::Context as _;
use anyhow::{Result, ensure};
use gpui::{AnyWindowHandle, AsyncApp, WindowHandle, px, size};
#[cfg(feature = "mockup")]
use std::path::PathBuf;
use std::time::Duration;

pub(crate) fn start(handle: WindowHandle<SheprdWindow>, cx: &mut gpui::App) {
    cx.spawn(async move |cx| match run(handle, cx).await {
        Ok(()) => {
            eprintln!("TOUR native PASS");
            std::process::exit(0);
        }
        Err(error) => {
            eprintln!("TOUR native FAIL: {error:#}");
            std::process::exit(1);
        }
    })
    .detach();
}

/// One state to show: the theme, the window's size, the chapter, and
/// whether its part of the window is lit.
struct Shot {
    label: &'static str,
    theme: &'static str,
    light: bool,
    size: (f32, f32),
    chapter: Chapter,
    spot: bool,
}

const DARK: &str = "Catppuccin Mocha"; // i18n: data
const LIGHT: &str = "Catppuccin Latte"; // i18n: data

const SHOTS: &[Shot] = &[
    Shot {
        label: "deck-dark",
        theme: DARK,
        light: false,
        size: (1280., 800.),
        chapter: Chapter::Chats,
        spot: false,
    },
    Shot {
        label: "deck-light",
        theme: LIGHT,
        light: true,
        size: (1280., 800.),
        chapter: Chapter::Chats,
        spot: false,
    },
    Shot {
        label: "spot-dark",
        theme: DARK,
        light: false,
        size: (1280., 800.),
        chapter: Chapter::Workspaces,
        spot: true,
    },
    Shot {
        label: "spot-light",
        theme: LIGHT,
        light: true,
        size: (1280., 800.),
        chapter: Chapter::Workspaces,
        spot: true,
    },
    Shot {
        label: "narrow",
        theme: DARK,
        light: false,
        size: (640., 740.),
        chapter: Chapter::Welcome,
        spot: false,
    },
];

async fn run(handle: WindowHandle<SheprdWindow>, cx: &mut AsyncApp) -> Result<()> {
    for shot in SHOTS {
        handle.update(cx, |view, window, cx| -> Result<()> {
            view.config.features.onboarding_tour = true;
            view.config.theme = shot.theme.into();
            view.theme = view.config.theme(shot.light)?;
            view.config.sidebar_style.activity_bar = true;
            window.resize(size(px(shot.size.0), px(shot.size.1)));
            ensure!(
                view.open_tour(shot.chapter, window, cx),
                "the tour did not open"
            );
            cx.notify();
            Ok(())
        })??;
        // The spotlight reads where the window was laid out, so it is lit
        // once a frame has drawn it.
        settle(handle, cx).await?;
        if shot.spot {
            handle.update(cx, |view, _, cx| {
                view.tour.show_me();
                cx.notify();
            })?;
            settle(handle, cx).await?;
            settle(handle, cx).await?;
            let stage = handle.update(cx, |view, _, _| view.tour.stage())?;
            ensure!(
                stage == Some(Stage::Spot(shot.chapter, Spot::Sidebar)),
                "{}: the sidebar is not lit: {stage:?}",
                shot.label
            );
        }
        capture(handle, shot.label, cx).await?;
        handle.update(cx, |view, window, cx| view.close_tour(window, cx))?;
        settle(handle, cx).await?;
    }
    Ok(())
}

/// Draws the window and waits past the tour's fade.
async fn settle(handle: WindowHandle<SheprdWindow>, cx: &mut AsyncApp) -> Result<()> {
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    AnyWindowHandle::from(handle).update(cx, |_, window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    })?;
    Ok(())
}

async fn capture(handle: WindowHandle<SheprdWindow>, label: &str, cx: &mut AsyncApp) -> Result<()> {
    let drawn = handle.update(cx, |view, _, _| view.tour_drawn())?;
    ensure!(drawn, "{label}: the tour is not drawn");
    #[cfg(feature = "mockup")]
    if let Some(path) = std::env::var_os("HERDR_TEST_TOUR_CAPTURE") {
        let path = PathBuf::from(path).with_extension(format!("{label}.png"));
        ensure!(path.is_absolute(), "capture destination must be absolute");
        let image =
            AnyWindowHandle::from(handle).update(cx, |_, window, _| window.render_to_image())??;
        cx.background_executor()
            .spawn(async move {
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                image
                    .save(&path)
                    .with_context(|| format!("save native tour capture {}", path.display()))
            })
            .await?;
    }
    #[cfg(not(feature = "mockup"))]
    let _ = label;
    Ok(())
}
