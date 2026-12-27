use super::*;
use core::prelude::v1::test;
use gpui::TestAppContext;

#[test]
fn the_filled_share_follows_the_state() {
    assert_eq!(span(ProgressState::Running { percent: 15 }), (0., 0.15));
    assert_eq!(span(ProgressState::Running { percent: 0 }), (0., 0.));
    assert_eq!(span(ProgressState::Done), (0., 1.));
    assert_eq!(
        span(ProgressState::Failed { percent: Some(42) }),
        (0., 0.42)
    );
    assert_eq!(span(ProgressState::Failed { percent: None }), (0., 0.));
    // A percent the app refused never reaches a row, but a bad one still
    // stays inside its track.
    assert_eq!(span(ProgressState::Running { percent: 250 }), (0., 1.));
    let (start, share) = span(ProgressState::Busy);
    assert!(start > 0. && start + share < 1.);
}

#[test]
fn the_amount_names_the_percent_or_marks_the_state() {
    assert_eq!(amount(ProgressState::Running { percent: 15 }), "15%");
    assert_eq!(amount(ProgressState::Running { percent: 100 }), "100%");
    assert_eq!(amount(ProgressState::Busy), "…");
    assert_eq!(amount(ProgressState::Done), "✓");
    assert_eq!(amount(ProgressState::Failed { percent: Some(42) }), "✕");
}

#[test]
fn a_tooltip_names_the_amount_after_the_status() {
    let running = Some(ProgressState::Running { percent: 15 });
    assert_eq!(
        worded(Some("Working".into()), running).as_deref(),
        Some("Working · 15%")
    );
    assert_eq!(worded(None, running).as_deref(), Some("15%"));
    assert_eq!(worded(Some("Idle".into()), None).as_deref(), Some("Idle"));
    assert_eq!(worded(None, None), None);
}

/// Busy work's segment sweeps the whole track and back without leaving it,
/// and rests, as under Reduce Motion, where a still busy bar draws it.
#[test]
fn a_busy_segment_sweeps_the_track_from_where_it_rests() {
    let (rest, share) = span(ProgressState::Busy);
    assert!((sweep(0.) - rest).abs() < f32::EPSILON);
    let starts: Vec<f32> = (0..=100).map(|step| sweep(step as f32 / 100.)).collect();
    assert!(
        starts
            .iter()
            .all(|start| *start >= -1e-4 && start + share <= 1. + 1e-4)
    );
    let least = starts.iter().copied().fold(f32::MAX, f32::min);
    let most = starts.iter().copied().fold(f32::MIN, f32::max);
    assert!(least < 0.01 && most + share > 0.99, "{least}..{most}");
}

#[test]
fn a_busy_ring_turns_within_one_round() {
    let turn = turned();
    assert!((0. ..1.).contains(&turn));
}

/// On a 250 Hz display for 200 ms, a mark moves at the shared rate, not once
/// for each of the 50 frames.
#[gpui::test]
fn repeating_marks_render_at_a_capped_rate(cx: &mut TestAppContext) {
    let marks: [fn() -> AnyElement; 2] = [
        || swept("w1", "bar", div().size(px(4.))),
        || {
            let config = crate::config::Config::default();
            super::super::row::removing_dot("removing", &config.ui, &Theme::default())
                .into_any_element()
        },
    ];
    for draw in marks {
        let renders = crate::sidebar::layout_tests::mark_renders(draw, cx);
        assert!((2..=8).contains(&renders), "{renders} renders");
    }
}
