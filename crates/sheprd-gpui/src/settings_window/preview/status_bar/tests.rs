#![allow(clippy::unwrap_used)]

use crate::config::status_bar::{Button, Detail};
use crate::settings_window::{Section, tests::skill_fixture};
use gpui::{TestAppContext, VisualTestContext, px, size};

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
}

/// Each Status bar switch and style shows in the preview's bar as it is made.
#[gpui::test]
fn the_preview_bar_follows_the_status_bar_settings(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    view.update(cx, |view, _| view.section = Section::StatusBar);
    cx.simulate_resize(size(px(1400.), px(1200.)));
    draw(cx);
    assert!(cx.debug_bounds("preview-status-bar").is_some());
    // Theme and Shortcuts are hidden by default; the rest shows.
    for id in ["preview-status-theme", "preview-status-shortcuts"] {
        assert!(cx.debug_bounds(id).is_none(), "{id}");
    }
    for id in [
        "preview-status-device-tags",
        "preview-status-hosts",
        "preview-status-keep-awake",
        "preview-status-report-issue",
    ] {
        assert!(cx.debug_bounds(id).is_some(), "{id}");
    }

    view.update(cx, |view, cx| {
        let bar = &mut view.config.status_bar;
        bar.theme = Button::Label;
        bar.shortcuts = Button::Icon;
        bar.report_issue = Button::Hidden;
        bar.device_tags = false;
        bar.hosts = false;
        view.config.show_system_load = true;
        cx.notify();
    });
    draw(cx);
    let theme = cx.debug_bounds("preview-status-theme").unwrap();
    let shortcuts = cx.debug_bounds("preview-status-shortcuts").unwrap();
    assert!(
        shortcuts.size.width < theme.size.width,
        "an icon alone is narrower"
    );
    for id in [
        "preview-status-report-issue",
        "preview-status-device-tags",
        "preview-status-hosts",
    ] {
        assert!(cx.debug_bounds(id).is_none(), "{id}");
    }

    let detailed = cx.debug_bounds("preview-status-system-load").unwrap();
    view.update(cx, |view, cx| {
        view.config.status_bar.system_load = Detail::Compact;
        cx.notify();
    });
    draw(cx);
    let compact = cx.debug_bounds("preview-status-system-load").unwrap();
    assert!(
        compact.size.width < detailed.size.width,
        "Compact drops the meter"
    );

    view.update(cx, |view, cx| {
        view.config.status_bar.show = false;
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("preview-status-bar").is_none());
}

/// With every item on, the bar wraps instead of clipping any of them.
#[gpui::test]
fn a_full_preview_bar_clips_nothing(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    view.update(cx, |view, _| {
        view.section = Section::StatusBar;
        let config = &mut view.config;
        config.usage.show = true;
        config.show_system_load = true;
        config.show_gpu_load = true;
        config.show_disk_space = true;
        config.show_network_quality = true;
        config.status_bar.theme = Button::Label;
        config.status_bar.shortcuts = Button::Label;
    });
    for width in [700., 960.] {
        cx.simulate_resize(size(px(width), px(1200.)));
        draw(cx);
        let bar = cx.debug_bounds("preview-status-bar").unwrap();
        for id in [
            "preview-status-usage",
            "preview-status-device-tags",
            "preview-status-system-load",
            "preview-status-gpu",
            "preview-status-disk",
            "preview-status-network",
            "preview-status-hosts",
            "preview-status-keep-awake",
            "preview-status-theme",
            "preview-status-shortcuts",
            "preview-status-report-issue",
        ] {
            let item = cx.debug_bounds(id).unwrap();
            assert!(
                item.left() >= bar.left()
                    && item.right() <= bar.right()
                    && item.top() >= bar.top()
                    && item.bottom() <= bar.bottom(),
                "{id} at {width}: {item:?} in {bar:?}"
            );
        }
    }
}

/// The readings keep every part the real bar draws, in both details.
#[gpui::test]
fn the_preview_readings_keep_the_real_bars_parts(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    cx.simulate_resize(size(px(1400.), px(1200.)));
    let ids = [
        "preview-status-usage",
        "preview-status-system-load",
        "preview-status-gpu",
        "preview-status-disk",
    ];
    let mut widths = Vec::new();
    for detail in [Detail::Detailed, Detail::Compact] {
        view.update(cx, |view, cx| {
            view.section = Section::StatusBar;
            let config = &mut view.config;
            config.usage.show = true;
            config.show_system_load = true;
            config.show_gpu_load = true;
            config.show_disk_space = true;
            let bar = &mut config.status_bar;
            bar.usage = detail;
            bar.system_load = detail;
            bar.gpu_detail = detail;
            bar.disk_detail = detail;
            cx.notify();
        });
        draw(cx);
        for part in [
            "system-load-cpu",
            "system-load-memory",
            "system-load-gpu",
            "system-load-vram",
            "system-load-disk",
            "system-load-disk-free",
        ] {
            assert!(cx.debug_bounds(part).is_some(), "{part} in {detail:?}");
        }
        widths.push(ids.map(|id| cx.debug_bounds(id).unwrap().size.width));
    }
    for (index, id) in ids.into_iter().enumerate() {
        assert!(widths[1][index] < widths[0][index], "{id} shrinks");
    }
}
