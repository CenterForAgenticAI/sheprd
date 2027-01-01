//! The chats a chat started: found by their creator, counted over its
//! composer, answered from there, and drawn in the rail's Board.

use super::overlay::open;
use crate::{
    SheprdWindow,
    chat::{Error, Route, Surface, Target, rail_tabs::Front, team::Standing},
};
use gpui::{
    Entity, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, TestAppContext,
    VisualTestContext, point, px, size,
};
use sheprd_chat_protocol::{
    Activity, ActivityKind, ActivityState, ClientMessage, Command, Cursor, EndpointId, Entry,
    EntryId, EntryKind, Permission, PermissionId, PermissionKind, PermissionOption, PlanEntry,
    PlanStatus, PullRequest, PullRequestAction, ServerMessage, Status, Tool, ToolKind, ToolStatus,
    Transcript, Turn, TurnEnd, TurnSummary,
};
use sheprd_client::{ConnectTarget, protocol::AgentStatus};
use std::sync::Arc;

mod rail;

const PARENT: &str = "w1:p1";

pub(super) fn target(id: &str) -> Target {
    Target {
        endpoint: EndpointId::random(),
        existing: None,
        pane_id: id.into(),
        route: Route::Local,
        surface: Surface::Herdr,
    }
}

fn hold(view: &mut SheprdWindow, pane: &str, transcript: Transcript) {
    let chat = view.chats.pane_mut(pane).unwrap();
    chat.connected_for_test(pane != PARENT);
    chat.session.receive(super::welcome()).unwrap();
    chat.session
        .receive(ServerMessage::Snapshot {
            cursor: Cursor::new_epoch(),
            transcript: Box::new(transcript),
        })
        .unwrap();
}

fn idle() -> Transcript {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![super::agent(1, "Done.")];
    transcript
}

/// A background shell that still runs.
fn shell() -> Activity {
    Activity {
        call_id: "shell".into(),
        detail: None,
        finished_ms: None,
        hidden_steps: Vec::new(),
        kind: ActivityKind::Shell,
        label: "npm run dev".into(),
        started_ms: 1,
        state: ActivityState::Running,
        stoppable: false,
    }
}

