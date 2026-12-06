use super::*;
use crate::{
    control::protocol::work::{Progress, ProgressState},
    space_progress::SpaceProgress,
};

/// The folded rail rings a space's status dot while an agent reports
/// progress on it, within the space's own row.
#[gpui::test]
fn the_rail_rings_a_spaces_dot_while_work_runs(cx: &mut TestAppContext) {
    let (view, cx) = rail_window(cx, 1);
    assert!(
        cx.debug_bounds("progress-ring-rail-workspace-local-w0")
            .is_none()
    );
    view.update(cx, |_, cx| {
        SpaceProgress::update(cx, |all| {
            all.set(
                crate::endpoint::LOCAL,
                "w0",
                Some(Progress {
                    state: ProgressState::Running { percent: 15 },
                    label: None,
                }),
                std::time::Instant::now(),
            )
        });
    });
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    let ring = placed(cx, "progress-ring-rail-workspace-local-w0");
    let row = placed(cx, "highlight-rail-workspace-local-w0");
    let rail = placed(cx, "sidebar-rail");
    assert!(contains(row, ring), "{ring:?} outside {row:?}");
    assert!(contains(rail, ring), "{ring:?} outside the rail");
    assert!(
        cx.debug_bounds("progress-ring-rail-workspace-local-w1")
            .is_none()
    );
}
