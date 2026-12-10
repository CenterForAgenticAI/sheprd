//! Agent rail buttons that act on a pull request: each shows only while one
//! of its conditions holds by the app's own lookups, a send button sends its
//! prompt to the agent on click, and a merge button asks for a second click
//! before it merges.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::chat::rail_merge::{self, MergeButton};
use gpui::{Modifiers, TestAppContext};
use sheprd_chat_protocol::{
    Command, RailAction, RailButton, RailComponent, RailListItem, RailPanel, RailTone, RailWhen,
};
use sheprd_client::ConnectTarget;
use std::time::Instant;

const READY: &str = "https://github.com/sheprd-labs/herdr-gpui/pull/2106";
const CONFLICTING: &str = "https://github.com/sheprd-labs/herdr-gpui/pull/2108";

fn button(label: &str, action: RailAction, when: RailWhen) -> RailButton {
    RailButton {
        label: label.into(),
        tone: RailTone::Accent,
        action,
        when: vec![when],
    }
}

fn panel() -> RailPanel {
    let merge = |url: &str| RailAction::MergePullRequest { url: url.into() };
    let send = |text: &str| RailAction::Send {
        prompt: text.into(),
    };
    RailPanel {
        id: "ship".into(),
        title: "Ship".into(),
        icon: None,
        badge: None,
        pinned: true,
        below_header: None,
        body: vec![
            RailComponent::Actions {
                buttons: vec![
                    button(
                        "Merge PR",
                        merge(READY),
                        RailWhen::PrReady { url: READY.into() },
                    ),
                    button(
                        "Merge it too",
                        merge(CONFLICTING),
                        RailWhen::PrReady {
                            url: CONFLICTING.into(),
                        },
                    ),
                    button(
                        "Fix this",
                        send("Resolve the conflicts on #2108"),
                        RailWhen::PrConflicts {
                            url: CONFLICTING.into(),
                        },
                    ),
                    button(
                        "Fix that",
                        send("Nothing to fix"),
                        RailWhen::PrConflicts { url: READY.into() },
                    ),
                ],
            },
            // A row shows no prompt before its click, so its send only drafts.
            RailComponent::List {
                id: None,
                items: vec![RailListItem {
                    title: "Ask about #2108".into(),
                    subtitle: None,
                    dot: RailTone::Normal,
                    value: None,
                    spark: None,
                    badge: None,
                    action: Some(send("Explain the conflict on #2108")),
                    mono: false,
                }],
            },
        ],
    }
}

#[gpui::test]
fn buttons_follow_the_pull_requests_and_act_on_click(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    cx.update(|_, cx| {
        view.update(cx, |window, _| {
            let input = |branch: &str| crate::pull_request::Input {
                checkout: None,
                repo_key: Some("/work/.git".into()),
                branch: branch.into(),
            };
            let mut ready = crate::pull_request::green_fixture().unwrap();
            ready.url = READY.into();
            ready.number = 2106;
            let mut conflicting = crate::pull_request::green_fixture().unwrap();
            conflicting.url = CONFLICTING.into();
            conflicting.number = 2108;
            conflicting.merge_state_status = crate::pull_request::MergeState::Dirty;
            let now = Instant::now();
            window.menu.pr_cache.seed(input("ready"), ready, now);
            window
                .menu
                .pr_cache
                .seed(input("conflicting"), conflicting, now);
        });
    });
    let program = Program::new();
    let ServerMessage::Snapshot {
        cursor,
        mut transcript,
    } = snapshot(cursor(1, 0), vec![agent(1, "Ready when you are.")])
    else {
        unreachable!("snapshot returns a Snapshot");
    };
    transcript.status = Status::Idle;
    transcript.rail_panels = vec![panel()];
    let mut stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot { cursor, transcript },
        cx,
    );
    assert!(cx.debug_bounds("chat-rail-panel-ship").is_some());

    // Each shows only while its condition holds.
    assert!(
        cx.debug_bounds("rail-btn-ship-0-0").is_some(),
        "#2106 is ready"
    );
    assert!(
        cx.debug_bounds("rail-btn-ship-0-1").is_none(),
        "#2108 conflicts"
    );
    assert!(
        cx.debug_bounds("rail-btn-ship-0-2").is_some(),
        "so it can be fixed"
    );
    assert!(cx.debug_bounds("rail-btn-ship-0-3").is_none());

    // A send button first shows its whole prompt; only Send sends it.
    let fix = cx.debug_bounds("rail-btn-ship-0-2").unwrap();
    cx.simulate_click(fix.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(
        cx.debug_bounds("rail-send-confirm-rail-btn-ship-0-2")
            .is_some(),
        "the prompt shows before it goes"
    );
    let cancel = cx
        .debug_bounds("rail-send-cancel-rail-btn-ship-0-2")
        .unwrap();
    cx.simulate_click(cancel.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(
        cx.debug_bounds("rail-send-confirm-rail-btn-ship-0-2")
            .is_none()
    );
    cx.simulate_click(fix.center(), Modifiers::default());
    poll(&view, &program, cx);
    let send = cx.debug_bounds("rail-send-go-rail-btn-ship-0-2").unwrap();
    cx.simulate_click(send.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(
        cx.debug_bounds("rail-send-confirm-rail-btn-ship-0-2")
            .is_none()
    );
    let prompt = std::iter::from_fn(|| read(&mut stream)).find_map(|message| match message {
        ClientMessage::Command {
            command: Command::Prompt { text, .. },
            ..
        } => Some(text),
        _ => None,
    });
    assert_eq!(prompt.as_deref(), Some("Resolve the conflicts on #2108"));

    let row = cx.debug_bounds("rail-list-ship-1-0").unwrap();
    cx.simulate_click(row.center(), Modifiers::default());
    poll(&view, &program, cx);
    let draft = view.read_with(cx, |window, cx| {
        let pane = window.chats.pane("w1:p1").unwrap();
        pane.composer.as_ref().unwrap().read(cx).text().to_owned()
    });
    assert_eq!(draft, "Explain the conflict on #2108");

    // A merge button's first click only arms it.
    let state = |cx: &mut gpui::VisualTestContext| {
        view.read_with(cx, |window, _| {
            let pr = window.menu.pr_cache.by_url(READY);
            let armed = rail_merge::Armed {
                pane: "w1:p1",
                button: "rail-btn-ship-0-0",
                url: READY,
            };
            window
                .rail_merge
                .button(armed, pr.as_deref(), Instant::now())
        })
    };
    assert_eq!(state(cx), MergeButton::Ready);
    let merge = cx.debug_bounds("rail-btn-ship-0-0").unwrap();
    cx.simulate_click(merge.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert_eq!(state(cx), MergeButton::Confirm);

    // The second reads it afresh to merge; signed out of GitHub here, it
    // says why it cannot.
    cx.simulate_click(merge.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert_eq!(state(cx), MergeButton::Ready, "the confirmation is used");
    let flash = view.read_with(cx, |window, _| {
        window
            .flash
            .as_ref()
            .map(|(flash, _)| flash.text.to_string())
    });
    assert!(
        flash
            .as_deref()
            .is_some_and(|text| text.starts_with("Could not merge")),
        "{flash:?}"
    );
}
