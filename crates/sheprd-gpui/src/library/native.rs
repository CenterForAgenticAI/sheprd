//! Native captures of the Library with made-up items; never reads a
//! person's own.
use super::{model, service::Service};
use crate::{SheprdWindow, sidebar::ActivityPanel};
use anyhow::{Context as _, Result, ensure};
use gpui::{AnyWindowHandle, AsyncApp, WindowHandle, px, size};
use sheprd_library::{Filter, Host, Library};
use std::{collections::HashMap, path::Path, time::Duration};

pub(crate) fn start(handle: WindowHandle<SheprdWindow>, cx: &mut gpui::App) {
    cx.spawn(async move |cx| match run(handle, cx).await {
        Ok(()) => {
            eprintln!("LIBRARY native PASS");
            std::process::exit(0);
        }
        Err(error) => {
            eprintln!("LIBRARY native FAIL: {error:#}");
            std::process::exit(1);
        }
    })
    .detach();
}

fn seed(path: &Path) -> Result<()> {
    let mut library = Library::open(path)?;
    let projects = ["storefront".to_owned(), "relay".to_owned()];
    for (index, new) in super::sample::items(&projects).into_iter().enumerate() {
        // i18n: data
        let label = ["m4max", "studio", "framework"][index % 3];
        let host = Host {
            id: label.into(),
            label: label.into(),
        };
        library.record(&host, new)?;
    }
    Ok(())
}

async fn run(handle: WindowHandle<SheprdWindow>, cx: &mut AsyncApp) -> Result<()> {
    let dir = std::env::temp_dir().join(format!("sheprd-library-{}", std::process::id()));
    let path = dir.join("library").join("library.sqlite3");
    let result = shown(handle, &path, cx).await;
    std::fs::remove_dir_all(&dir).context("remove the sample library")?;
    result
}

async fn shown(handle: WindowHandle<SheprdWindow>, path: &Path, cx: &mut AsyncApp) -> Result<()> {
    seed(path)?;
    cx.update(|cx| cx.set_global(Service::new(path.to_owned())));
    let hold = std::env::var("HERDR_TEST_LIBRARY_HOLD")
        .ok()
        .and_then(|seconds| seconds.parse().ok())
        .unwrap_or(0);
    // i18n: data
    for (theme, light, width) in [
        ("Catppuccin Mocha", false, 1280.), // i18n: data
        ("Catppuccin Latte", true, 1280.),  // i18n: data
        ("Catppuccin Mocha", false, 640.),  // i18n: data
        ("Catppuccin Mocha", false, 900.),  // i18n: data
    ] {
        let loaded = model::read(path, &Filter::default(), model::PAGE, &HashMap::new())?;
        handle.update(cx, |view, window, cx| -> Result<()> {
            view.config.theme = theme.into();
            view.theme = view.config.theme(light)?;
            view.config.sidebar_style.activity_bar = true;
            view.show_activity_panel(ActivityPanel::Library, window, cx);
            view.ensure_library_page(cx);
            view.show_library(loaded, cx);
            if width == 900. {
                view.ask_to_purge_library(window, cx);
            }
            window.resize(size(px(width), px(800.)));
            cx.notify();
            Ok(())
        })??;
        cx.background_executor()
            .timer(Duration::from_millis(600))
            .await;
        AnyWindowHandle::from(handle).update(cx, |root, window, cx| -> Result<()> {
            let view = root
                .downcast::<SheprdWindow>()
                .map_err(|_| anyhow::anyhow!("unexpected root"))?;
            ensure!(view.read(cx).activity_section() == Some(ActivityPanel::Library));
            window.draw(cx).clear(cx);
            window.refresh();
            Ok(())
        })??;
        eprintln!("LIBRARY shown {theme} {width}");
        // Time for a screenshot from outside, where the window cannot
        // capture itself.
        cx.background_executor()
            .timer(Duration::from_secs(hold))
            .await;
    }
    Ok(())
}