/// A parent, a chat of its that asks, a quiet one, and a stranger.
fn family(cx: &mut TestAppContext) -> (Entity<SheprdWindow>, impl Sized, &mut VisualTestContext) {
    let (view, peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |view, cx| {
        let parent = target(PARENT);
        let creator = parent.endpoint.chat_target();
        view.chats.reconcile(
            vec![parent, target("asks"), target("quiet"), target("stranger")],
            std::time::Instant::now(),
            &mut |_, _, _| Err(Error::Closed),
        );
        let mut lead = idle();
        lead.plan = vec![PlanEntry {
            content: "Publish it".into(),
            priority: Default::default(),
            status: PlanStatus::Pending,
        }];
        hold(view, PARENT, lead);
        hold(view, "stranger", idle());
        let child = Transcript {
            creator: Some(creator),
            ..idle()
        };
        hold(view, "quiet", child.clone());
        hold(
            view,
            "asks",
            Transcript {
                permissions: vec![Permission {
                    call_id: None,
                    guest: None,
                    id: PermissionId(1),
                    options: vec![PermissionOption {
                        id: "both".into(),
                        kind: PermissionKind::AllowOnce,
                        name: "Keep both".into(),
                    }],
                    question: None,
                    title: "Keep both?".into(),
                }],
                ..child
            },
        );
        cx.notify();
    });
    cx.simulate_resize(size(px(1400.), px(800.)));
    draw(cx);
    (view, peer, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let Some(bounds) = cx.debug_bounds(selector) else {
        panic!("{selector} is not drawn");
    };
    cx.simulate_click(bounds.center(), Modifiers::default());
    draw(cx);
}

#[gpui::test]
fn a_chat_lists_the_ones_it_started_most_urgent_first(cx: &mut TestAppContext) {
    let (view, _peer, cx) = family(cx);
    view.update(cx, |view, cx| {
        let standings = |pane: &str| {
            view.chat_team(view.chats.pane(pane).unwrap(), cx)
                .iter()
                .map(|member| (member.chat.target.pane_id.clone(), member.standing))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            standings(PARENT),
            [
                ("asks".to_owned(), Standing::Asks),
                ("quiet".to_owned(), Standing::Done)
            ]
        );
        assert!(standings("asks").is_empty());
    });
}

#[gpui::test]
fn the_strip_opens_its_rows_and_gives_way_to_the_board(cx: &mut TestAppContext) {
    let (view, _peer, cx) = family(cx);
    assert!(cx.debug_bounds("chat-team-head").is_some());
    assert!(cx.debug_bounds("chat-team-row-asks").is_none(), "folded");
    view.update(cx, |view, cx| {
        let chat = view.chats.pane_mut(PARENT).unwrap();
        chat.team.strip.set(true, crate::motion::now(), true);
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("chat-team-row-asks").is_some());
    assert!(
        cx.debug_bounds("chat-team-answer-strip-0-asks").is_some(),
        "answered without leaving the chat"
    );

    click(cx, "chat-team-board");
    view.update(cx, |view, _| {
        let tabs = &view.chats.pane(PARENT).unwrap().rail_state.tabs;
        assert_eq!(tabs.front, Front::Board);
    });
    assert!(cx.debug_bounds("chat-board").is_some());
    assert!(cx.debug_bounds("chat-board-card-asks").is_some());
    assert!(cx.debug_bounds("chat-board-card-stranger").is_none());
    assert!(cx.debug_bounds("chat-team").is_none(), "said once");
}

/// A chat at work is marked as its sidebar row is, in every set and in the
/// same color, on the Board and in the strip; one at rest keeps a still dot.
#[gpui::test]
fn a_started_chat_at_work_moves_as_in_the_sidebar(cx: &mut TestAppContext) {
    let (view, _peer, cx) = family(cx);
    view.update(cx, |view, cx| {
        let creator = Some(view.chats.pane(PARENT).unwrap().chat_target.clone());
        let status = Status::Working;
        hold(
            view,
            "stranger",
            Transcript {
                creator,
                status,
                ..idle()
            },
        );
        let chat = view.chats.pane_mut(PARENT).unwrap();
        chat.team.strip.set(true, crate::motion::now(), true);
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("chat-team-row-stranger").is_some());
    click(cx, "chat-team-board");
    for &icons in crate::config::StatusIcons::ALL {
        view.update(cx, |view, cx| {
            view.config.status_icons = icons;
            cx.notify();
        });
        draw(cx);
        let card = cx.debug_bounds("chat-board-card-stranger").unwrap();
        let mark = cx.debug_bounds("chat-board-live-stranger").unwrap();
        assert!(mark.left() >= card.left(), "{icons:?} {mark:?} {card:?}");
        assert!(mark.top() >= card.top() && mark.bottom() <= card.bottom());
        assert!(cx.debug_bounds("chat-board-live-asks").is_some());
        assert!(cx.debug_bounds("chat-board-live-quiet").is_none());
    }
    view.read_with(cx, |view, cx| {
        let indicators = view.sidebar_view.read(cx).indicators();
        assert_eq!(
            crate::chat::view::team::color(Standing::Working, &view.theme, indicators),
            indicators.color(AgentStatus::Working)
        );
    });
}

/// Many chats at work take a line each, so the ones that ask stay in sight;
/// a few say what they do. Chats whose work is over fold away.
#[gpui::test]
fn the_board_stays_short_however_many_chats_work(cx: &mut TestAppContext) {
    let (view, _peer, cx) = family(cx);
    let height = |working: usize, cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| {
            let creator = view.chats.pane(PARENT).unwrap().chat_target.clone();
            let mut panes: Vec<_> = [PARENT, "asks", "quiet", "stranger"]
                .iter()
                .map(|pane| view.chats.pane(pane).unwrap().target.clone())
                .collect();
            let names: Vec<_> = (0..working)
                .map(|index| format!("worker-{index}"))
                .collect();
            panes.extend(names.iter().map(|name| target(name)));
            view.chats
                .reconcile(panes, std::time::Instant::now(), &mut |_, _, _| {
                    Err(Error::Closed)
                });
            for name in &names {
                hold(
                    view,
                    name,
                    Transcript {
                        creator: Some(creator.clone()),
                        status: Status::Working,
                        ..idle()
                    },
                );
            }
            view.show_chat_board(PARENT, cx);
        });
        draw(cx);
        let card = cx.debug_bounds("chat-board-card-worker-0").unwrap();
        let asks = cx.debug_bounds("chat-board-card-asks").unwrap();
        assert!(asks.bottom() <= card.top(), "what asks comes first");
        card.size.height
    };
    let few = height(2, cx);
    assert!(cx.debug_bounds("chat-board-card-quiet").is_none(), "folded");
    click(cx, "chat-board-over");
    let fold = cx.debug_bounds("chat-board-over");
    let rail = cx.debug_bounds("chat-rail");
    view.update(cx, |view, _| {
        let chat = view.chats.pane_mut(PARENT).unwrap();
        assert!(chat.team.over.is_open(), "{fold:?} in {rail:?}");
        chat.team.over.set(true, crate::motion::now(), true);
    });
    draw(cx);
    assert!(cx.debug_bounds("chat-board-card-quiet").is_some());

    let many = height(14, cx);
    assert!(many < few, "{many:?} {few:?}");
    assert!(many <= px(26.), "{many:?}");
}

#[gpui::test]
fn a_press_on_a_question_that_just_came_up_is_not_an_answer(cx: &mut TestAppContext) {
    let (view, _peer, cx) = family(cx);
    view.update(cx, |view, cx| view.show_chat_board(PARENT, cx));
    draw(cx);
    let given = |view: &Entity<SheprdWindow>, cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| {
            let chat = view.chats.pane("asks").unwrap();
            let request = crate::agent_answers::Request::of(chat).unwrap();
            crate::agent_answers::Outbox::given(&request, cx).is_some()
        })
    };
    click(cx, "chat-team-answer-board-0-asks");
    assert!(!given(&view, cx));
    view.update(cx, |view, _| {
        let chat = view.chats.pane("asks").unwrap();
        chat.team.settle();
    });
    click(cx, "chat-team-answer-board-0-asks");
    assert!(given(&view, cx));
    assert!(cx.debug_bounds("chat-team-undo-board-asks").is_some());
}

