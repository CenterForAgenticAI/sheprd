use super::*;
use crate::browser::is_herdr_app;
use sheprd_backend::{RunState, TerminalInfo};
use sheprd_session::{Keeper, Workspace};
use sheprd_t3::shell::{Project, Shell};
use std::collections::{BTreeMap, HashMap};

const ENV: &str = "env-1";

fn project_row(id: &str, title: &str) -> Project {
    Project {
        default_model_selection: None,
        id: id.into(),
        title: title.into(),
        workspace_root: format!("/code/{title}"),
    }
}

fn thread(id: &str, project: &str, title: &str, updated: &str) -> ThreadSummary {
    ThreadSummary {
        id: id.into(),
        project_id: project.into(),
        title: title.into(),
        provider_instance_id: Some("codex".into()),
        status: Some("completed".into()),
        pending_runtime_request: None,
        updated_at: Some(updated.into()),
    }
}

fn listing(opened: &[(&str, &str)]) -> Listing {
    let mut shell = Shell::default();
    for project in [
        project_row("p-beta", "beta"),
        project_row("p-alpha", "alpha"),
    ] {
        shell.projects.insert(project.id.clone(), project);
    }
    for row in [
        thread(
            "t1",
            "p-alpha",
            "Fix login redirect",
            "2026-12-01T10:00:00Z",
        ),
        thread("t2", "p-alpha", "Add dark mode", "2026-12-02T10:00:00Z"),
        thread("t3", "p-beta", "Refactor parser", "2026-12-01T09:00:00Z"),
    ] {
        shell.threads.insert(row.id.clone(), row);
    }
    Listing {
        environment: ENV.into(),
        shell,
        opened: (opened.iter())
            .map(|(thread, terminal)| ((*thread).to_owned(), TerminalId::new(*terminal).unwrap()))
            .collect(),
    }
}

#[test]
fn projects_become_workspaces_in_title_order_and_only_open_threads_tabs() {
    let spaces = project(&listing(&[("t1", "core:t9")]));
    let labels: Vec<_> = spaces
        .spaces
        .iter()
        .map(|space| space.label.as_str())
        .collect();
    assert_eq!(labels, ["alpha", "beta"]);
    let alpha = &spaces.spaces[0];
    assert_eq!(alpha.id, t3_id(ENV, "p-alpha"));
    assert_eq!(alpha.cwd, "/code/alpha");
    assert!(
        is_herdr_app(&alpha.id),
        "T3 workspaces are read-only mirrors"
    );
    // Only the thread whose chat runs has a tab; the rest are agents.
    assert_eq!(alpha.tabs.len(), 1);
    assert_eq!(alpha.tabs[0].id, t3_id(ENV, "t1"));
    assert_eq!(alpha.tabs[0].name.as_deref(), Some("Fix login redirect"));
    assert!(spaces.spaces[1].tabs.is_empty());
    // Every project and thread is listed, so one closed here stays hidden.
    for id in ["p-alpha", "p-beta", "t1", "t2", "t3"] {
        assert!(spaces.listed.contains(&t3_id(ENV, id)), "{id}");
    }
}

fn workspace(id: String) -> Workspace {
    Workspace {
        ahead_behind: None,
        branch: None,
        cwd: String::new(),
        custom_label: true,
        id,
        keeper: Keeper::App,
        label: String::new(),
        status: AgentStatus::Unknown,
        tabs: Vec::new(),
        tokens: Vec::new(),
        worktree: None,
    }
}

#[test]
fn threads_are_agents_of_shown_projects_newest_first() {
    let listing = listing(&[("t1", "core:t9")]);
    // beta was closed here, so only alpha is in the session.
    let session = Session {
        workspaces: vec![workspace(t3_id(ENV, "p-alpha"))],
        ..Session::default()
    };
    let names = |session: &Session| -> Vec<String> {
        (agents(&listing, session).into_iter())
            .map(|agent| agent.name)
            .collect()
    };
    // t3's project is not shown; t1's chat runs but reports no agent.
    assert_eq!(names(&session), ["Add dark mode", "Fix login redirect"]);
    let first = &agents(&listing, &session)[0];
    assert_eq!(first.pane, "t3-thread:t2");
    assert_eq!(first.workspace, t3_id(ENV, "p-alpha"));
    // Once t1's chat reports itself, it is listed once, as its own agent.
    let mut reporting = session.clone();
    reporting.agents.push(Agent {
        focused: false,
        identity: None,
        name: "chat".into(),
        pane: "core:t9".into(),
        status: AgentStatus::Idle,
        tab: "4".into(),
        workspace: t3_id(ENV, "p-alpha"),
    });
    assert_eq!(names(&reporting), ["Add dark mode"]);
}

#[test]
fn status_follows_the_thread() {
    let mut row = thread("t", "p", "x", "");
    assert_eq!(status(&row), AgentStatus::Idle);
    row.status = Some("running".into());
    assert_eq!(status(&row), AgentStatus::Working);
    row.pending_runtime_request = Some(serde_json::json!({"id": "r"}));
    assert_eq!(status(&row), AgentStatus::Blocked);
}

fn terminal(id: &str, label: Option<&str>, state: RunState) -> TerminalInfo {
    TerminalInfo {
        agent: AgentStatus::Unknown,
        cwd: None,
        foreground: None,
        id: TerminalId::new(id).unwrap(),
        labels: label
            .map(|label| BTreeMap::from([(worker::THREAD_LABEL.to_owned(), label.to_owned())]))
            .unwrap_or_default(),
        name: None,
        reporter: None,
        state,
        title: None,
    }
}

#[test]
fn finds_running_chats_of_this_server_only() {
    let found = worker::opened(
        ENV,
        vec![
            terminal("core:t1", Some("env-1/mcp:a"), RunState::Running),
            terminal("core:t2", Some("env-2/mcp:b"), RunState::Running),
            terminal("core:t3", Some("env-1/mcp:c"), RunState::Lost),
            terminal("core:t4", None, RunState::Running),
        ],
    );
    assert_eq!(
        found,
        HashMap::from([("mcp:a".to_owned(), TerminalId::new("core:t1").unwrap())])
    );
}
