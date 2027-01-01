//! A chat whose line was typed but that never shows offers a Retry; one that
//! shows, however late, or whose tab closes does not.

use super::*;
use crate::{
    chat::Program,
    sidebar::layout_tests::{fixture_window, full_draw},
    window::MockPeer,
    worktree_scripts::tests::connect,
};
use gpui::{Entity, VisualTestContext};
use serde_json::json;
use sheprd_chat_protocol::Agent;
use std::sync::Arc;

const PANE: &str = "w1:p9";

/// A window on an SSH host whose new chat's line was typed into [`PANE`].
fn launched<'a>(
    peer: &mut MockPeer,
    cx: &'a mut gpui::TestAppContext,
) -> (Entity<SheprdWindow>, &'a mut VisualTestContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(640.)));
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            connect(view, peer, cx);
            view.config.features.acp_chats = true;
            view.endpoints[0].connection.target = sheprd_client::ConnectTarget::Ssh {
                target: "host".into(),
                session: "default".into(),
            };
            view.start_chat(Agent::Antigravity, None, None).unwrap();
        })
    });
    let tab = peer.request();
    let id = tab["id"].as_str().unwrap().to_owned();
    let created = json!({"id": id, "result":{"type":"tab_created",
        "tab":{"tab_id":"w1:t9"},"root_pane":{"pane_id":PANE}}});
    // The client sends one request at a time, so a retry needs this answered.
    peer.respond("boot-v1", &id, &created);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.live.script_response = Some((id, Some(Ok(created))));
            view.poll_chat_start(cx);
            let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
            let mut pane = snapshot.panes[0].clone();
            pane.pane_id = PANE.into();
            pane.focused = false;
            pane.cwd = Some("/new-tab".into());
            pane.foreground_cwd = None;
            snapshot.panes.push(pane);
            assert_eq!(view.chats.launched.len(), 1);
            view.poll_launched_chats(cx);
            assert!(view.flash.is_none(), "it still has time");
        })
    });
    (view, cx)
}

fn run_out(view: &mut SheprdWindow, cx: &mut Context<SheprdWindow>) {
    for chat in &mut view.chats.launched {
        chat.starting.deadline = Instant::now();
    }
    view.poll_launched_chats(cx);
}

fn show_chat(view: &mut SheprdWindow) {
    let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
    let agent = &mut snapshot.agents[0];
    agent.pane_id = PANE.into();
    agent.tokens = vec![(
        sheprd_chat_protocol::TOKEN.into(),
        "00112233445566778899aabbccddeeff".into(),
    )];
}

#[gpui::test]
fn a_silent_chat_offers_a_retry_that_opens_a_new_tab(cx: &mut gpui::TestAppContext) {
    let mut peer = MockPeer::advertising(&["tab.create"]);
    let (view, cx) = launched(&mut peer, cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            run_out(view, cx);
            let (flash, _) = view.flash.as_ref().unwrap();
            assert!(flash.sticky);
            assert!(flash.text.contains("did not start"), "{}", flash.text);
            assert_eq!(view.retry_offered(), Some(PANE));
        })
    });
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    let button = cx.debug_bounds("flash-action").unwrap();
    cx.simulate_click(button.center(), Default::default());
    // The new tab the first line went to may be focused in between.
    let tab = loop {
        let request = peer.request();
        if request["method"] == "tab.create" {
            break request;
        }
        let id = request["id"].as_str().unwrap();
        peer.respond("boot-v1", id, &json!({"id": id, "result": {"type": "ok"}}));
    };
    assert_eq!(tab["params"]["label"], "Antigravity");
    assert_eq!(tab["params"]["cwd"], "/new-tab");
    view.read_with(cx, |view, _| {
        assert!(view.chat_starting());
        assert!(view.flash.is_none());
        assert!(view.chats.launched.is_empty());
    });
}

#[gpui::test]
fn a_retry_that_cannot_start_can_be_tried_again(cx: &mut gpui::TestAppContext) {
    let mut peer = MockPeer::advertising(&["tab.create"]);
    let (view, cx) = launched(&mut peer, cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            run_out(view, cx);
            view.config.features.acp_chats = false;
            view.retry_chat_start(PANE, cx);
            assert!(!view.chat_starting());
            assert_eq!(view.retry_offered(), Some(PANE));
            view.poll_launched_chats(cx);
            view.config.features.acp_chats = true;
            view.retry_chat_start(PANE, cx);
            assert!(view.chat_starting());
        })
    });
}

#[gpui::test]
fn a_chat_that_shows_late_takes_its_retry_back(cx: &mut gpui::TestAppContext) {
    let mut peer = MockPeer::advertising(&["tab.create"]);
    let (view, cx) = launched(&mut peer, cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            run_out(view, cx);
            assert!(view.flash.is_some());
            show_chat(view);
            view.poll_launched_chats(cx);
            assert!(view.flash.is_none());
            assert!(view.chats.launched.is_empty());
        })
    });
}

