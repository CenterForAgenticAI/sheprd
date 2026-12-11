//! The rail's Pull requests section: shown once the agent worked on one,
//! a row for each, and a click opens the pull request's page in the browser.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::chat::rail_folds::RailSection;
use gpui::{Modifiers, TestAppContext};
use sheprd_chat_protocol::{
    Change, PullRequest, PullRequestAction, Tool, ToolContent, ToolKind, ToolStatus,
};
use sheprd_client::ConnectTarget;

const URL: &str = "https://github.com/sheprd-labs/herdr-gpui/pull/1446";

/// The section's header, by the selector `render_chat_rail_section` gives it.
fn section() -> &'static str {
    let index = RailSection::PullRequests.index();
    Box::leak(format!("chat-rail-section-{index}").into_boxed_str())
}

fn idle(entries: Vec<Entry>) -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = entries;
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

#[gpui::test]
fn a_pull_request_the_agent_worked_on_gets_a_section_and_opens_on_click(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, idle(vec![agent(1, "Opening it.")]), cx);
    assert!(cx.debug_bounds(section()).is_none(), "nothing to list yet");

    let mut pull = PullRequest::parse(URL).unwrap();
    pull.actions = vec![PullRequestAction::Created];
    send(
        &mut stream,
        &ServerMessage::Change {
            change: Change::PullRequest { pull_request: pull },
            cursor: cursor(1, 1),
        },
    );
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-rail-pull-request-0").is_some()
    });
    assert!(
        cx.debug_bounds("chat-rail").is_some(),
        "the rail shows for it"
    );
    assert!(cx.debug_bounds(section()).is_some());

    // Nothing lists it in the app, so its page opens.
    let row = cx.debug_bounds("chat-rail-pull-request-0").unwrap();
    cx.simulate_click(row.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert_eq!(cx.opened_url().as_deref(), Some(URL));
}

/// The Pull requests section's item for the pull request at `URL`.
fn listed_pull_request() -> crate::orchestrator::Item {
    use crate::orchestrator::{Item, ItemKey, Provider, PullRequest, SourceKey};
    Item {
        key: ItemKey {
            source: SourceKey {
                provider: Provider::Github,
                host: "github.com".into(),
                repository: "sheprd-labs/herdr-gpui".into(),
            },
            native_id: "pr/1446".into(),
        },
        identifier: "#1446".into(),
        title: "Listed in the section".into(),
        description: None,
        acceptance: None,
        state: "open".into(),
        url: Some(URL.into()),
        author: None,
        assignee: None,
        labels: Vec::new(),
        parent_id: None,
        blocked_by: Vec::new(),
        priority: None,
        created_at: None,
        updated_at: None,
        pull_request: Some(PullRequest {
            number: 1446,
            additions: None,
            deletions: None,
            base_ref: "main".into(),
            head_ref: "topic".into(),
            base_sha: String::new(),
            head_sha: String::new(),
            head_repository: None,
        }),
        activity: None,
    }
}

#[gpui::test]
fn a_pull_request_the_section_lists_still_opens_its_page(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    cx.update(|_, cx| {
        view.update(cx, |window, cx| {
            window.config.sidebar_style.activity_bar = true;
            let id = window.sections_view(cx);
            window.activity.section_view = Some(id);
            let specs = window.repo_specs();
            let section = window.section_view().unwrap();
            section.update(cx, |section, cx| {
                section.set_repos(specs, cx);
                section.seed_test_snapshot(vec![listed_pull_request()], Vec::new(), Vec::new(), cx);
            });
        });
    });
    let program = Program::new();
    let ServerMessage::Snapshot {
        cursor,
        mut transcript,
    } = idle(vec![agent(1, "Opened it.")])
    else {
        unreachable!("idle is a snapshot");
    };
    let mut pull = PullRequest::parse(URL).unwrap();
    pull.actions = vec![PullRequestAction::Created];
    transcript.pull_requests = vec![pull];
    let _stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot { cursor, transcript },
        cx,
    );
    let panel = view.read_with(cx, |window, _| window.activity_panel());

    let row = cx.debug_bounds("chat-rail-pull-request-0").expect("row");
    cx.simulate_click(row.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert_eq!(cx.opened_url().as_deref(), Some(URL));
    view.read_with(cx, |window, cx| {
        assert_eq!(window.activity_panel(), panel, "the section stays closed");
        let section = window.section_view().unwrap();
        assert!(
            section.read(cx).open_detail_key().is_none(),
            "the section opens no page for it"
        );
    });
}

#[gpui::test]
fn pull_requests_lead_the_rail_above_the_changed_files(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let edit = Entry {
        id: EntryId(1),
        kind: EntryKind::Tool(Tool {
            call_id: "call".into(),
            content: vec![ToolContent::Diff {
                path: "/work/src/lib.rs".into(),
                old: Some("a\n".into()),
                new: "b\n".into(),
            }],
            kind: ToolKind::Edit,
            locations: Vec::new(),
            parent: None,
            started_ms: None,
            status: ToolStatus::Completed,
            title: "Edit".into(),
        }),
    };
    let ServerMessage::Snapshot {
        cursor,
        mut transcript,
    } = idle(vec![edit])
    else {
        unreachable!("idle is a snapshot");
    };
    let mut pull = PullRequest::parse(URL).unwrap();
    pull.actions = vec![PullRequestAction::Created];
    transcript.pull_requests = vec![pull];
    let _stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot { cursor, transcript },
        cx,
    );

    let changed = format!("chat-rail-section-{}", RailSection::Changed.index());
    let changed = Box::leak(changed.into_boxed_str());
    let pulls = cx.debug_bounds(section()).expect("pull requests section");
    let files = cx.debug_bounds(changed).expect("changed section");
    assert!(
        pulls.top() < files.top(),
        "pull requests {pulls:?} lead the changed files {files:?}"
    );
}

