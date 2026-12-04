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

/// Every layout draws reported progress inside the space's own row, its own
/// way, without changing the row's height, and drops it once cleared.
#[gpui::test]
fn each_layout_draws_a_spaces_progress_inside_its_row(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.live.snapshot = Some(Arc::new(snapshot(6)));
        view.endpoints[0].live = view.live.clone();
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
            let context = format!("{mode} at {width}px");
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
            let amount = cx.debug_bounds("progress-amount-herdr").unwrap();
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
            assert!(probes.contains_key("15%"), "{context}");
            // A two-line row shows the label where the branch was.
            let two_lines = match mode {
                LayoutMode::Classic { .. } => {
                    crate::sidebar::SidebarMetrics::for_mode(mode).workspace_details
                }
                LayoutMode::Orca => true,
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
