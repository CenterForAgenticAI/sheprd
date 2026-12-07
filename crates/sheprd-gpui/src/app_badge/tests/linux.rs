//! Linux LauncherEntry D-Bus badge payload, desktop URI, and coalescing outbox.

use super::super::linux::{
    Error, FailureAction, INTERFACE, OBJECT_PATH, Outbox, Publisher, SIGNAL, app_uri, build_signal,
    properties, publish, run_with,
};
use super::{Badge, fixture_window, install, snapshot, sync};
use crate::actions::SetBadgePreview;
use gpui::TestAppContext;
use oo7::zbus::{
    self,
    message::Type,
    zvariant::{OwnedValue, Value},
};
use sheprd_client::protocol::AgentStatus;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    future::poll_fn,
    rc::Rc,
    sync::Arc,
    task::{Poll, Waker},
};

#[derive(Default)]
struct Reply<T> {
    result: Option<Result<T, Error>>,
    waker: Option<Waker>,
}

type SharedReply<T> = Rc<RefCell<Reply<T>>>;

struct Emission {
    generation: usize,
    count: usize,
    reply: SharedReply<()>,
}

/// Captures in-flight badge emissions and reconnect attempts so tests control
/// completion order through the real `app_badge` publishing path.
#[derive(Clone, Default)]
struct FakeBus {
    generation: Rc<Cell<usize>>,
    emissions: Rc<RefCell<Vec<Emission>>>,
    reconnects: Rc<RefCell<Vec<SharedReply<usize>>>>,
}

impl FakeBus {
    /// Installs this fake transport onto `Publisher` so `app_badge::install`,
    /// `app_badge::sync`, and `SetBadgePreview` drive it end-to-end.
    fn install(&self, cx: &mut TestAppContext) {
        let bus = self.clone();
        cx.update(|cx| {
            cx.default_global::<Publisher>()
                .install_test_transport(move |cx| bus.start(cx));
        });
    }