/// A press on a row goes to its chat; one on or beside its buttons, or the
/// second half of a double click, does not.
#[gpui::test]
fn only_a_press_on_the_row_itself_opens_its_chat(cx: &mut TestAppContext) {
    let (view, _peer, cx) = family(cx);
    view.update(cx, |view, cx| view.show_chat_board(PARENT, cx));
    draw(cx);
    let opened = |cx: &mut VisualTestContext| {
        view.update(cx, |view, _| view.pending_navigation.take().is_some())
    };
    // Without a surface, going to a chat is noted rather than done.
    let wait = |cx: &mut VisualTestContext| {
        view.update(cx, |view, _| view.live.surface = None);
    };
    let press = |position, click_count, cx: &mut VisualTestContext| {
        wait(cx);
        cx.simulate_event(MouseDownEvent {
            position,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            position,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count,
        });
    };
    let row = cx.debug_bounds("chat-board-card-asks").unwrap();
    let title = row.origin + point(px(60.), px(16.));
    press(title, 1, cx);
    assert!(opened(cx), "the row");
    press(title, 2, cx);
    assert!(!opened(cx), "a second press");

    let buttons = cx.debug_bounds("chat-board-buttons-asks").unwrap();
    let beside = point(buttons.right() - px(2.), buttons.center().y);
    press(beside, 1, cx);
    assert!(!opened(cx), "beside the buttons");
}

