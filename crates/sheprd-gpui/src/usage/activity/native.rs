//! Native captures of the Cost and Tokens pages with a made-up summary;
//! never reads a person's sessions. `HERDR_TEST_USAGE_ONLY=1` runs it from
//! `--sidebar-test`; `HERDR_TEST_USAGE_CAPTURE=/abs/path` saves each frame
//! (with the `mockup` feature). The You page's captures follow.

use crate::{SheprdWindow, capacity::Page, sidebar::ActivityPanel};
use anyhow::{Result, ensure};
use gpui::{AnyWindowHandle, App, AsyncApp, WindowHandle, px, size};
use sheprd_traces::usage::{
    Tokens,
    price::Cost,
    summary::{AgentPoint, Machine, Query, Range, Share, Summary, TopSession},
};
use std::{sync::Arc, time::Duration};

pub(crate) fn start(handle: WindowHandle<SheprdWindow>, cx: &mut App) {
    cx.spawn(async move |cx| match run(handle, cx).await {
        Ok(()) => {
            eprintln!("USAGE native PASS");
            std::process::exit(0);
        }
        Err(error) => {
            eprintln!("USAGE native FAIL: {error:#}");
            std::process::exit(1);
        }
    })
    .detach();
}

async fn run(handle: WindowHandle<SheprdWindow>, cx: &mut AsyncApp) -> Result<()> {
    let summary = Arc::new(summary());
    // i18n: data
    for (theme, label, page, width) in [
        ("Catppuccin Mocha", "dark", Page::Cost, 1400.), // i18n: data
        ("Catppuccin Mocha", "dark", Page::Tokens, 1400.), // i18n: data
        ("Catppuccin Latte", "light", Page::Cost, 1400.), // i18n: data
        ("Catppuccin Mocha", "dark", Page::Cost, 900.),  // i18n: data
    ] {
        let summary = summary.clone();
        handle.update(cx, |view, window, cx| -> Result<()> {
            view.config.theme = theme.into();
            view.theme = view.config.theme(label == "light")?;
            view.config.sidebar_style.activity_bar = true;
            view.activity.panel = ActivityPanel::Usage;
            view.machines.view.page = page;
            view.usage_activity.fixture(summary, Range::Month);
            view.usage_activity.hovered = Some(26);
            window.resize(size(px(width), px(1500.)));
            cx.notify();
            Ok(())
        })??;
        let name = match page {
            Page::Tokens => "tokens",
            _ => "cost",
        };
        capture(handle, &format!("{name}-{label}-{width}"), cx).await?;
    }
    crate::usage::you::native::run(handle, cx, capture).await
}

async fn capture(handle: WindowHandle<SheprdWindow>, label: &str, cx: &mut AsyncApp) -> Result<()> {
    cx.background_executor()
        .timer(Duration::from_millis(250))
        .await;
    AnyWindowHandle::from(handle).update(cx, |root, window, cx| -> Result<()> {
        let view = root
            .downcast::<SheprdWindow>()
            .map_err(|_| anyhow::anyhow!("unexpected root"))?;
        ensure!(view.read(cx).activity_section() == Some(ActivityPanel::Usage));
        ensure!(view.read(cx).usage_activity_shown() || view.read(cx).usage_you_shown());
        window.draw(cx).clear(cx);
        window.refresh();
        Ok(())
    })??;
    cx.background_executor()
        .timer(Duration::from_millis(250))
        .await;
    #[cfg(feature = "mockup")]
    if let Some(path) = std::env::var_os("HERDR_TEST_USAGE_CAPTURE") {
        use anyhow::Context as _;
        let path = std::path::PathBuf::from(path).with_extension(format!("{label}.png"));
        ensure!(path.is_absolute(), "capture destination must be absolute");
        let image =
            AnyWindowHandle::from(handle).update(cx, |_, window, _| window.render_to_image())??;
        cx.background_executor()
            .spawn(async move { image.save(&path).context("save native Usage capture") })
            .await?;
    }
    #[cfg(not(feature = "mockup"))]
    let _ = label;
    Ok(())
}

fn share(key: &str, agent: Option<&str>, tokens: f64, cost: f64, priced: bool) -> Share {
    Share {
        key: key.into(),
        label: key.into(),
        agent: agent.map(Into::into),
        tokens: tokens as i64,
        cost,
        priced,
    }
}

