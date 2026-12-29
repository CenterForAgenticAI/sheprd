//! Getting the branch's pull request ready from the rail: the card's Get
//! ready and Stop, what they send, and Stop in the folded section's header.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::{SheprdWindow, chat::rail_folds::RailSection};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use sheprd_chat_protocol::{
    Command, CommandId, PullRequest, PullRequestAction, RailBadge, RailPanel, Rejection, Turn,
    prs_ready::{PANEL_ID, State},
};
use sheprd_client::ConnectTarget;
use sheprd_remote_control::control::shortcuts::prs_ready::{STOPPED, starts};

const OWN: &str = "https://github.com/sheprd-labs/herdr-gpui/pull/1400";
const CARD: &str = "chat-rail-ready-card";
const START: &str = "chat-rail-ready-start";
const STOP: &str = "chat-rail-ready-stop";
const STOP_FOLDED: &str = "chat-rail-ready-stop-folded";

fn chat(panels: Vec<RailPanel>) -> Transcript {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![agent(1, "Opened it.")];
    let mut pull = PullRequest::parse(OWN).unwrap();
    pull.actions = vec![PullRequestAction::Created];
    transcript.pull_requests = vec![pull];
    transcript.rail_panels = panels;
    transcript
}

fn panel(state: State) -> RailPanel {
    RailPanel {
        id: PANEL_ID.into(),
        title: "Get PRs ready".into(),
        icon: None,
        badge: Some(RailBadge {
            text: state.badge().into(),
            tone: Default::default(),
        }),
        pinned: true,
        below_header: None,
        body: Vec::new(),
    }
}

fn snapshot(transcript: Transcript, epoch: u128) -> ServerMessage {
    ServerMessage::Snapshot {
        cursor: cursor(epoch, 0),
        transcript: Box::new(transcript),
    }
}

/// The chat, its branch's pull request known as `pr`.
fn show(
    view: &Entity<SheprdWindow>,
    program: &Program,
    transcript: Transcript,
    mut pr: crate::pull_request::PullRequest,
    cx: &mut VisualTestContext,
) -> Peer {
    view.update(cx, |view, _| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        let tree = snapshot.workspaces[0].worktree.as_mut().unwrap();
        tree.key = crate::sidebar::layout_tests::REPO_KEY.into();
    });
    let stream = attach_with(view, program, snapshot(transcript, 1), cx);
    pr.url = OWN.into();
    view.update(cx, |view, cx| {
        view.seed_chat_own_pull_request("w1:p1", pr);
        cx.notify();
    });
    poll(view, program, cx);
    stream
}

fn click(
    view: &Entity<SheprdWindow>,
    program: &Program,
    selector: &'static str,
    cx: &mut VisualTestContext,
) {
    let button = cx.debug_bounds(selector).expect(selector);
    cx.simulate_click(button.center(), Modifiers::default());
    poll(view, program, cx);
}

/// The next `count` commands that ask the chat for something.
fn sent(stream: &mut Peer, count: usize) -> Vec<(CommandId, Command)> {
    std::iter::from_fn(|| read(stream))
        .filter_map(|message| match message {
            ClientMessage::Command { command, id } => Some((id, command)),
            _ => None,
        })
        .filter(|(_, command)| {
            matches!(
                command,
                Command::SetPrsReady { .. }
                    | Command::Prompt { .. }
                    | Command::Cancel
                    | Command::Unqueue { .. }
            )
        })
        .take(count)
        .collect()
}

#[gpui::test]
fn get_ready_watches_the_pull_request_and_asks_the_agent(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let failing = crate::pull_request::ci_fixture().unwrap();
    let mut stream = show(&view, &program, chat(Vec::new()), failing, cx);
    view.update(cx, |view, cx| view.set_chat_autopilot("w1:p1", true, cx));
    assert!(cx.debug_bounds(CARD).is_some());
    assert!(cx.debug_bounds(STOP).is_none());

    click(&view, &program, START, cx);
    // It shows at once, before the chat program answers.
    assert!(cx.debug_bounds(STOP).is_some());
    assert!(cx.debug_bounds(START).is_none());
    view.read_with(cx, |view, _| {
        let phase = view.chats.pane("w1:p1").unwrap().autopilot.phase();
        assert_eq!(
            phase,
            sheprd_remote_control::control::autopilot::Phase::Off,
            "Auto would fix the same things"
        );
    });
    let commands = sent(&mut stream, 2);
    let (asked, Command::SetPrsReady { state, urls }) = &commands[0] else {
        panic!("{commands:?}");
    };
    assert_eq!((*state, &urls[..]), (State::On, &[OWN.to_owned()][..]));
    assert!(
        matches!(&commands[1].1, Command::Prompt { text, .. } if starts(text) && text.contains(OWN))
    );

    // A program that cannot do it takes the card back.
    let refused = ServerMessage::Ack {
        id: *asked,
        rejected: Some(Rejection::Unsupported),
    };
    send(&mut stream, &refused);
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds(START).is_some()
    });
}

#[gpui::test]
fn the_card_replaces_the_panel_and_stop_works_folded(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let pull = PullRequest::parse(OWN).unwrap();
    let mut transcript = chat(vec![panel(State::On)]);
    transcript.status = Status::Working;
    transcript.turn = Some(Turn { started_ms: 1 });
    transcript.entries.push(Entry {
        id: EntryId(2),
        kind: EntryKind::User {
            files: 0,
            guest: None,
            note: None,
            text: sheprd_remote_control::control::shortcuts::prs_ready::prompt(&pull),
        },
    });
    // Even with nothing left to fix, it shows and stops.
    let green = crate::pull_request::green_fixture().unwrap();
    let mut stream = show(&view, &program, transcript, green, cx);
    assert!(cx.debug_bounds(STOP).is_some());
    assert!(cx.debug_bounds(STOP_FOLDED).is_none());
    view.read_with(cx, |view, _| {
        let chat = view.chats.pane("w1:p1").unwrap();
        assert!(view.prs_ready_card_shows(chat, PANEL_ID));
        assert!(!view.prs_ready_card_shows(chat, "tests"));
    });

    let index = RailSection::PullRequests.index();
    let header: &'static str = Box::leak(format!("chat-rail-section-{index}").into_boxed_str());
    click(&view, &program, header, cx);
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds(STOP).is_none()
    });
    click(&view, &program, STOP_FOLDED, cx);
    assert!(cx.debug_bounds(STOP_FOLDED).is_none(), "it stopped at once");
    view.read_with(cx, |view, _| {
        assert!(
            view.chat_rail_folded
                .iter()
                .any(|key| key == "pull_requests")
        );
    });
    let commands: Vec<_> = sent(&mut stream, 3)
        .into_iter()
        .map(|(_, sent)| sent)
        .collect();
    assert!(
        matches!(&commands[..], [
            Command::SetPrsReady { state: State::Stopped, .. },
            Command::Cancel,
            Command::Prompt { text, .. },
        ] if text == STOPPED),
        "{commands:?}"
    );
}

#[gpui::test]
fn the_card_shows_only_with_something_to_do(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let green = crate::pull_request::green_fixture().unwrap();
    let _stream = show(&view, &program, chat(vec![panel(State::Done)]), green, cx);
    assert!(cx.debug_bounds("chat-rail-verdict").is_some());
    assert!(cx.debug_bounds(CARD).is_none());
    view.read_with(cx, |view, _| {
        let chat = view.chats.pane("w1:p1").unwrap();
        assert!(
            !view.prs_ready_card_shows(chat, PANEL_ID),
            "done, the panel offers the merges"
        );
    });
}