/// What a chat left running keeps it in sight, as in the sidebar, and one
/// that needs a sign-in is not done either. The chip counts what is not over.
#[gpui::test]
fn only_a_chat_with_nothing_left_folds_away(cx: &mut TestAppContext) {
    let (view, _peer, cx) = family(cx);
    view.update(cx, |view, cx| view.show_chat_board(PARENT, cx));
    draw(cx);
    assert!(
        cx.debug_bounds("chat-board-open-1").is_some(),
        "one is done"
    );
    view.update(cx, |view, cx| {
        let quiet = view.chats.pane("quiet").unwrap();
        let mut transcript = quiet.session.transcript().clone();
        transcript.activities = vec![shell()];
        hold(view, "quiet", transcript);
        let member = view.chat_member(view.chats.pane("quiet").unwrap(), cx);
        assert_eq!((member.standing, member.running), (Standing::Working, 1));
        assert_eq!(member.doing.as_deref(), Some("npm run dev"));
        view.show_chat_board(PARENT, cx);
    });
    draw(cx);
    assert!(cx.debug_bounds("chat-board-live-quiet").is_some());
    assert!(cx.debug_bounds("status-background").is_some());
    assert!(cx.debug_bounds("chat-board-open-2").is_some());
    assert!(cx.debug_bounds("chat-board-over").is_none());
}

/// A row says how long its turn runs, or how long ago it ended, and nothing
/// once its transcript may be out of date.
#[gpui::test]
fn a_row_tells_the_time_only_while_its_chat_is_live(cx: &mut TestAppContext) {
    let (view, _peer, cx) = family(cx);
    view.update(cx, |view, cx| {
        // Half a minute past, so a slow run stays within the minute.
        let ago = |minutes: u64| crate::chat::now_ms().saturating_sub(minutes * 60_000 + 30_000);
        let time = |view: &SheprdWindow, cx: &gpui::App| {
            SheprdWindow::board_time(&view.chat_member(view.chats.pane("quiet").unwrap(), cx))
                .map(|text| text.replace(['\u{2068}', '\u{2069}'], ""))
        };
        let quiet = view.chats.pane("quiet").unwrap();
        let mut ended = quiet.session.transcript().clone();
        ended.entries.push(Entry {
            id: EntryId(2),
            kind: EntryKind::Turn(TurnSummary {
                model: None,
                duration_ms: 1_000,
                end: TurnEnd::Done,
                ended_ms: Some(ago(7)),
                patch: None,
                tokens: None,
            }),
        });
        let mut running = ended.clone();
        running.status = Status::Working;
        running.turn = Some(Turn {
            started_ms: ago(75),
            automated: false,
            answered: false,
        });
        hold(view, "quiet", ended);
        assert_eq!(time(view, cx).as_deref(), Some("7m"));
        hold(view, "quiet", running);
        assert_eq!(time(view, cx).as_deref(), Some("1h 15m"));

        let quiet = view.chats.pane_mut("quiet").unwrap();
        quiet.connected_for_test(false);
        assert_eq!(time(view, cx), None, "nothing keeps the time current");
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        let mut agent = snapshot.agents[0].clone();
        agent.pane_id = "quiet".into();
        agent.agent_status = AgentStatus::Working;
        snapshot.agents.push(agent);
        let member = view.chat_member(view.chats.pane("quiet").unwrap(), cx);
        assert_eq!((member.standing, member.live), (Standing::Working, false));
        assert_eq!(time(view, cx), None);
    });
}

