use super::*;
use crate::{
    config::RemoteConfig,
    remote::{Health, Supervisor},
    sidebar::layout_tests::{fixture_window, full_draw},
};
use core::prelude::v1::test;
use gpui::{Entity, TestAppContext, VisualTestContext};
use sheprd_remote_control::control::{Request, sharing::*};
use std::path::Path;

const LINK: &str = "https://relay.example.test/share/#secret";

fn summary(share: u128, viewers: usize) -> ShareSummary {
    ShareSummary {
        share: Uuid::from_u128(share),
        pane: "w1:p1".into(),
        mode: ShareMode::Live,
        history: ShareHistory::FromNow,
        include_tools: false,
        created_ms: 0,
        expires_ms: crate::remote::now_ms() + 3_600_000,
        grants: 1,
        relay: "https://relay.example.test".into(),
        card: ShareCard::None,
        viewers,
    }
}

fn daemon(_: &Path, request: &Request) -> Result<Response, control::Error> {
    Ok(match request {
        Request::ShareList => Response::Shares {
            shares: vec![summary(1, 3)],
        },
        _ => Response::Done,
    })
}

fn two_shares(_: &Path, request: &Request) -> Result<Response, control::Error> {
    Ok(match request {
        Request::ShareList => Response::Shares {
            shares: vec![summary(1, 0), summary(2, 1)],
        },
        _ => Response::Done,
    })
}

type Daemon = fn(&Path, &Request) -> Result<Response, control::Error>;

fn open(cx: &mut TestAppContext, daemon: Daemon) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let (view, cx) = cx.add_window_view(fixture_window);
    let config = RemoteConfig {
        enabled: true,
        ..RemoteConfig::default()
    };
    cx.update(|window, cx| {
        Supervisor::fixture(cx, config.clone(), daemon);
        Supervisor::set_health(cx, Health::Unknown, Some(Vec::new()));
        remember(
            "w1:p1",
            ShareOwner::Local,
            &ShareCreated {
                share: summary(1, 0),
                grant: Uuid::nil(),
                link: ShareLink::new(LINK.into()),
            },
            cx,
        );
        view.update(cx, |view, cx| {
            view.config.remote = config;
            assert!(view.open_share_session("w1:p1".into(), "Claude".into(), window, cx));
            view.show_live_share(point(px(600.), px(40.)), cx);
        });
    });
    draw(cx);
    (view, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
}

fn click(cx: &mut VisualTestContext, name: &'static str) {
    let at = cx.debug_bounds(name).unwrap().center();
    cx.simulate_click(at, Modifiers::default());
    draw(cx);
}

#[gpui::test]
fn the_popover_copies_the_link_again_and_stops_the_share(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, daemon);
    assert!(cx.debug_bounds("remote-share-live").is_some());
    let panel = cx.debug_bounds("menu-panel").unwrap();
    assert!(panel.size.width <= px(340.), "{panel:?}");
    view.read_with(cx, |view, _| {
        assert!(!view.menu_dims());
        let dialog = view.menu.remote_share.as_ref().unwrap();
        assert_eq!(dialog.active[0].viewers, 3);
    });

    click(cx, "share-live-copy");
    let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(copied.as_deref(), Some(LINK));

    // Enter must not create another link from here.
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        assert!(dialog.created.is_none() && dialog.busy == BusyState::Idle);
    });

    click(cx, "share-live-stop");
    assert!(cx.debug_bounds("share-live-status").is_some());
    assert!(cx.debug_bounds("share-live-stop").is_none());
    cx.update(|_, cx| {
        assert!(!Supervisor::is_pane_shared("w1:p1", cx));
        assert!(link(Uuid::from_u128(1), cx).is_none());
    });
}

#[gpui::test]
fn share_settings_opens_the_whole_dialog_and_escape_closes(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, daemon);
    click(cx, "share-live-settings");
    assert!(cx.debug_bounds("remote-share-dialog").is_some());
    view.update(cx, |view, cx| view.show_live_share(Point::default(), cx));
    draw(cx);
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |view, _| assert!(view.menu.page.is_none()));
}

#[gpui::test]
fn several_shares_each_stop_on_their_own_and_a_lost_link_says_so(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, two_shares);
    assert!(cx.debug_bounds("share-live-copy").is_some());
    assert!(cx.debug_bounds("share-live-no-link").is_some());
    click(cx, "share-live-stop");
    view.read_with(cx, |view, _| {
        assert_eq!(view.menu.remote_share.as_ref().unwrap().active.len(), 1);
    });
}

