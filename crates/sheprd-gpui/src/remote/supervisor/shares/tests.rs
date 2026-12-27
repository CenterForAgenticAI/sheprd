use super::super::tests::status;
use super::*;
use crate::config::RemoteConfig;
use core::prelude::v1::test;
use gpui::TestAppContext;
use sheprd_remote_control::control::Response;

fn install(cx: &mut App) {
    let config = RemoteConfig {
        enabled: true,
        ..RemoteConfig::default()
    };
    Supervisor::fixture(cx, config, |_, _| Ok(Response::Done));
}

fn soon() -> Expiries {
    Expiries::from([(Uuid::from_u128(1), crate::remote::now_ms() + 60_000)])
}

fn answer(cx: &mut App, shared: bool) {
    let mut status = status(0);
    if shared {
        status.shares.insert("w1:p1".into(), 0);
    }
    cx.global_mut::<Supervisor>()
        .polled(Ok(Response::Status(status)), None);
}

#[gpui::test]
fn a_status_asked_for_after_the_share_settles_it(cx: &mut TestAppContext) {
    cx.update(|cx| {
        install(cx);
        Supervisor::set_pane_shares(cx, "w1:p1", soon(), Expiries::new());
        // This status may have been read before the share was made.
        answer(cx, false);
        assert!(Supervisor::is_pane_shared("w1:p1", cx));
        cx.global_mut::<Supervisor>().shares.asked();
        answer(cx, true);
        assert!(Supervisor::is_pane_shared("w1:p1", cx));
        // Stopped from the command line or a phone, or expired.
        cx.global_mut::<Supervisor>().shares.asked();
        answer(cx, false);
        assert!(!Supervisor::is_pane_shared("w1:p1", cx));
    });
}

#[gpui::test]
fn stopping_does_not_wait_for_the_next_status(cx: &mut TestAppContext) {
    cx.update(|cx| {
        install(cx);
        Supervisor::set_pane_shares(cx, "w1:p1", soon(), Expiries::new());
        answer(cx, true);
        Supervisor::set_pane_shares(cx, "w1:p1", Expiries::new(), Expiries::new());
        assert!(!Supervisor::is_pane_shared("w1:p1", cx));
    });
}

#[gpui::test]
fn a_share_elsewhere_ends_when_it_expires(cx: &mut TestAppContext) {
    cx.update(|cx| {
        install(cx);
        Supervisor::set_pane_shares(cx, "ssh:a/w1:p1", Expiries::new(), soon());
        // This computer's daemon knows nothing of it.
        cx.global_mut::<Supervisor>().shares.asked();
        answer(cx, false);
        assert!(Supervisor::is_pane_shared("ssh:a/w1:p1", cx));
    });
    cx.executor().advance_clock(Duration::from_secs(61));
    cx.run_until_parked();
    cx.update(|cx| assert!(!Supervisor::is_pane_shared("ssh:a/w1:p1", cx)));
}

#[gpui::test]
fn stops_that_overlap_and_a_share_made_meanwhile_leave_what_is_shared(cx: &mut TestAppContext) {
    cx.update(|cx| {
        install(cx);
        let later = crate::remote::now_ms() + 60_000;
        for (pane, is_here) in [("w1:p1", true), ("ssh:a/w1:p1", false)] {
            let [first, second, third] = [1, 2, 3].map(Uuid::from_u128);
            Supervisor::share_started(cx, pane, first, later, is_here);
            Supervisor::share_started(cx, pane, second, later, is_here);
            Supervisor::share_stopped(cx, pane, first);
            assert!(Supervisor::is_pane_shared(pane, cx));
            // Made while the second was being stopped.
            Supervisor::share_started(cx, pane, third, later, is_here);
            Supervisor::share_stopped(cx, pane, second);
            assert!(Supervisor::is_pane_shared(pane, cx));
            Supervisor::share_stopped(cx, pane, third);
            assert!(!Supervisor::is_pane_shared(pane, cx));
        }
    });
}