/// Merged work does not hide what still runs, while a chat to merge or send
/// back keeps its place and its buttons and only says how much does.
#[gpui::test]
fn work_left_running_outlasts_a_merge_but_not_the_buttons(cx: &mut TestAppContext) {
    const URL: &str = "https://github.com/acme/ledger/pull/418";
    let (view, _peer, cx) = family(cx);
    view.update(cx, |view, cx| {
        let creator = view.chats.pane(PARENT).unwrap().chat_target.clone();
        let mut transcript = tested(creator, URL);
        transcript.activities = vec![shell()];
        hold(view, "quiet", transcript.clone());
        let member = view.chat_member(view.chats.pane("quiet").unwrap(), cx);
        assert_eq!((member.standing, member.running), (Standing::Ready, 1));
        let time = SheprdWindow::board_time(&member).unwrap();
        assert!(time.contains("running"), "{time}");

        transcript.pull_requests[0]
            .actions
            .push(PullRequestAction::Merged);
        hold(view, "quiet", transcript.clone());
        let member = view.chat_member(view.chats.pane("quiet").unwrap(), cx);
        assert_eq!((member.standing, member.running), (Standing::Working, 1));

        transcript.activities.clear();
        hold(view, "quiet", transcript);
        let member = view.chat_member(view.chats.pane("quiet").unwrap(), cx);
        assert_eq!(member.standing, Standing::Merged);
    });
}

/// A chat set aside keeps the transcript it had: the daemon knows better.
#[gpui::test]
fn a_chat_without_a_connection_stands_as_the_daemon_says(cx: &mut TestAppContext) {
    let (view, _peer, cx) = family(cx);
    view.update(cx, |view, cx| {
        let quiet = view.chats.pane("quiet").unwrap();
        let mut transcript = quiet.session.transcript().clone();
        transcript.activities = vec![shell()];
        hold(view, "quiet", transcript.clone());
        let quiet = view.chats.pane_mut("quiet").unwrap();
        quiet.connected_for_test(false);
        let member = view.chat_member(view.chats.pane("quiet").unwrap(), cx);
        assert_eq!((member.standing, member.running), (Standing::Unknown, 0));

        transcript.status = Status::Working;
        hold(view, "quiet", transcript);
        let member = view.chat_member(view.chats.pane("quiet").unwrap(), cx);
        assert_eq!((member.standing, member.live), (Standing::Working, true));
        let quiet = view.chats.pane_mut("quiet").unwrap();
        quiet.connected_for_test(false);
        let member = view.chat_member(view.chats.pane("quiet").unwrap(), cx);
        assert_eq!(member.standing, Standing::Unknown);

        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        let mut agent = snapshot.agents[0].clone();
        agent.pane_id = "quiet".into();
        agent.agent_status = AgentStatus::Unknown;
        snapshot.agents.push(agent);
        let member = view.chat_member(view.chats.pane("quiet").unwrap(), cx);
        assert_eq!(member.standing, Standing::Unknown);

        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot.agents.last_mut().unwrap().agent_status = AgentStatus::Done;
        let member = view.chat_member(view.chats.pane("quiet").unwrap(), cx);
        assert_eq!((member.standing, member.live), (Standing::Done, false));

        // A detached blocked chat does not show a stale permission's buttons.
        let chat = view.chats.pane_mut("asks").unwrap();
        chat.connected_for_test(false);
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        let mut asks = snapshot.agents[0].clone();
        asks.pane_id = "asks".into();
        asks.agent_status = AgentStatus::Blocked;
        snapshot.agents.push(asks);
        let member = view.chat_member(view.chats.pane("asks").unwrap(), cx);
        assert_eq!((member.standing, member.live), (Standing::Asks, false));
        assert!(member.request.is_none());
    });
}