#[gpui::test]
fn a_chat_that_shows_or_whose_tab_closes_is_not_reported(cx: &mut gpui::TestAppContext) {
    let mut peer = MockPeer::advertising(&["tab.create"]);
    let (view, cx) = launched(&mut peer, cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let before = view.live.snapshot.clone();
            show_chat(view);
            view.poll_launched_chats(cx);
            assert!(view.chats.launched.is_empty());

            view.live.snapshot = before;
            view.start_chat(Agent::Claude, None, None).unwrap();
            let starting = view.chats.starting.take().unwrap();
            view.watch_chat_start(starting, PANE.into());
            Arc::make_mut(view.live.snapshot.as_mut().unwrap())
                .panes
                .retain(|pane| pane.pane_id != PANE);
            run_out(view, cx);
            assert!(view.flash.is_none());
            assert!(view.chats.launched.is_empty());
        })
    });
}

#[gpui::test]
fn closing_the_retry_forgets_the_chat(cx: &mut gpui::TestAppContext) {
    let mut peer = MockPeer::advertising(&["tab.create"]);
    let (view, cx) = launched(&mut peer, cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            run_out(view, cx);
            view.dismiss_flash(cx);
            view.poll_launched_chats(cx);
            assert!(view.flash.is_none());
            assert!(view.chats.launched.is_empty());
        })
    });
}

/// The first program deletes the brief's file as it reads it, even when its
/// chat never shows, so a retry must not depend on that file.
#[gpui::test]
fn a_retry_starts_with_the_prompt_in_a_new_file(cx: &mut gpui::TestAppContext) {
    let mut peer = MockPeer::advertising(&["tab.create"]);
    let (view, cx) = launched(&mut peer, cx);
    let brief = crate::chat::brief::Brief::write("do the task", None).unwrap();
    std::fs::remove_file(&brief.file).unwrap();
    let fresh = brief
        .again(
            &sheprd_client::ConnectTarget::Local,
            &AtomicBool::new(false),
        )
        .unwrap();
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.endpoints[0].connection.target = sheprd_client::ConnectTarget::Local;
            view.live.local_daemon_peer = true;
            view.chats.program = Program::Found("/opt/sheprd-acp".into());
            view.chats.program_briefs = true;
            let mut chat = view.chats.launched.pop().unwrap();
            chat.starting.brief = Some(fresh.clone());
            view.finish_retry(chat, cx);
            let starting = view.chats.starting.as_ref();
            let starting = starting.unwrap_or_else(|| panic!("{:?}", view.flash));
            assert_eq!(starting.brief.as_ref(), Some(&fresh));
            assert!(view.chats.brief.is_none(), "the next chat has none");
            assert!(view.flash.is_none());
        })
    });
    std::fs::remove_file(&fresh.file).unwrap();
}

/// Writing the brief again takes a while on another host.
#[gpui::test]
fn a_retry_with_a_prompt_is_answered_at_once(cx: &mut gpui::TestAppContext) {
    let mut peer = MockPeer::advertising(&["tab.create"]);
    let (view, cx) = launched(&mut peer, cx);
    let brief = crate::chat::brief::Brief::write("do the task", None).unwrap();
    std::fs::remove_file(&brief.file).unwrap();
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.endpoints[0].connection.target = sheprd_client::ConnectTarget::Local;
            view.chats.launched[0].starting.brief = Some(brief);
            run_out(view, cx);
            view.retry_chat_start(PANE, cx);
            let (flash, _) = view.flash.as_ref().unwrap();
            assert!(flash.text.contains("Starting"), "{}", flash.text);
            assert!(view.retry_offered().is_none(), "one click, one chat");
            assert!(view.chats.launched.is_empty());
        })
    });
}

/// Another host in front hides no news of the chat's own, and one that never
/// comes back does not keep the chat's settings and prompt for good.
#[gpui::test]
fn a_chat_on_a_host_out_of_sight_is_settled_or_forgotten(cx: &mut gpui::TestAppContext) {
    let mut peer = MockPeer::advertising(&["tab.create"]);
    let (view, cx) = launched(&mut peer, cx);
    view.update(cx, |view, _| {
        let chat = view.chats.launched.pop().unwrap();
        let late = chat.starting.deadline;
        assert_eq!(chat.seen(false, None, late), Seen::Waiting);
        assert_eq!(chat.seen(false, None, late + KEPT), Seen::Settled);
        let snapshot = view.live.snapshot.clone().unwrap();
        assert_eq!(chat.seen(true, Some(&snapshot), late), Seen::Late);
        assert_eq!(chat.seen(false, Some(&snapshot), late), Seen::Waiting);
        show_chat(view);
        let snapshot = view.live.snapshot.clone().unwrap();
        assert_eq!(chat.seen(false, Some(&snapshot), late), Seen::Settled);
        let told = Launched { told: true, ..chat };
        assert_eq!(told.seen(false, None, late), Seen::Settled);
    });
}

#[gpui::test]
fn a_one_use_fork_never_retries_a_consumed_launch(cx: &mut gpui::TestAppContext) {
    use crate::chat::resume::{Resume, SessionStart};
    let mut peer = MockPeer::advertising(&["tab.create"]);
    let (view, cx) = launched(&mut peer, cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.chats.launched[0].starting.resume = Some(Resume {
                session: SessionStart::New(sheprd_chat_protocol::thread::ThreadId::random()),
                cwd: "/example".into(),
            });
            run_out(view, cx);
            assert!(view.flash.is_some());
            assert!(view.retry_offered().is_none());
            assert!(view.chats.launched.is_empty());
        });
    });
}