    fn start(&self, cx: &mut gpui::App) {
        let emissions = self.emissions.clone();
        let reconnects = self.reconnects.clone();
        let generation = self.generation.clone();
        run_with(
            cx,
            generation.get(),
            move |conn_gen, count| {
                let reply = Rc::new(RefCell::new(Reply::default()));
                emissions.borrow_mut().push(Emission {
                    generation: *conn_gen,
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
            },
            move || {
                let reply = Rc::new(RefCell::new(Reply::default()));
                reconnects.borrow_mut().push(reply.clone());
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
            },
            move |_, fresh| {
                generation.set(fresh);
            },
        );
    }

    fn finish_send(&self, index: usize, result: Result<(), Error>, cx: &mut TestAppContext) {
        let reply = self.emissions.borrow()[index].reply.clone();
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

    fn finish_reconnect(&self, index: usize, result: Result<(), Error>, cx: &mut TestAppContext) {
        let next_gen = self.generation.get() + 1;
        let reply = self.reconnects.borrow()[index].clone();
        let waker = {
            let mut reply = reply.borrow_mut();
            reply.result = Some(result.map(|()| next_gen));
            reply.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
        cx.run_until_parked();
    }

    fn sent(&self) -> Vec<(usize, usize)> {
        self.emissions
            .borrow()
            .iter()
            .map(|entry| (entry.generation, entry.count))
            .collect()
    }

    fn reconnect_count(&self) -> usize {
        self.reconnects.borrow().len()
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

    // First failure re-queues the failed count without clobbering a newer one;
    // exhausting the retry budget stops the loop cleanly.
    assert!(outbox.queue(8));
    assert!(outbox.start());
    assert_eq!(outbox.next_count(), Some(8));
    assert_eq!(outbox.record_failure(8), FailureAction::ReconnectAndRetry);
    assert_eq!(outbox.pending(), Some(8));
    outbox.on_reconnected();
    assert_eq!(outbox.last_sent(), None);
    assert_eq!(outbox.next_count(), Some(8));
    assert!(!outbox.queue(9));
    assert_eq!(outbox.record_failure(8), FailureAction::GiveUp);
    assert_eq!(outbox.pending(), None);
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
    bus.install(cx);

    cx.update(|cx| publish(1, cx));
    cx.run_until_parked();
    cx.update(|cx| {
        publish(2, cx);
        publish(3, cx);
        publish(0, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        bus.sent(),
        [(0, 1)],
        "only one emission in flight at a time"
    );

    bus.finish_send(0, Ok(()), cx);
    assert_eq!(
        bus.sent(),
        [(0, 1), (0, 0)],
        "intermediate counts 2 and 3 coalesced"
    );

    bus.finish_send(1, Ok(()), cx);
    cx.read_global::<Publisher, _>(|publisher, _| {
        assert!(!publisher.outbox.is_running());
        assert_eq!(publisher.outbox.last_sent(), Some(0));
    });

    // Re-publishing the same count (for example after a locale change) emits nothing.
    cx.update(|cx| publish(0, cx));
    cx.run_until_parked();
    assert_eq!(bus.sent(), [(0, 1), (0, 0)]);

    // A later distinct count starts a fresh delivery task.
    cx.update(|cx| publish(4, cx));
    cx.run_until_parked();
    assert_eq!(bus.sent(), [(0, 1), (0, 0), (0, 4)]);
    bus.finish_send(2, Ok(()), cx);
    cx.read_global::<Publisher, _>(|publisher, _| {
        assert!(!publisher.outbox.is_running());
        assert_eq!(publisher.outbox.last_sent(), Some(4));
    });
}

#[gpui::test]
fn failed_send_through_badge_cache_reconnects_and_retries_bounded(cx: &mut TestAppContext) {
    let bus = FakeBus::default();
    bus.install(cx);

    let handle = cx.add_window(fixture_window);
    handle.update(cx, |_, _, cx| install(cx)).unwrap();
    cx.run_until_parked();
    assert_eq!(bus.sent(), [(0, 0)]);
    bus.finish_send(0, Ok(()), cx);

    // Real snapshot raises the badge to 2 and caches `Badge.published = Some(2)`.
    handle
        .update(cx, |view, window, cx| {
            let mut state = snapshot(2);
            state.agents[0].agent_status = AgentStatus::Done;
            state.agents[1].agent_status = AgentStatus::Blocked;
            view.endpoints[0]
                .live
                .apply(sheprd_client::ClientEvent::Snapshot(Arc::new(state)));
            sync(window.window_handle().window_id(), &view.endpoints, cx);
            assert_eq!(cx.global::<Badge>().published, Some(2));
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(bus.sent(), [(0, 0), (0, 2)]);

    // Simulate a dropped session bus: `Badge.published` stays `Some(2)`, yet
    // the publisher automatically reconnects and retries count 2 on the new bus.
    bus.finish_send(
        1,
        Err(Error::Bus(zbus::Error::Failure("bus disconnected".into()))),
        cx,
    );
    assert_eq!(bus.reconnect_count(), 1);
    bus.finish_reconnect(0, Ok(()), cx);
    assert_eq!(bus.sent(), [(0, 0), (0, 2), (1, 2)]);
    bus.finish_send(2, Ok(()), cx);
    cx.read_global::<Publisher, _>(|publisher, _| {
        assert!(!publisher.outbox.is_running());
        assert_eq!(publisher.outbox.last_sent(), Some(2));
    });

    // Polling again with the same snapshot is still deduplicated cleanly.
    handle
        .update(cx, |view, window, cx| {
            sync(window.window_handle().window_id(), &view.endpoints, cx);
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(bus.sent(), [(0, 0), (0, 2), (1, 2)]);

    // If a failed send is followed by a newer count while reconnecting, even one
    // that matched `last_sent` on the old connection, the new connection gets it.
    handle
        .update(cx, |view, window, cx| {
            let mut state = snapshot(2);
            state.revision += 1;
            state.agents[0].agent_status = AgentStatus::Done;
            state.agents[1].agent_status = AgentStatus::Idle;
            view.endpoints[0]
                .live
                .apply(sheprd_client::ClientEvent::Snapshot(Arc::new(state)));
            sync(window.window_handle().window_id(), &view.endpoints, cx);
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(bus.sent().last(), Some(&(1, 1)));
    bus.finish_send(
        3,
        Err(Error::Bus(zbus::Error::Failure("bus restarted".into()))),
        cx,
    );
    assert_eq!(bus.reconnect_count(), 2);
    // While reconnecting, QA preview raises the count back to 2 (the old `last_sent`).
    cx.update(|cx| cx.dispatch_action(&SetBadgePreview { enabled: true }));
    cx.run_until_parked();
    bus.finish_reconnect(1, Ok(()), cx);
    assert_eq!(
        bus.sent().last(),
        Some(&(2, 2)),
        "new connection publishes count 2 even though the old connection had sent 2"
    );

    // Exhausting the retry budget stops without spinning.
    bus.finish_send(
        4,
        Err(Error::Bus(zbus::Error::Failure("still failing".into()))),
        cx,
    );
    assert_eq!(bus.reconnect_count(), 2, "no second reconnect in one burst");
    cx.read_global::<Publisher, _>(|publisher, _| {
        assert!(!publisher.outbox.is_running());
        assert_eq!(publisher.outbox.pending(), None);
    });
}

#[gpui::test]
fn failed_reconnect_marks_bus_unavailable_and_degrades_silently(cx: &mut TestAppContext) {
    let bus = FakeBus::default();
    bus.install(cx);

    cx.update(|cx| publish(2, cx));
    cx.run_until_parked();
    assert_eq!(bus.sent(), [(0, 2)]);

    bus.finish_send(
        0,
        Err(Error::Bus(zbus::Error::Failure("bus closed".into()))),
        cx,
    );
    assert_eq!(bus.reconnect_count(), 1);
    bus.finish_reconnect(
        0,
        Err(Error::Bus(zbus::Error::Address("session bus gone".into()))),
        cx,
    );
    cx.read_global::<Publisher, _>(|publisher, _| {
        assert!(publisher.is_unavailable());
        assert!(!publisher.outbox.is_running());
        assert_eq!(publisher.outbox.pending(), None);
    });

    // Further updates after the bus is unavailable are silent no-ops.
    cx.update(|cx| {
        publish(3, cx);
        publish(0, cx);
    });
    cx.run_until_parked();
    assert_eq!(bus.sent(), [(0, 2)]);
    assert_eq!(bus.reconnect_count(), 1);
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
