use super::super::{host, host::RemoteTarget};
use super::*;
use crate::{
    config::RemoteConfig, menu::Page, remote::Health, sidebar::layout_tests::fixture_window,
};
use core::prelude::v1::test;
use gpui::{Entity, Point, TestAppContext, VisualTestContext, point, px};
use sheprd_chat_protocol::EndpointId;
use sheprd_client::ConnectTarget;
use sheprd_remote_control::control::{self, ErrorCode, sharing::*};
use std::{path::Path, sync::atomic::Ordering};

const KEY: &str = "ssh:host/w1:p1";

pub(in super::super) fn summary(pane: &str) -> ShareSummary {
    ShareSummary {
        share: Uuid::from_u128(7),
        pane: pane.into(),
        mode: ShareMode::Live,
        history: ShareHistory::FromNow,
        include_tools: false,
        created_ms: 0,
        expires_ms: crate::remote::now_ms() + 3_600_000,
        grants: 1,
        relay: "https://relay.example.test".into(),
        card: ShareCard::None,
        viewers: 1,
    }
}

pub(in super::super) fn daemon(_: &Path, request: &Request) -> Result<Response, control::Error> {
    Ok(match request {
        Request::ShareList => Response::Shares {
            shares: vec![summary("w1:p1")],
        },
        _ => Response::Done,
    })
}

fn broken(path: &Path, request: &Request) -> Result<Response, control::Error> {
    match request {
        Request::ShareRevoke { .. } => Err(control::Error::NoAnswer),
        _ => daemon(path, request),
    }
}

fn remote_host(
    _: &ConnectTarget,
    request: &HostRequest,
    cancelled: &AtomicBool,
) -> Result<Option<HostResponse>, host::Error> {
    Ok(Some(match request {
        HostRequest::Probe { .. } => HostResponse::Probe {
            relays: vec!["https://relay.example.test".into()],
            relay_static_max: Default::default(),
            active: vec![summary("w1:p1")],
            preview: None,
            preview_error: None,
        },
        // As the SSH script does when its flag is raised.
        HostRequest::Revoke { .. } if cancelled.load(Ordering::Acquire) => {
            HostResponse::Error(HostError {
                code: ErrorCode::Unsaved,
                message: "cancelled".into(),
            })
        }
        _ => HostResponse::Done,
    }))
}

pub(in super::super) fn remote() -> RemoteTarget {
    RemoteTarget {
        share_key: KEY.into(),
        host_name: "host".into(),
        connect: ConnectTarget::Ssh {
            target: "host".into(),
            session: String::new(),
        },
        remote_pane: "w1:p1".into(),
        endpoint: EndpointId::random(),
        fallback: None,
    }
}

type Daemon = fn(&Path, &Request) -> Result<Response, control::Error>;

pub(in super::super) fn open(
    cx: &mut TestAppContext,
    daemon: Daemon,
    remote: Option<RemoteTarget>,
) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let (view, cx) = cx.add_window_view(fixture_window);
    let config = RemoteConfig {
        enabled: true,
        ..RemoteConfig::default()
    };
    cx.update(|window, cx| {
        Supervisor::fixture(cx, config.clone(), daemon);
        Supervisor::set_health(cx, Health::Unknown, None);
        view.update(cx, |view, cx| {
            view.config.remote = config;
            let pane = "w1:p1".to_owned();
            assert!(view.open_share_session_with(
                pane,
                "Claude".into(),
                remote,
                remote_host,
                window,
                cx
            ));
            view.show_live_share(point(px(600.), px(40.)), cx);
        });
    });
    cx.run_until_parked();
    (view, cx)
}

/// Presses Stop and closes the popover before anything can answer.
fn stop_and_leave(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            assert_eq!(view.menu.page, Some(Page::ShareLive));
            view.stop_share(Uuid::from_u128(7), cx);
            view.dismiss_menu(window, cx);
        });
    });
    cx.run_until_parked();
}

#[gpui::test]
fn closing_the_popover_does_not_cancel_a_local_stop(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, daemon, None);
    cx.update(|_, cx| assert!(Supervisor::is_pane_shared("w1:p1", cx)));
    stop_and_leave(&view, cx);
    cx.update(|_, cx| assert!(!Supervisor::is_pane_shared("w1:p1", cx)));
    view.read_with(cx, |view, _| assert!(view.local_error.is_none()));
}

#[gpui::test]
fn closing_the_popover_does_not_cancel_a_stop_on_another_host(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, |_, _| Ok(Response::Done), Some(remote()));
    cx.update(|_, cx| assert!(Supervisor::is_pane_shared(KEY, cx)));
    stop_and_leave(&view, cx);
    cx.update(|_, cx| assert!(!Supervisor::is_pane_shared(KEY, cx)));
    view.read_with(cx, |view, _| assert_eq!(view.local_error, None));
}

#[gpui::test]
fn a_stop_that_fails_after_closing_says_so_and_stays_live(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, broken, None);
    stop_and_leave(&view, cx);
    view.read_with(cx, |view, _| assert!(view.local_error.is_some()));
    cx.update(|_, cx| {
        assert!(Supervisor::is_pane_shared("w1:p1", cx));
        // It can be asked for again.
        assert!(cx.default_global::<Stops>().running.is_empty());
    });
}

/// Another window with the popover open on the same chat.
pub(in super::super) fn open_another(
    view: &Entity<SheprdWindow>,
    cx: &mut VisualTestContext,
) -> Entity<SheprdWindow> {
    let config = view.read_with(cx, |view, _| view.config.remote.clone());
    let (other, cx) = cx.cx.add_window_view(fixture_window);
    cx.update(|window, cx| {
        other.update(cx, |view, cx| {
            view.config.remote = config;
            assert!(view.open_share_session("w1:p1".into(), "Claude".into(), window, cx));
            view.show_live_share(Point::default(), cx);
        });
    });
    other
}

pub(in super::super) fn dialog<R>(
    view: &Entity<SheprdWindow>,
    cx: &mut VisualTestContext,
    read: impl FnOnce(&ShareDialog) -> R,
) -> R {
    view.read_with(cx, |view, _| read(view.menu.remote_share.as_ref().unwrap()))
}

#[gpui::test]
fn a_stop_settles_every_window_showing_the_chat(cx: &mut TestAppContext) {
    for (daemon, stops) in [(daemon as Daemon, true), (broken as Daemon, false)] {
        let (view, cx) = open(cx, daemon, None);
        let other = open_another(&view, cx);
        cx.run_until_parked();
        view.update(cx, |view, cx| view.stop_share(Uuid::from_u128(7), cx));
        // The other window lists the share again while it is being stopped.
        other.update(cx, |view, cx| {
            let dialog = view.menu.remote_share.as_mut().unwrap();
            dialog.note_listed(ShareOwner::Local, 0, cx);
        });
        assert!(dialog(&other, cx, |it| it.busy == BusyState::Stopping));
        cx.run_until_parked();
        for view in [&view, &other] {
            assert!(dialog(view, cx, |it| it.busy == BusyState::Idle));
            assert_eq!(dialog(view, cx, |it| it.active.is_empty()), stops);
            assert_eq!(dialog(view, cx, |it| it.error.is_none()), stops);
        }
        // An answer from before the stop does not bring the share back.
        other.update(cx, |view, cx| view.refresh_share_list(cx));
        cx.run_until_parked();
        assert_eq!(dialog(&other, cx, |it| it.active.is_empty()), stops);
        cx.update(|_, cx| {
            assert_eq!(Supervisor::is_pane_shared("w1:p1", cx), !stops);
            cx.default_global::<Stops>().done.clear();
        });
    }
}
