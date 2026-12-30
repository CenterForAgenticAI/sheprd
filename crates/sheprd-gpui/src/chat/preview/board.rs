//! The `board`, `board-many`, `board-strip`, and `board-strip-open` cases: a chat that
//! split its work over six others, one asking, one ready to merge, one with
//! a failing check, one still running, and two merged, in the rail's Board
//! and in the strip over the composer, folded and open.

use super::PANE;
use crate::{
    SheprdWindow,
    chat::{Route, Surface, Target, now_ms},
};
use sheprd_chat_protocol::{
    EndpointId, Entry, EntryId, EntryKind, Permission, PermissionId, PermissionKind,
    PermissionOption, PlanEntry, PlanStatus, PullRequest, PullRequestAction, Status, Tool,
    ToolKind, ToolStatus, Transcript,
};
use std::sync::Arc;

const REPO: &str = "acme/ledger"; // i18n: data
/// Which of [`children`] is ready to merge.
const READY: usize = 1;
/// The pull request of the chat that split the work, which its Board links.
const LEAD: u64 = 430;

fn said(id: u64, user: bool, text: &str) -> Entry {
    let text = text.to_owned();
    Entry {
        id: EntryId(id),
        kind: if user {
            EntryKind::User {
                guest: None,
                text,
                files: 0,
                note: None,
            }
        } else {
            EntryKind::Agent { text }
        },
    }
}

fn call(id: u64, kind: ToolKind, title: &str, status: ToolStatus) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Tool(Tool {
            call_id: format!("call-{id}"),
            content: Vec::new(),
            kind,
            locations: if kind == ToolKind::Edit {
                vec!["src/export.rs".into()]
            } else {
                Vec::new()
            },
            parent: None,
            started_ms: Some(now_ms().saturating_sub(600_000)),
            status,
            title: title.into(),
        }),
    }
}

/// The chat that split the work.
pub(super) fn apply(transcript: &mut Transcript) {
    transcript.agent = "Claude".into(); // i18n: data
    transcript.pull_requests = PullRequest::new(REPO, LEAD, vec![PullRequestAction::Created])
        .into_iter()
        .collect();
    // i18n: data
    transcript.entries = vec![
        said(
            1,
            true,
            "Get billing export ready to ship. Split it up where you can.", // i18n: data
        ),
        said(
            2,
            false,
            "I split it into six chats, each in its own worktree. CSV writer and Schema are merged.\n\nPDF export is ready to merge: its tests and lint passed after the last edit. Dark theme still has a failing test, so I sent it back.\n\nImport invoices needs a decision from you. The rest carries on meanwhile.", // i18n: data
        ),
    ];
    // i18n: data
    transcript.plan = [
        ("Split the export into chats", PlanStatus::Completed), // i18n: data
        ("Land the open chats", PlanStatus::InProgress),        // i18n: data
        ("Write the release notes", PlanStatus::Pending),       // i18n: data
        ("Publish 2.4", PlanStatus::Pending),                   // i18n: data
    ]
    .into_iter()
    .map(|(content, status)| PlanEntry {
        content: content.into(),
        priority: Default::default(),
        status,
    })
    .collect();
}

