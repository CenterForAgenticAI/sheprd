//! Linux LauncherEntry D-Bus badge payload, desktop URI, and coalescing outbox.

use super::super::linux::{
    Error, INTERFACE, OBJECT_PATH, Outbox, Publisher, SIGNAL, app_uri, build_signal, properties,
    publish, run_with,
};
use gpui::TestAppContext;
use oo7::zbus::{
    self,
    message::Type,
    zvariant::{OwnedValue, Value},
};
use std::{
    cell::RefCell,
    collections::HashMap,
    future::poll_fn,
    rc::Rc,
    task::{Poll, Waker},
};

#[derive(Default)]
struct Reply {
    result: Option<Result<(), Error>>,
    waker: Option<Waker>,
}

struct Emission {
    count: usize,
    reply: Rc<RefCell<Reply>>,
}

/// Captures in-flight badge emissions so tests control completion order.
#[derive(Clone, Default)]
struct FakeBus(Rc<RefCell<Vec<Emission>>>);

impl FakeBus {
    fn queue(&self, count: usize, cx: &mut TestAppContext) {
        let emissions = self.0.clone();
        cx.update(|cx| {
            let outbox = &mut cx.default_global::<Publisher>().outbox;
            if !(outbox.queue(count) && outbox.start()) {
                return;
            }
            run_with(cx, move |count| {
                let reply = Rc::new(RefCell::new(Reply::default()));
                emissions.borrow_mut().push(Emission {
                    count,
                    reply: reply.clone(),
                });
                poll_fn(move |cx| {
                    let mut reply = reply.borrow_mut();
                    match reply.result.take() {
                        Some(result) => Poll::Ready(result),
                        None => {
                            reply.waker = Some(cx.waker().clone());
                            Poll::Pending
                        }
                    }
                })
            });
        });
        cx.run_until_parked();
    }