#[gpui::test]
fn only_the_branchs_pull_request_leads_and_the_rest_are_mentioned(cx: &mut TestAppContext) {
    const OWN: &str = "https://github.com/sheprd-labs/herdr-gpui/pull/1400";
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |view, _| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        let tree = snapshot.workspaces[0].worktree.as_mut().unwrap();
        tree.key = crate::sidebar::layout_tests::REPO_KEY.into();
    });
    let program = Program::new();
    let ServerMessage::Snapshot {
        cursor,
        mut transcript,
    } = idle(vec![agent(1, "Opened another.")])
    else {
        unreachable!("idle is a snapshot");
    };
    let pull = |url, action| {
        let mut pull = PullRequest::parse(url).unwrap();
        pull.actions = vec![action];
        pull
    };
    // The newest, which the agent created, is not this branch's.
    transcript.pull_requests = vec![
        pull(OWN, PullRequestAction::Viewed),
        pull(URL, PullRequestAction::Created),
    ];
    let _stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot { cursor, transcript },
        cx,
    );
    let opens = |row: &'static str, cx: &mut gpui::VisualTestContext| {
        let row = cx.debug_bounds(row).expect("row");
        cx.simulate_click(row.center(), Modifiers::default());
        poll(&view, &program, cx);
        cx.opened_url()
    };
    // Until a lookup answers, none is known to be the branch's.
    let heading = cx.debug_bounds("chat-rail-mentioned").expect("heading");
    let first = cx.debug_bounds("chat-rail-pull-request-0").expect("row");
    assert!(heading.top() < first.top());
    assert_eq!(opens("chat-rail-pull-request-0", cx).as_deref(), Some(URL));

    view.update(cx, |view, cx| {
        let mut pr = crate::pull_request::fixture().unwrap();
        pr.url = OWN.into();
        view.seed_chat_own_pull_request("w1:p1", pr);
        cx.notify();
    });
    poll(&view, &program, cx);
    let own = cx.debug_bounds("chat-rail-pull-request-0").expect("row");
    let heading = cx.debug_bounds("chat-rail-mentioned").expect("heading");
    let other = cx.debug_bounds("chat-rail-pull-request-1").expect("row");
    assert!(own.top() < heading.top() && heading.top() < other.top());
    assert_eq!(opens("chat-rail-pull-request-0", cx).as_deref(), Some(OWN));
    assert_eq!(opens("chat-rail-pull-request-1", cx).as_deref(), Some(URL));
}

#[gpui::test]
fn the_branchs_ready_pull_request_offers_merge_now(cx: &mut TestAppContext) {
    use crate::chat::rail_merge::{Armed, MERGE_NOW, MergeButton};
    use std::time::Instant;
    const OWN: &str = "https://github.com/sheprd-labs/herdr-gpui/pull/1400";
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |view, _| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        let tree = snapshot.workspaces[0].worktree.as_mut().unwrap();
        tree.key = crate::sidebar::layout_tests::REPO_KEY.into();
    });
    let program = Program::new();
    let ServerMessage::Snapshot {
        cursor,
        mut transcript,
    } = idle(vec![agent(1, "Opened it.")])
    else {
        unreachable!("idle is a snapshot");
    };
    let mut pull = PullRequest::parse(OWN).unwrap();
    pull.actions = vec![PullRequestAction::Created];
    transcript.pull_requests = vec![pull];
    let _stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot { cursor, transcript },
        cx,
    );
    let seed = |pr: crate::pull_request::PullRequest, cx: &mut gpui::VisualTestContext| {
        view.update(cx, |view, cx| {
            view.seed_chat_own_pull_request("w1:p1", pr);
            cx.notify();
        });
        poll(&view, &program, cx);
    };

    // Its checks have not all passed: nothing to merge yet.
    let mut pr = crate::pull_request::fixture().unwrap();
    pr.url = OWN.into();
    seed(pr, cx);
    assert!(cx.debug_bounds("chat-rail-pull-request-0").is_some());
    assert!(cx.debug_bounds(MERGE_NOW).is_none(), "not ready");

    // Green and clean, it offers the merge; the first click only arms it.
    let mut pr = crate::pull_request::green_fixture().unwrap();
    pr.url = OWN.into();
    seed(pr, cx);
    let button = cx.debug_bounds(MERGE_NOW).expect("merge now");
    let state = |cx: &mut gpui::VisualTestContext| {
        view.read_with(cx, |window, _| {
            let pr = window.rail_pull_request(OWN);
            let armed = Armed {
                pane: "w1:p1",
                button: MERGE_NOW,
                url: OWN,
            };
            window
                .rail_merge
                .button(armed, pr.as_deref(), Instant::now())
        })
    };
    assert_eq!(state(cx), MergeButton::Ready);
    cx.simulate_click(button.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert_eq!(state(cx), MergeButton::Confirm);
    assert!(cx.debug_bounds(MERGE_NOW).is_some(), "it waits for the second");
}