/// One of the chats it started, by the name its pane shows.
fn children() -> Vec<(&'static str, Transcript)> {
    use PullRequestAction::{Created, Merged};
    let edit = |id| call(id, ToolKind::Edit, "Edit export.rs", ToolStatus::Completed); // i18n: data
    let run = |id, title, status| call(id, ToolKind::Execute, title, status);
    let chat = |entries: Vec<Entry>| Transcript {
        agent: "Claude".into(), // i18n: data
        status: Status::Idle,
        entries,
        ..Transcript::default()
    };
    let pull = |number, actions: &[PullRequestAction]| {
        PullRequest::new(REPO, number, actions.to_vec())
            .into_iter()
            .collect::<Vec<_>>()
    };
    let option = |id: &str, name: &str, kind| PermissionOption {
        id: id.into(),
        kind,
        name: name.into(),
    };
    let checked = |test| {
        vec![
            edit(1),
            run(2, "`cargo test -p ledger`", test), // i18n: data
            run(3, "`cargo clippy`", ToolStatus::Completed), // i18n: data
        ]
    };
    let mut asks = chat(vec![edit(1)]);
    asks.status = Status::Working;
    // i18n: data
    asks.permissions = vec![Permission {
        call_id: None,
        guest: None,
        id: PermissionId(1),
        options: vec![
            option("both", "Keep both", PermissionKind::AllowOnce), // i18n: data
            option("merge", "Merge them", PermissionKind::Other),   // i18n: data
        ],
        question: None,
        title: "Two invoices share a number. Keep both?".into(), // i18n: data
    }];
    let mut ready = chat(checked(ToolStatus::Completed));
    ready.pull_requests = pull(418, &[Created]);
    let mut failing = chat(checked(ToolStatus::Failed));
    failing.pull_requests = pull(421, &[Created]);
    let mut working = chat(vec![
        edit(1),
        run(2, "`cargo test search`", ToolStatus::InProgress), // i18n: data
    ]);
    working.status = Status::Working;
    let mut csv = chat(checked(ToolStatus::Completed));
    csv.pull_requests = pull(412, &[Created, Merged]);
    let mut schema = chat(checked(ToolStatus::Completed));
    schema.pull_requests = pull(409, &[Created, Merged]);
    // i18n: data
    vec![
        ("Import invoices", asks), // i18n: data
        ("PDF export", ready),
        ("Dark theme", failing),  // i18n: data
        ("Search page", working), // i18n: data
        ("CSV writer", csv),
        ("Schema", schema), // i18n: data
    ]
}

/// More of them at work, for the `board-many` case.
fn crowd() -> impl Iterator<Item = (&'static str, Transcript)> {
    // i18n: data
    [
        ("Review worktree code (PR #430)", 2), // i18n: data
        ("Forum plugin permissions", 8),       // i18n: data
        ("Relay reconnect after sleep", 0),    // i18n: data
        ("Windows installer signing", 14),     // i18n: data
        ("Docs for chat pokes", 1),            // i18n: data
        ("Metrics page unload", 3),            // i18n: data
        ("Audit log columns", 21),             // i18n: data
        ("Rename the ledger crate", 75),       // i18n: data
    ]
    .into_iter()
    .map(|(name, minutes)| {
        let mut transcript = Transcript {
            agent: "Claude".into(), // i18n: data
            status: Status::Working,
            ..Transcript::default()
        };
        transcript.turn = Some(sheprd_chat_protocol::Turn {
            started_ms: now_ms().saturating_sub(minutes * 60_000),
            automated: false,
            answered: false,
        });
        (name, transcript)
    })
}

/// A pane observed rather than run by Sheprd, which needs no daemon's word.
fn target(pane: &str) -> Target {
    Target {
        existing: Some(crate::chat::existing::Binding {
            pane_id: pane.into(),
            agent: sheprd_chat_protocol::Agent::Claude,
            session_id: "synthetic-preview-session".into(),
            herdr_session: None,
            pid: 1,
            shell_pid: 1,
            started_ticks: 1,
        }),
        pane_id: pane.into(),
        endpoint: EndpointId::random(),
        route: Route::Local,
        surface: Surface::Herdr,
    }
}

/// The same chats for the Overview, over panes `lead` and `board-0` on.
pub(crate) fn seed_overview(view: &mut SheprdWindow, lead: &str) -> anyhow::Result<()> {
    let mut transcript = Transcript {
        status: Status::Working,
        ..Transcript::default()
    };
    apply(&mut transcript);
    let lead = target(lead);
    let creator = lead.endpoint.chat_target();
    view.chats.preview(lead, transcript)?;
    for (index, (_, mut transcript)) in children().into_iter().enumerate() {
        transcript.creator = Some(creator.clone());
        let pane = format!("board-{index}");
        view.chats.preview_beside(target(&pane), transcript)?;
    }
    #[cfg(feature = "mockup")]
    seed_pull(view)?;
    Ok(())
}

