//! Native captures of the Share this session dialog with a synthetic guest
//! preview and link-preview card; never reads a real chat or daemon.
//! `HERDR_TEST_SHARE_CARD` names the card PNG to show (a host-drawn one),
//! and with the `mockup` feature `HERDR_TEST_SHARE_CAPTURE` where to save.

use super::{PreviewState, card};
use crate::SheprdWindow;
use anyhow::{Context as _, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use gpui::{AnyWindowHandle, AsyncApp, WindowHandle, px, size};
use sheprd_remote_control::control::sharing::{
    CardImage, PreviewEntry, PreviewRole, ShareCard, ShareHistory, SharePreview,
};
use std::{path::PathBuf, time::Duration};

pub(crate) fn start(handle: WindowHandle<SheprdWindow>, cx: &mut gpui::App) {
    cx.spawn(async move |cx| match run(handle, cx).await {
        Ok(()) => {
            eprintln!("SHARE native PASS");
            std::process::exit(0);
        }
        Err(error) => {
            eprintln!("SHARE native FAIL: {error:#}");
            std::process::exit(1);
        }
    })
    .detach();
}

fn preview(png: &[u8]) -> SharePreview {
    let entry = |role, text: &str| PreviewEntry {
        role,
        text: text.into(),
    };
    SharePreview {
        entries: vec![
            entry(
                PreviewRole::User,
                // i18n: data
                "Can you wire the mailbox into the provider and add a test?",
            ),
            entry(
                PreviewRole::Agent,
                // i18n: data
                "Now wiring the mailbox into the provider: it writes the current edit there and answers the inbox on each tick.",
            ),
            entry(
                PreviewRole::Tool,
                // i18n: data
                "Run cargo test -p moonframe-edits: test result: ok. 7 passed",
            ),
        ],
        truncated: false,
        total_entries: 3,
        card: Some(CardImage {
            png: STANDARD.encode(png),
            width: 1200,
            height: 630,
            token: String::new(),
        }),
    }
}

async fn run(handle: WindowHandle<SheprdWindow>, cx: &mut AsyncApp) -> Result<()> {
    let path = std::env::var_os("HERDR_TEST_SHARE_CARD").context("HERDR_TEST_SHARE_CARD")?;
    let png = std::fs::read(&path).context("read the card PNG")?;
    for (theme, label, history) in [
        // i18n: data
        ("Catppuccin Mocha", "dark", ShareHistory::All),
        // i18n: data
        ("Catppuccin Latte", "light", ShareHistory::FromNow),
    ] {
        let preview = preview(&png);
        handle.update(cx, |view, window, cx| -> Result<()> {
            view.config.theme = theme.into();
            view.theme = view.config.theme(label == "light")?;
            view.dismiss_menu(window, cx);
            window.resize(size(px(1100.), px(900.)));
            ensure!(
                view.open_share_session("w1:p1".into(), "Claude".into(), window, cx),
                "the share dialog did not open"
            );
            let dialog = view.menu.remote_share.as_mut().context("no share dialog")?;
            // Stop the daemon probe from replacing the synthetic state.
            dialog._probe_task = None;
            dialog._relay_info_task = None;
            dialog._list_task = None;
            dialog._preview_task = None;
            dialog.enabled = true;
            dialog.relays = vec!["https://147-182-245-29.sslip.io".into()];
            dialog.history = history;
            // The light capture shows a custom length with its stepper.
            if history == ShareHistory::FromNow {
                dialog.custom_lifetime = true;
                dialog.lifetime_secs = 150 * 60;
            }
            dialog.card = ShareCard::Transcript;
            dialog.card_image = card::decode(&preview);
            ensure!(dialog.card_image.is_some(), "the card PNG did not decode");
            dialog.preview = PreviewState::Ready(preview);
            cx.notify();
            Ok(())
        })??;
        capture(handle, label, cx).await?;
    }
    Ok(())
}

async fn capture(handle: WindowHandle<SheprdWindow>, label: &str, cx: &mut AsyncApp) -> Result<()> {
    cx.background_executor()
        .timer(Duration::from_millis(400))
        .await;
    AnyWindowHandle::from(handle).update(cx, |_, window, cx| {
        window.draw(cx).clear(cx);
        window.refresh();
    })?;
    cx.background_executor()
        .timer(Duration::from_millis(250))
        .await;
    #[cfg(feature = "mockup")]
    if let Some(path) = std::env::var_os("HERDR_TEST_SHARE_CAPTURE") {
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
                    .with_context(|| format!("save native share capture {}", path.display()))
            })
            .await?;
    }
    #[cfg(not(feature = "mockup"))]
    let _ = (label, PathBuf::new());
    Ok(())
}