    fn finish(&self, index: usize, result: Result<(), Error>, cx: &mut TestAppContext) {
        let reply = self.0.borrow()[index].reply.clone();
        let waker = {
            let mut reply = reply.borrow_mut();
            reply.result = Some(result);
            reply.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
        cx.run_until_parked();
    }

    fn sent(&self) -> Vec<usize> {
        self.0.borrow().iter().map(|entry| entry.count).collect()
    }
}

#[test]
fn desktop_uri_matches_linux_app_id() {
    assert_eq!(app_uri(), "application://org.sheprd.Sheprd.desktop");
    assert_eq!(
        app_uri(),
        format!("application://{}.desktop", crate::constants::LINUX_APP_ID)
    );
}

#[test]
fn properties_format_i64_count_and_visibility() {
    let hidden = properties(0);
    assert_eq!(hidden.len(), 2);
    assert_eq!(hidden.get("count"), Some(&Value::I64(0)));
    assert_eq!(hidden.get("count-visible"), Some(&Value::Bool(false)));

    for count in [1, 2, 42] {
        let shown = properties(count);
        assert_eq!(shown.len(), 2);
        assert_eq!(shown.get("count"), Some(&Value::I64(count as i64)));
        assert_eq!(shown.get("count-visible"), Some(&Value::Bool(true)));
    }

    // Values beyond i64::MAX saturate cleanly instead of wrapping negative.
    let saturated = properties(usize::MAX);
    assert_eq!(saturated.get("count"), Some(&Value::I64(i64::MAX)));
    assert_eq!(saturated.get("count-visible"), Some(&Value::Bool(true)));
}

#[test]
fn launcher_entry_signal_encodes_expected_dbus_header_and_body() {
    for (count, expected_visible) in [(0, false), (3, true)] {
        let message = build_signal(count).unwrap();
        let header = message.header();
        assert_eq!(header.message_type(), Type::Signal);
        assert_eq!(header.path().map(|p| p.as_str()), Some(OBJECT_PATH));
        assert_eq!(header.interface().map(|i| i.as_str()), Some(INTERFACE));
        assert_eq!(header.member().map(|m| m.as_str()), Some(SIGNAL));

        let (uri, props): (String, HashMap<String, OwnedValue>) =
            message.body().deserialize().unwrap();
        assert_eq!(uri, "application://org.sheprd.Sheprd.desktop");
        assert_eq!(props.len(), 2);
        assert_eq!(
            i64::try_from(props.get("count").unwrap()).unwrap(),
            count as i64
        );
        assert_eq!(
            bool::try_from(props.get("count-visible").unwrap()).unwrap(),
            expected_visible
        );
    }
}

#[test]
fn outbox_state_transitions_coalesce_and_deduplicate() {
    let mut outbox = Outbox::default();
    assert!(!outbox.is_running());
    assert!(!outbox.start(), "idle empty outbox does not start");

    assert!(outbox.queue(0));
    assert!(outbox.start());
    assert!(outbox.is_running());
    assert!(!outbox.start(), "second start is rejected while running");
    assert_eq!(outbox.next_count(), Some(0));
    outbox.mark_sent(0);
    assert_eq!(outbox.next_count(), None);
    assert!(!outbox.is_running());

    // Repeating the already-sent count while idle is a no-op.
    assert!(!outbox.queue(0));
    assert_eq!(outbox.pending(), None);

    // Rapid updates while an emission is in flight overwrite the single slot.
    assert!(outbox.queue(1));
    assert!(outbox.start());
    assert_eq!(outbox.next_count(), Some(1));
    assert!(!outbox.queue(2));
    assert!(!outbox.queue(5));
    assert!(!outbox.queue(3));
    assert_eq!(outbox.pending(), Some(3));
    outbox.mark_sent(1);
    assert_eq!(outbox.next_count(), Some(3));
    outbox.mark_sent(3);
    assert_eq!(outbox.next_count(), None);
    assert!(!outbox.is_running());

    // Bouncing back to the count that just finished skips a redundant signal.
    assert!(outbox.queue(4));
    assert!(outbox.start());
    assert_eq!(outbox.next_count(), Some(4));
    assert!(!outbox.queue(7));
    assert!(!outbox.queue(4));
    outbox.mark_sent(4);
    assert_eq!(outbox.next_count(), None);
    assert!(!outbox.is_running());

    // Returning to a prior count while a different count is in flight still sends it.
    assert!(outbox.queue(6));
    assert!(outbox.start());
    assert_eq!(outbox.next_count(), Some(6));
    assert!(!outbox.queue(4));
    outbox.mark_sent(6);
    assert_eq!(outbox.next_count(), Some(4));
    outbox.mark_sent(4);
    assert_eq!(outbox.next_count(), None);
    assert!(!outbox.is_running());

    // Clearing drops pending work and stops the running flag.
    assert!(outbox.queue(9));
    assert!(outbox.start());
    outbox.clear();
    assert_eq!(outbox.pending(), None);
    assert!(!outbox.is_running());
}

#[gpui::test]
fn async_delivery_coalesces_rapid_counts_to_the_latest_value(cx: &mut TestAppContext) {
    let bus = FakeBus::default();
    bus.queue(1, cx);
    bus.queue(2, cx);
    bus.queue(3, cx);
    bus.queue(0, cx);
    assert_eq!(bus.sent(), [1], "only one emission in flight at a time");

    bus.finish(0, Ok(()), cx);
    assert_eq!(bus.sent(), [1, 0], "intermediate counts 2 and 3 coalesced");

    bus.finish(1, Ok(()), cx);
    cx.read_global::<Publisher, _>(|publisher, _| {
        assert!(!publisher.outbox.is_running());
        assert_eq!(publisher.outbox.last_sent(), Some(0));
    });

    // Re-publishing the same count (for example after a locale change) emits nothing.
    bus.queue(0, cx);
    assert_eq!(bus.sent(), [1, 0]);

    // A later distinct count starts a fresh delivery task.
    bus.queue(4, cx);
    assert_eq!(bus.sent(), [1, 0, 4]);
    bus.finish(2, Ok(()), cx);
    cx.read_global::<Publisher, _>(|publisher, _| {
        assert!(!publisher.outbox.is_running());
        assert_eq!(publisher.outbox.last_sent(), Some(4));
    });
}

#[gpui::test]
fn async_delivery_degrades_cleanly_on_send_error_without_looping(cx: &mut TestAppContext) {
    let bus = FakeBus::default();
    bus.queue(2, cx);
    assert_eq!(bus.sent(), [2]);

    bus.finish(
        0,
        Err(Error::Bus(zbus::Error::Failure("bus disconnected".into()))),
        cx,
    );
    cx.read_global::<Publisher, _>(|publisher, _| {
        assert!(!publisher.outbox.is_running());
        assert_eq!(publisher.outbox.last_sent(), None);
    });

    // A subsequent update for the same count can still try again.
    bus.queue(2, cx);
    assert_eq!(bus.sent(), [2, 2]);
    bus.finish(1, Ok(()), cx);
    cx.read_global::<Publisher, _>(|publisher, _| {
        assert!(!publisher.outbox.is_running());
        assert_eq!(publisher.outbox.last_sent(), Some(2));
    });
}

#[gpui::test]
fn connecting_coalesces_and_missing_session_bus_degrades_silently(cx: &mut TestAppContext) {
    // Before connect (Idle), publishing does nothing and never leaks queued state.
    cx.update(|cx| publish(3, cx));
    cx.read_global::<Publisher, _>(|publisher, _| {
        assert_eq!(publisher.outbox.pending(), None);
        assert!(!publisher.outbox.is_running());
    });

    // While connecting, rapid counts coalesce into the single pending slot.
    cx.update(|cx| {
        cx.default_global::<Publisher>().set_connecting();
        publish(0, cx);
        publish(2, cx);
        publish(5, cx);
    });
    cx.read_global::<Publisher, _>(|publisher, _| {
        assert_eq!(publisher.outbox.pending(), Some(5));
        assert!(!publisher.outbox.is_running());
    });

    // Missing session bus clears queued work and silently ignores future updates.
    cx.update(|cx| {
        cx.default_global::<Publisher>().fail_connect();
        publish(1, cx);
        publish(0, cx);
    });
    cx.read_global::<Publisher, _>(|publisher, _| {
        assert!(publisher.is_unavailable());
        assert_eq!(publisher.outbox.pending(), None);
        assert!(!publisher.outbox.is_running());
    });

    // Error source chain stays typed (`zbus::Error`).
    let error = Error::Bus(zbus::Error::Address(
        "DBUS_SESSION_BUS_ADDRESS unset".into(),
    ));
    assert!(std::error::Error::source(&error).is_some());
}