#[gpui::test]
fn links_are_bounded(cx: &mut TestAppContext) {
    cx.update(|cx| {
        for share in 0..100 {
            remember(
                "w1:p1",
                ShareOwner::Local,
                &ShareCreated {
                    share: summary(share, 0),
                    grant: Uuid::nil(),
                    link: ShareLink::new(LINK.into()),
                },
                cx,
            );
        }
        assert_eq!(cx.global::<Links>().kept.len(), MAX_LINKS);
    });
}

#[gpui::test]
fn links_go_when_their_share_expires_or_is_stopped_elsewhere(cx: &mut TestAppContext) {
    let keep = |share: u128, cx: &mut App| {
        remember(
            "w1:p1",
            ShareOwner::Local,
            &ShareCreated {
                share: summary(share, 0),
                grant: Uuid::nil(),
                link: ShareLink::new(LINK.into()),
            },
            cx,
        );
    };
    cx.update(|cx| {
        keep(1, cx);
        forget_ended("w1:p2", cx);
        assert!(link(Uuid::from_u128(1), cx).is_some());
        forget_ended("w1:p1", cx);
        assert!(link(Uuid::from_u128(1), cx).is_none());
        keep(1, cx);
    });
    // Nothing else is created, opened, or listed.
    cx.executor().advance_clock(Duration::from_secs(3_601));
    cx.run_until_parked();
    cx.update(|cx| assert!(link(Uuid::from_u128(1), cx).is_none()));
}

#[gpui::test]
fn a_list_without_a_share_drops_its_link(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, |_, request| {
        Ok(match request {
            Request::ShareList => Response::Shares { shares: Vec::new() },
            _ => Response::Done,
        })
    });
    cx.update(|_, cx| assert!(link(Uuid::from_u128(1), cx).is_none()));
    // The popover polls again only once the last list was answered.
    view.read_with(cx, |view, _| {
        assert!(!view.menu.remote_share.as_ref().unwrap().live.asking);
    });
}

#[gpui::test]
fn a_slow_answer_is_waited_for_so_its_error_shows(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, daemon);
    view.update(cx, |view, cx| {
        let dialog = view.menu.remote_share.as_mut().unwrap();
        dialog.live = Live {
            asking: true,
            ..Live::default()
        };
        dialog._list_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            let _ = this.update(cx, |view, _| {
                let dialog = view.menu.remote_share.as_mut().unwrap();
                dialog.live.answered(&Err(control::Error::NoAnswer));
            });
        }));
        view.show_live_share(Point::default(), cx);
    });
    cx.executor().advance_clock(Duration::from_millis(5_100));
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(
            view.menu
                .remote_share
                .as_ref()
                .unwrap()
                .live
                .failed
                .is_some()
        );
    });
}

#[gpui::test]
fn the_keyboard_reaches_every_control(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, daemon);
    let share = Uuid::from_u128(1);
    let cursor = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            view.menu.remote_share.as_ref().unwrap().live.cursor
        })
    };
    for (key, control) in [
        ("tab", Control::Copy(share)),
        ("tab", Control::Settings),
        ("tab", Control::Stop(share)),
        ("tab", Control::Copy(share)),
        ("shift-tab", Control::Stop(share)),
        ("up", Control::Settings),
        ("up", Control::Copy(share)),
    ] {
        cx.simulate_keystrokes(key);
        assert_eq!(cursor(cx), Some(control), "{key}");
    }
    cx.simulate_keystrokes("enter");
    let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(copied.as_deref(), Some(LINK));
    cx.simulate_keystrokes("shift-tab space");
    draw(cx);
    cx.update(|_, cx| assert!(!Supervisor::is_pane_shared("w1:p1", cx)));
    // Only what is left can be pressed.
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |view, _| {
        assert_eq!(view.menu.page, Some(Page::ShareLive))
    });
    cx.simulate_keystrokes("tab enter");
    view.read_with(cx, |view, _| {
        assert_eq!(view.menu.page, Some(Page::ShareSession))
    });
}

#[gpui::test]
fn an_expired_share_on_another_computer_leaves_the_open_popover(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, daemon);
    view.update(cx, |view, _| {
        let dialog = view.menu.remote_share.as_mut().unwrap();
        dialog.backend = ShareBackend::Delegated {
            host_name: "host".into(),
            connect: sheprd_client::ConnectTarget::Ssh {
                target: "host".into(),
                session: String::new(),
            },
            remote_pane: "w1:p1".into(),
            endpoint: sheprd_chat_protocol::EndpointId::random(),
        };
        dialog.active[0].expires_ms = 1;
    });
    cx.executor().advance_clock(EVERY);
    draw(cx);
    assert!(cx.debug_bounds("share-live-status").is_some());
    assert!(cx.debug_bounds("share-live-stop").is_none());
}