pub(super) fn seed(view: &mut SheprdWindow, case: &str) -> anyhow::Result<()> {
    let Some(creator) = view.chats.pane(PANE).map(|chat| chat.chat_target.clone()) else {
        return Ok(());
    };
    let mut snapshot = view.live.snapshot.as_deref().cloned();
    let mut started = children();
    if case == "board-many" {
        started.extend(crowd());
    }
    for (index, (name, mut transcript)) in started.into_iter().enumerate() {
        let pane_id = format!("board-{index}");
        if let Some(snapshot) = &mut snapshot
            && let (Some(agent), Some(pane)) = (snapshot.agents.first(), snapshot.panes.first())
        {
            let (mut agent, mut pane) = (agent.clone(), pane.clone());
            agent.pane_id = pane_id.clone();
            agent.name = Some(name.into());
            pane.pane_id = pane_id.clone();
            pane.label = Some(name.into());
            pane.focused = false;
            // The ready one works in a checkout of its own, whose pull
            // request is the only one it can merge from here.
            if index == READY
                && let Some(mut workspace) = snapshot.workspaces.first().cloned()
            {
                workspace.workspace_id = pane_id.clone();
                workspace.new_workspace_cwd = "/preview/ledger-pdf".into();
                workspace.branch = Some("feat/pdf-export".into());
                workspace.worktree = None;
                workspace.focused = false;
                pane.workspace_id = pane_id.clone();
                agent.workspace_id = pane_id.clone();
                snapshot.workspaces.push(workspace);
            }
            snapshot.agents.push(agent);
            snapshot.panes.push(pane);
        }
        transcript.creator = Some(creator.clone());
        view.chats.preview_beside(target(&pane_id), transcript)?;
    }
    if let Some(snapshot) = &mut snapshot {
        if let Some(pane) = snapshot.panes.first_mut() {
            pane.label = Some("Billing export".into()); // i18n: data
        }
        view.live.snapshot = Some(Arc::new(snapshot.clone()));
        view.endpoints[0].live = view.live.clone();
    }
    #[cfg(feature = "mockup")]
    seed_pull(view)?;
    if let Some(chat) = view.chats.pane_mut(PANE) {
        chat.team
            .strip
            .set(case == "board-strip-open", crate::motion::now(), true);
        if matches!(case, "board" | "board-many") {
            chat.rail = true;
            chat.rail_state.pinned_open = true;
            chat.rail_state.tabs.front = crate::chat::rail_tabs::Front::Board;
        }
    }
    if matches!(case, "board" | "board-many") {
        view.chat_rail_width.restore(Some(400.));
    }
    Ok(())
}

/// That GitHub would merge the ready one's pull request now.
#[cfg(feature = "mockup")]
fn seed_pull(view: &mut SheprdWindow) -> anyhow::Result<()> {
    let mut pr = crate::pull_request::green_fixture()?;
    pr.number = 418;
    pr.url = PullRequest::url_of(REPO, 418);
    let input = crate::pull_request::Input {
        checkout: None,
        repo_key: Some("/preview/.git".into()),
        branch: "preview-418".into(),
    };
    view.seed_chat_own_pull_request(&format!("board-{READY}"), pr.clone());
    view.menu
        .pr_cache
        .seed(input, pr, std::time::Instant::now());
    let mut lead = crate::pull_request::green_fixture()?;
    lead.number = LEAD;
    lead.url = PullRequest::url_of(REPO, LEAD);
    lead.title = "feat(billing): ship the billing export".into(); // i18n: data
    let input = crate::pull_request::Input {
        checkout: None,
        repo_key: Some("/preview/.git".into()),
        branch: "preview-430".into(),
    };
    view.menu
        .pr_cache
        .seed(input, lead, std::time::Instant::now());
    Ok(())
}