/// Thirty days of made-up use by three agents across four machines.
fn summary() -> Summary {
    let now = chrono::Utc::now().timestamp_millis();
    let offset = i64::from(chrono::Local::now().offset().local_minus_utc()) * 1000;
    let mut summary = Summary::empty(&Query::ending(Range::Month, now, offset, None));
    let mut seed = 7u64;
    let mut random = move || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) as f64 / f64::from(u32::MAX >> 1)
    };
    let (mut claude, mut codex, mut pi) = (0., 0., 0.);
    for (index, point) in summary.series.iter_mut().enumerate() {
        let growth = 0.4 + index as f64 / 30.;
        let day = [
            ("claude", growth * (0.2 + random()) * 9e8, 0.37e-6),
            ("codex", (0.1 + random()) * 6e7, 0.99e-6),
            ("pi", if index > 20 { random() * 3e7 } else { 0. }, 0.),
        ];
        for (agent, tokens, rate) in day {
            match agent {
                "claude" => claude += tokens,
                "codex" => codex += tokens,
                _ => pi += tokens,
            }
            if tokens > 0. {
                point.agents.push(AgentPoint {
                    agent: agent.into(),
                    tokens: tokens as i64,
                    cost: tokens * rate,
                });
            }
        }
    }
    let processed = claude + codex + pi;
    let cost = claude * 0.37e-6 + codex * 0.99e-6;
    let totals = &mut summary.totals;
    totals.tokens = Tokens {
        input: (processed * 0.0002) as i64,
        cache_write_5m: (processed * 0.004) as i64,
        cache_write_1h: (processed * 0.011) as i64,
        cache_read: (processed * 0.9818) as i64,
        output: (processed * 0.0028) as i64,
        reasoning: (processed * 0.0007) as i64,
    };
    totals.processed = processed as i64;
    totals.cost = Cost {
        input: cost * 0.02,
        cache_write: cost * 0.27,
        cache_read: cost * 0.52,
        output: cost * 0.19,
    };
    totals.fast_cost = cost * 0.06;
    totals.fast_premium = cost * 0.03;
    totals.cache_savings = cost * 9.4;
    totals.unpriced = pi as i64;
    totals.sessions = 486;
    totals.active = 30;
    summary.previous.processed = (processed * 0.71) as i64;
    summary.previous.cost.output = cost * 0.74;
    summary.agents = vec![
        share("claude", None, claude, claude * 0.37e-6, true),
        share("codex", None, codex, codex * 0.99e-6, true),
        share("pi", None, pi, 0., false),
    ];
    summary.models = vec![
        share(
            "claude-opus-5-5",
            Some("claude"),
            claude * 0.83,
            claude * 0.83 * 0.36e-6,
            true,
        ),
        share(
            "claude-fable-5-2",
            Some("claude"),
            claude * 0.12,
            claude * 0.12 * 0.44e-6,
            true,
        ),
        share("gpt-6.2-astra", Some("codex"), codex, codex * 0.99e-6, true),
        share(
            "claude-haiku-5-5",
            Some("claude"),
            claude * 0.05,
            claude * 0.05 * 0.02e-6,
            true,
        ),
        share("qwen3-coder", Some("pi"), pi, 0., false),
    ];
    let machines = [
        ("studio", 0.58),
        ("m4-pro-1", 0.17),
        ("m4-pro-2", 0.15),
        ("m4-16gb-1", 0.10),
    ];
    summary.hosts = machines
        .iter()
        .map(|(name, part)| share(name, None, processed * part, cost * part, true))
        .collect();
    summary.machines = machines
        .iter()
        .map(|(name, _)| Machine {
            id: (*name).into(),
            label: (*name).into(),
        })
        .collect();
    let projects = [
        ("web-app", 0.46),
        ("api", 0.21),
        ("mobile", 0.14),
        ("infra", 0.11),
        ("docs", 0.08),
    ];
    summary.projects = projects
        .iter()
        .map(|(name, part)| share(name, None, processed * part, cost * part, true))
        .collect();
    let titles = [
        ("Split the usage worker per host", "api", 0.011), // i18n: data
        ("Cache the dashboard queries", "web-app", 0.008), // i18n: data
        ("Fix login redirects on Safari", "web-app", 0.006), // i18n: data
        ("Migrate the billing tables", "infra", 0.004),    // i18n: data
    ];
    summary.sessions = titles
        .iter()
        .enumerate()
        .map(|(index, (title, project, part))| TopSession {
            id: format!("session-{index}"),
            title: Some((*title).into()),
            agent: if index == 2 { "codex" } else { "claude" }.into(),
            host: "studio".into(),
            project: Some((*project).into()),
            started_at: None,
            updated_at: None,
            tokens: (processed * part) as i64,
            cost: cost * part,
        })
        .collect();
    summary
}
