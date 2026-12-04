use super::*;
use crate::{
    config::LayoutMode,
    control::protocol::work::{Progress, ProgressState},
    space_progress::SpaceProgress,
};

fn report(cx: &mut gpui::VisualTestContext, progress: Option<Progress>) {
    cx.update(|_, cx| {
        SpaceProgress::update(cx, |all| {
            all.set(
                crate::endpoint::LOCAL,
                "w0",
                progress,
                std::time::Instant::now(),
            )
        });
    });
    cx.run_until_parked();
}

fn inside(outer: Bounds<Pixels>, inner: Bounds<Pixels>) -> bool {
    inner.left() >= outer.left()
        && inner.right() <= outer.right()
        && inner.top() >= outer.top()
        && inner.bottom() <= outer.bottom()
}

/// How the sidebar is set up around the space that reports.
#[derive(Clone, Copy, Debug)]
enum Fixture {
    /// Each layout's own rows.
    Plain,
    /// Rows the sidebar config defines, which carry their own status word.
    Configured,
    /// A space with no branch, so Orca's card has no meta line.
    NoBranch,
}

/// Every layout draws reported progress inside the space's own row, its own
/// way, without changing the row's height, and drops it once cleared.
#[gpui::test]
fn each_layout_draws_a_spaces_progress_inside_its_row(cx: &mut gpui::TestAppContext) {
    for fixture in [Fixture::Plain, Fixture::Configured, Fixture::NoBranch] {
        check(fixture, cx);
    }
}

fn check(fixture: Fixture, cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        let mut snapshot = snapshot(6);
        if let Fixture::NoBranch = fixture {
            snapshot.workspaces[0].branch = None;
        }
        view.live.snapshot = Some(Arc::new(snapshot));
        view.endpoints[0].live = view.live.clone();
        if let Fixture::Configured = fixture {
            view.config.usage.inline = true;
            view.config.sidebar_layout = toml::from_str(
                r#"
                [spaces]
                rows = [["workspace"], ["state_text"], ["branch"]]
            "#,
            )
            .unwrap();
        }
        view
    });
    cx.simulate_resize(size(px(800.), px(900.)));
    cx.run_until_parked();
    let running = Progress {
        state: ProgressState::Running { percent: 15 },
        label: Some("Running tests".into()),
    };
    for mode in LayoutMode::ALL
        .into_iter()
        .filter(|mode| mode.lists_workspaces())
    {
        for width in [160., 260.] {
            view.update(cx, |view, cx| {
                view.config.layout.mode = mode;
                view.sidebar_width = Some(width);
                cx.notify();
            });
            report(cx, None);
            cx.update(|window, cx| full_draw(window, cx).clear(cx));
            let context = format!("{fixture:?}: {mode} at {width}px");
            let plain = cx.debug_bounds("row-herdr").unwrap();
            assert!(
                cx.debug_bounds("progress-amount-herdr").is_none(),
                "{context}"
            );
            report(cx, Some(running.clone()));
            cx.update(|window, cx| {
                cx.default_global::<TextProbes>().0.clear();
                full_draw(window, cx).clear(cx);
            });
            let row = cx.debug_bounds("row-herdr").unwrap();
            assert_eq!(row.size.height, plain.size.height, "{context}");
            let amount = cx
                .debug_bounds("progress-amount-herdr")
                .unwrap_or_else(|| panic!("{context}: no amount"));
            assert!(inside(row, amount), "{context}: {amount:?} outside {row:?}");
            let piece = match mode {
                LayoutMode::Minimal => "progress-wash-herdr",
                LayoutMode::Superset => "progress-ring-herdr",
                _ => "progress-bar-herdr",
            };
            let piece = cx
                .debug_bounds(piece)
                .unwrap_or_else(|| panic!("{context}: no {piece}"));
            assert!(inside(row, piece), "{context}: {piece:?} outside {row:?}");
            assert!(piece.size.width > px(0.), "{context}");
            let probes = cx.update(|_, cx| cx.global::<TextProbes>().0.clone());
            // The amount is drawn at the size it was measured at, so none
            // of it is clipped.
            let (bounds, _, glyphs) = probes
                .get("15%")
                .unwrap_or_else(|| panic!("{context}: no 15%"));
            assert!(
                *glyphs <= bounds.size.width + px(1.),
                "{context}: 15% overflows {bounds:?} with {glyphs:?}"
            );
            // A plain two-line row shows the label where the branch was.
            let two_lines = match (fixture, mode) {
                (Fixture::Plain, LayoutMode::Classic { .. }) => {
                    crate::sidebar::SidebarMetrics::for_mode(mode).workspace_details
                }
                (Fixture::Plain, LayoutMode::Orca) => true,
                _ => false,
            };
            if two_lines {
                assert!(probes.contains_key("Running tests"), "{context}");
            }
        }
    }
    report(cx, None);
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    assert!(cx.debug_bounds("progress-amount-herdr").is_none());
}
