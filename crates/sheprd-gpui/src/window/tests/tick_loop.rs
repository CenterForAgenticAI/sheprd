use crate::core_terminals::{Host, Purpose};
use crate::{
    SheprdWindow, sidebar::layout_tests::fixture_window, window::construct::wait_for_poll,
};
use std::time::Duration;

/// A tick that comes due while the window is busy, as in a nested run loop,
/// must not end the ticking: results that only a tick takes, such as a
/// started terminal or a close dialog's check, would then wait forever.
#[gpui::test]
fn ticking_resumes_after_a_tick_lands_on_a_busy_window(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view._poll = SheprdWindow::tick_every_frame(window, cx, crate::wake::pair().1);
            let purpose = Purpose::Tab {
                focus: false,
                group: None,
                scope: crate::browser::scope(&view.endpoints[0]),
                workspace: "workspace".into(),
            };
            view.core_terminals.start_for_test(
                purpose,
                Host::Local,
                Err(sheprd_core_client::Error::Lost),
            );
        });
    });

    // The timer fires while the window is still being updated.
    cx.update(|_, cx| {
        cx.background_executor()
            .advance_clock(Duration::from_millis(16));
        cx.background_executor().run_until_parked();
    });
    assert!(
        view.read_with(cx, |view, _| view.core_terminals.is_starting()),
        "a busy window cannot tick, so the start still waits"
    );

    // Once the window is free again, the next tick places the start.
    cx.executor().advance_clock(Duration::from_millis(16));
    cx.run_until_parked();
    assert!(
        !view.read_with(cx, |view, _| view.core_terminals.is_starting()),
        "ticking stopped for good after one busy tick"
    );
}

/// Draws the main window's state in a window of its own, as the New worktree
/// dialog does.
struct Drawn(gpui::Entity<SheprdWindow>);

impl gpui::Render for Drawn {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        use gpui::ParentElement as _;
        gpui::div().child(self.0.read(cx).selected_endpoint.to_string())
    }
}

/// GPUI takes the window that drew a view last for the view's own, and none
/// once that one closes. A window that ticks in it stops when a dialog over
/// it closes, until something redraws it: a new worktree then never opens.
#[gpui::test]
fn ticking_outlives_a_dialog_that_drew_the_same_view(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    let start = |view: &mut SheprdWindow| {
        view.core_terminals.start_for_test(
            Purpose::Tab {
                focus: false,
                group: None,
                scope: crate::browser::scope(&view.endpoints[0]),
                workspace: "workspace".into(),
            },
            Host::Local,
            Err(sheprd_core_client::Error::Lost),
        );
    };
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view._poll = SheprdWindow::tick_every_frame(window, cx, crate::wake::pair().1);
        });
    });
    let drawn = view.clone();
    let (_, dialog) = cx.cx.add_window_view(|_, _| Drawn(drawn));
    dialog.run_until_parked();
    dialog.update(|window, _| window.remove_window());
    // Nothing redraws the main window after the dialog closes.
    assert!(
        view.downgrade()
            .update_in(&mut cx.to_async(), |_, _, _| ())
            .is_err(),
        "the view has no current window, or this test proves nothing"
    );
    view.update(cx, |view, _| start(view));
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    assert!(
        !view.read_with(cx, |view, _| view.core_terminals.is_starting()),
        "the window stopped ticking with its dialog"
    );
}

#[test]
fn quiet_windows_poll_less_and_typing_restores_frame_rate() {
    use crate::window::construct::poll_interval;
    let now = std::time::Instant::now();
    let poll = |active, visible, input, render| {
        poll_interval(active, visible, input, render, now).as_millis()
    };
    assert_eq!(poll(true, true, None, None), 48);
    assert_eq!(poll(false, true, None, None), 96);
    assert_eq!(poll(false, false, Some(now), Some(now)), 150);
    assert_eq!(poll(true, true, Some(now), None), 16);
    assert_eq!(poll(true, true, None, Some(now)), 16);
    assert_eq!(poll(false, true, None, Some(now)), 32);
    assert_eq!(
        poll_interval(
            true,
            true,
            Some(now),
            Some(now),
            now + Duration::from_secs(6)
        ),
        Duration::from_millis(48)
    );
}

#[gpui::test]
fn daemon_bursts_share_a_poll_with_the_timer(cx: &mut gpui::TestAppContext) {
    use std::{cell::Cell, rc::Rc};

    let (tx, rx) = crate::wake::pair();
    let polls = Rc::new(Cell::new(0));
    let count = polls.clone();
    let timer = cx.executor();
    let _task = cx.spawn(move |_| async move {
        for ms in [16, 48, 48, 48, 48] {
            wait_for_poll(&timer, &rx, Duration::from_millis(ms)).await;
            count.set(count.get() + 1);
        }
    });
    let advance = |ms| {
        cx.executor().advance_clock(Duration::from_millis(ms));
        cx.run_until_parked();
        polls.get()
    };
    assert_eq!(advance(0), 0);
    for _ in 0..16 {
        tx.wake();
        advance(1);
    }
    assert_eq!(polls.get(), 1);
    assert_eq!(advance(20), 1, "the frame consumed every pending signal");
    tx.wake();
    assert_eq!(advance(0), 2, "first update after idle is immediate");
    for _ in 0..15 {
        tx.wake();
        advance(1);
    }
    assert_eq!(polls.get(), 2);
    assert_eq!(advance(1), 3);
    assert_eq!(advance(47), 3, "no stale timer or trailing wake");
    assert_eq!(advance(1), 4);
    drop(tx);
    assert_eq!(advance(0), 4, "a closed channel cannot spin");
    assert_eq!(advance(48), 5, "periodic work continues");
}
