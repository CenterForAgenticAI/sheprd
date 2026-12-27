#![allow(clippy::unwrap_used)]
use super::{StreamMode, StreamSpec, StreamStatus, Watch, outdated, stream_spec};

#[core::prelude::v1::test]
fn a_new_machine_starts_counting_its_actions_afresh() {
    let mut watch = Watch::new("one".into(), None);
    watch.last_seen_action_seq = 100;
    watch.last_pill_timer_seq = 100;
    let _ = watch.reset_target("one".into(), None);
    assert_eq!(watch.last_seen_action_seq, 100);
    let _ = watch.reset_target("two".into(), None);
    assert_eq!(
        (watch.last_seen_action_seq, watch.last_pill_timer_seq),
        (0, 0)
    );
}

#[core::prelude::v1::test]
fn stream_spec_targets_retina_pixel_density_and_crisp_text_quality() {
    let compact = stream_spec(StreamMode::Live, false);
    let expanded = stream_spec(StreamMode::Live, true);
    let slow = stream_spec(StreamMode::Slow, true);

    assert_eq!(compact, StreamSpec::new(1600, 85, 20));
    assert_eq!(expanded, StreamSpec::new(2560, 88, 20));
    assert_eq!(slow, StreamSpec::new(960, 72, 2));
    assert!(expanded.width > compact.width && compact.width > slow.width);
    assert!(expanded.quality >= compact.quality && compact.quality > slow.quality);
}

#[core::prelude::v1::test]
fn a_reconnect_keeps_what_is_drawn_until_its_outcome() {
    let failed = StreamStatus::Failed("gone".into());
    assert!(!outdated(&failed, &failed));
    assert!(!outdated(&failed, &StreamStatus::Connecting));
    assert!(!outdated(
        &StreamStatus::Streaming,
        &StreamStatus::Connecting
    ));
    assert!(outdated(&failed, &StreamStatus::Streaming));
    assert!(outdated(&StreamStatus::Streaming, &failed));
    assert!(outdated(
        &StreamStatus::Streaming,
        &StreamStatus::Unsupported
    ));
}

/// Chats that nothing else redraws; only the lease loop can bring them back.
#[cfg(target_os = "macos")]
mod quiet_chat {
    use crate::{
        SheprdWindow,
        chat::view::machine::{ChatMachineWatches, STREAM_LEASE_TTL, Watch, viewer_id},
        machine::stream::{
            StreamStatus,
            tests::{allow_retry, lease_state, seed_lapsed},
        },
        redraw::Counters,
        sidebar::layout_tests::fixture_window,
    };
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use std::time::{Duration, Instant};

    /// A viewer on machine "guest" last drawn with `shown`, its lease lapsed.
    fn viewer(
        shown: StreamStatus,
        now: StreamStatus,
        retry: Option<Instant>,
        cx: &mut TestAppContext,
    ) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
        Counters::enable(cx);
        let (view, cx) = cx.add_window_view(fixture_window);
        cx.run_until_parked();
        view.update(cx, |view, cx| {
            seed_lapsed(&viewer_id("chat"), "guest", now, retry, cx);
            let mut watch = Watch::new("guest".into(), None);
            watch.open = true;
            watch.stream_shown = Some(shown);
            // The fixture draws no chat, so keep the viewer part of its body.
            watch.drawn = Instant::now() + Duration::from_secs(3600);
            cx.default_global::<ChatMachineWatches>()
                .0
                .insert("chat".into(), watch);
            view.ensure_machine_lease("chat", cx);
        });
        (view, cx)
    }

    fn tick(cx: &mut VisualTestContext) {
        cx.executor().advance_clock(STREAM_LEASE_TTL / 2);
        cx.run_until_parked();
    }

    fn state(cx: &mut VisualTestContext) -> Option<(StreamStatus, bool)> {
        cx.update(|_, cx| lease_state(&viewer_id("chat"), "guest", cx))
    }

    fn redraws(cx: &mut VisualTestContext, name: &str) -> u64 {
        cx.update(|_, cx| Counters::get(cx, name))
    }

    #[gpui::test]
    fn a_static_stream_keeps_its_lease_without_a_redraw(cx: &mut TestAppContext) {
        let live = StreamStatus::Streaming;
        let (_view, cx) = viewer(live.clone(), live.clone(), None, cx);
        assert_eq!(state(cx), Some((live.clone(), false)));
        tick(cx);
        assert_eq!(state(cx), Some((live, true)));
        assert_eq!(redraws(cx, "request.vm_lease"), 0);
    }

    #[gpui::test]
    fn a_lapsed_stream_opens_again(cx: &mut TestAppContext) {
        let (_view, cx) = viewer(StreamStatus::Streaming, StreamStatus::Stopped, None, cx);
        tick(cx);
        // No machine runs here, so opening it again fails, and says so.
        let (status, leased) = state(cx).unwrap();
        assert!(matches!(status, StreamStatus::Failed(_)), "{status:?}");
        assert!(leased);
        assert_eq!(redraws(cx, "request.vm_stream"), 1);
    }

    #[gpui::test]
    fn a_failed_reconnect_is_tried_again_after_its_wait(cx: &mut TestAppContext) {
        let failed = StreamStatus::Failed("first".into());
        let wait = Instant::now() + Duration::from_secs(3600);
        let (_view, cx) = viewer(failed.clone(), failed.clone(), Some(wait), cx);
        for _ in 0..3 {
            tick(cx);
            assert_eq!(state(cx), Some((failed.clone(), true)));
        }
        assert_eq!(redraws(cx, "request.vm_lease"), 0);
        cx.update(|_, cx| allow_retry("guest", cx));
        tick(cx);
        let (status, _) = state(cx).unwrap();
        assert!(matches!(status, StreamStatus::Failed(_)) && status != failed);
        assert_eq!(redraws(cx, "request.vm_stream"), 1);
    }
}