#[gpui::test]
fn the_board_gives_way_to_the_context_without_chats(cx: &mut TestAppContext) {
    let (view, _peer, cx) = family(cx);
    view.update(cx, |view, cx| view.show_chat_board(PARENT, cx));
    view.update(cx, |view, cx| {
        let parent = view.chats.pane(PARENT).unwrap().target.clone();
        view.chats
            .reconcile(vec![parent], std::time::Instant::now(), &mut |_, _, _| {
                Err(Error::Closed)
            });
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("chat-board").is_none());
    assert!(cx.debug_bounds("chat-rail-tab-board").is_none());
    assert!(cx.debug_bounds("chat-rail-tab-context").is_some());
    assert!(cx.debug_bounds("chat-rail-customize").is_some());
}

/// A chat that edited code and tested it, then opened `url`.
fn tested(creator: String, url: &str) -> Transcript {
    let call = |id, kind, title: &str| Entry {
        id: EntryId(id),
        kind: EntryKind::Tool(Tool {
            call_id: format!("call-{id}"),
            content: Vec::new(),
            kind,
            locations: Vec::new(),
            parent: None,
            started_ms: None,
            status: ToolStatus::Completed,
            title: title.into(),
        }),
    };
    let mut pull = PullRequest::parse(url).unwrap();
    pull.actions = vec![PullRequestAction::Created];
    Transcript {
        creator: Some(creator),
        entries: vec![
            call(1, ToolKind::Edit, "Edit a.rs"),
            call(2, ToolKind::Execute, "`cargo test`"),
        ],
        pull_requests: vec![pull],
        ..idle()
    }
}

#[gpui::test]
fn only_the_pull_request_of_its_own_checkout_can_be_merged(cx: &mut TestAppContext) {
    const URL: &str = "https://github.com/acme/ledger/pull/418";
    let (view, _peer, cx) = family(cx);
    let mut green = crate::pull_request::green_fixture().unwrap();
    green.url = URL.into();
    green.number = 418;
    view.update(cx, |view, cx| {
        let creator = view.chats.pane(PARENT).unwrap().chat_target.clone();
        hold(view, "quiet", tested(creator, URL));
        // GitHub would merge it, but it is of a branch checked out elsewhere.
        let input = crate::pull_request::Input {
            checkout: None,
            repo_key: Some("/elsewhere/.git".into()),
            branch: "other".into(),
        };
        view.seed_pr(input, green.clone(), std::time::Instant::now());
        view.show_chat_board(PARENT, cx);
    });
    draw(cx);
    let member = |view: &SheprdWindow, cx: &gpui::App| {
        let team = view.chat_team(view.chats.pane(PARENT).unwrap(), cx);
        let quiet = team
            .iter()
            .find(|member| member.chat.target.pane_id == "quiet")
            .unwrap();
        (quiet.standing, quiet.own_pull, quiet.pull.is_some())
    };
    view.update(cx, |view, cx| {
        assert_eq!(member(view, cx), (Standing::Ready, false, true));
    });
    assert!(cx.debug_bounds("chat-team-merge-board-quiet").is_none());

    view.update(cx, |view, cx| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot.workspaces[0].worktree.as_mut().unwrap().key =
            crate::sidebar::layout_tests::REPO_KEY.into();
        let mut pane = snapshot.panes[0].clone();
        pane.pane_id = "quiet".into();
        pane.focused = false;
        snapshot.panes.push(pane);
        view.seed_chat_own_pull_request("quiet", green);
        assert_eq!(member(view, cx), (Standing::Ready, true, true));
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("chat-team-merge-board-quiet").is_some());

    // The host still knows the PR, but the detached chat's passing checks
    // can no longer vouch for its contents.
    view.update(cx, |view, cx| {
        view.chats
            .pane_mut("quiet")
            .unwrap()
            .connected_for_test(false);
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        let mut agent = snapshot.agents[0].clone();
        agent.pane_id = "quiet".into();
        agent.agent_status = AgentStatus::Done;
        snapshot.agents.push(agent);
        assert_eq!(member(view, cx), (Standing::Done, true, true));
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("chat-team-merge-board-quiet").is_none());
}

#[gpui::test]
fn the_board_links_the_pull_request_its_chat_is_on(cx: &mut TestAppContext) {
    const URL: &str = "https://github.com/acme/ledger/pull/418";
    let (view, _peer, cx) = family(cx);
    view.update(cx, |view, cx| view.show_chat_board(PARENT, cx));
    draw(cx);
    assert!(
        cx.debug_bounds("chat-board-pull").is_none(),
        "no pull request"
    );

    view.update(cx, |view, cx| {
        let mut lead = tested(String::new(), URL);
        lead.creator = None;
        hold(view, PARENT, lead);
        cx.notify();
    });
    draw(cx);
    click(cx, "chat-board-pull");
    assert_eq!(cx.opened_url().as_deref(), Some(URL));

    view.update(cx, |view, cx| {
        let mut lead = tested(String::new(), URL);
        lead.creator = None;
        lead.pull_requests[0].url = "https://example.com/elsewhere".into();
        hold(view, PARENT, lead);
        cx.notify();
    });
    draw(cx);
    assert!(
        cx.debug_bounds("chat-board-pull").is_none(),
        "not the address of the pull request it names"
    );
}

#[gpui::test]
fn a_chat_that_is_not_ready_is_sent_back_once_with_what_is_missing(cx: &mut TestAppContext) {
    let (view, _peer, cx) = family(cx);
    view.update(cx, |view, cx| {
        let creator = view.chats.pane(PARENT).unwrap().chat_target.clone();
        let mut failed = tested(creator, "https://github.com/acme/ledger/pull/418");
        if let EntryKind::Tool(tool) = &mut failed.entries[1].kind {
            tool.status = ToolStatus::Failed;
        }
        hold(view, "quiet", failed);
        view.show_chat_board(PARENT, cx);
    });
    draw(cx);
    assert!(
        cx.debug_bounds("chat-team-send-back-board-asks").is_none(),
        "a question is answered, not sent back"
    );
    let recorded = crate::day_journal::tests::chat_actions(|| {
        click(cx, "chat-team-send-back-board-quiet");
        // Its press shows at once, and a second one sends nothing more.
        click(cx, "chat-team-send-back-board-quiet");
    });
    assert_eq!(recorded, ["prompt"]);
    view.update(cx, |view, cx| {
        let session = &mut view.chats.pane_mut("quiet").unwrap().session;
        assert!(session.sending_prompt());
        let sent: Vec<String> = session
            .resend()
            .into_iter()
            .filter_map(|message| match message {
                ClientMessage::Command {
                    command: Command::Prompt { text, .. },
                    ..
                } => Some(text),
                _ => None,
            })
            .collect();
        assert_eq!(sent.len(), 1, "{sent:?}");
        assert!(sent[0].contains("failed: tests."), "{sent:?}");

        // Once detached, its proof may be stale, so it is not sent back.
        view.chats
            .pane_mut("quiet")
            .unwrap()
            .connected_for_test(false);
        cx.notify();
    });
    draw(cx);
    assert!(
        cx.debug_bounds("chat-team-send-back-board-quiet").is_none(),
        "detached chats are opened, not sent back"
    );
}

#[gpui::test]
fn a_row_keeps_the_name_of_its_task_whatever_the_chat_is_told_next(cx: &mut TestAppContext) {
    let (view, _peer, cx) = family(cx);
    let said = |id, text: &str| Entry {
        id: EntryId(id),
        kind: EntryKind::User {
            text: text.into(),
            files: 0,
            guest: None,
            note: None,
        },
    };
    view.update(cx, |view, cx| {
        let creator = view.chats.pane(PARENT).unwrap().chat_target.clone();
        let mut worker = tested(creator, "https://github.com/acme/ledger/pull/418");
        worker.entries.insert(0, said(20, "Dark theme\nAdd one."));
        worker.entries.push(said(21, "You changed code."));
        let named = |view: &SheprdWindow, cx: &gpui::App| {
            view.chat_member(view.chats.pane("quiet").unwrap(), cx)
                .title
        };
        hold(view, "quiet", worker.clone());
        assert_ne!(named(view, cx), "Dark theme", "the person's own prompt");
        worker.briefs = vec![sheprd_chat_protocol::Brief {
            entry: EntryId(20),
            from: None,
        }];
        hold(view, "quiet", worker);
        assert_eq!(named(view, cx), "Dark theme");
    });
}
