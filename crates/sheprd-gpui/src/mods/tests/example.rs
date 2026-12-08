use super::*;
use sheprd_mods::{Agent, AgentStatus, Limits, Mod, Sources};
use std::time::SystemTime;

/// The example shipped beside the app loads, draws, and answers its command.
#[test]
fn the_shipped_example_works() {
    let sources = Sources::new([
        (
            "mod.toml".to_owned(),
            include_bytes!("../../../mods/agents/mod.toml").to_vec(),
        ),
        (
            "main.luau".to_owned(),
            include_bytes!("../../../mods/agents/main.luau").to_vec(),
        ),
    ])
    .unwrap();
    let now = SystemTime::now();
    let mut module = Mod::load(&sources, Limits::default(), now).unwrap();
    let quiet = module.view(&State::default(), now).unwrap().unwrap();
    let Node::Row(quiet) = quiet else {
        panic!("expected a row, got {quiet:?}");
    };
    assert_eq!(text(&quiet.children[0]), "No agents busy");

    let blocked = State {
        agents: vec![Agent {
            id: "p1".into(),
            host: "local".into(),
            workspace: "w".into(),
            name: "claude".into(),
            status: AgentStatus::Blocked,
            backend: sheprd_mods::Backend::Herdr,
        }],
        ..State::default()
    };
    module.update(&Data::from("command:names"), now).unwrap();
    let busy = module.view(&blocked, now).unwrap().unwrap();
    let Node::Tooltip(tooltip) = busy else {
        panic!("expected a tooltip, got {busy:?}");
    };
    let Node::Row(row) = *tooltip.child else {
        panic!("expected a row");
    };
    assert!(matches!(&row.children[0], Node::Badge(badge) if badge.text == "1 waiting"));
    assert_eq!(text(&row.children[1]), "claude");
}

/// The shipped activity bar app loads, declares its icon, and draws.
#[test]
fn the_shipped_dashboard_app_works() {
    let sources = Sources::new([
        (
            "mod.toml".to_owned(),
            include_bytes!("../../../mods/dashboard/mod.toml").to_vec(),
        ),
        (
            "main.luau".to_owned(),
            include_bytes!("../../../mods/dashboard/main.luau").to_vec(),
        ),
        (
            "icon.svg".to_owned(),
            include_bytes!("../../../mods/dashboard/icon.svg").to_vec(),
        ),
    ])
    .unwrap();
    let activity = sources.manifest.activity.clone().unwrap();
    assert_eq!(activity.title, "Dashboard");
    assert!(
        sources
            .icon(&activity.icon)
            .unwrap()
            .contains("currentColor")
    );
    let now = SystemTime::now();
    let mut module = Mod::load(&sources, Limits::default(), now).unwrap();
    let tree = module.view(&State::default(), now).unwrap().unwrap();
    assert!(matches!(tree, Node::Column(_)));
    module.update(&Data::from("reviewed"), now).unwrap();
}

/// The shipped panel section shows the focused workspace, and nothing
/// while no workspace is focused.
#[test]
fn the_shipped_workspace_section_works() {
    use sheprd_mods::{Focus, Tab, Workspace};
    let sources = Sources::new([
        (
            "mod.toml".to_owned(),
            include_bytes!("../../../mods/workspace/mod.toml").to_vec(),
        ),
        (
            "main.luau".to_owned(),
            include_bytes!("../../../mods/workspace/main.luau").to_vec(),
        ),
    ])
    .unwrap();
    assert_eq!(
        sources.manifest.panel.title.as_deref(),
        Some("This workspace")
    );
    let now = SystemTime::now();
    let mut module = Mod::load(&sources, Limits::default(), now).unwrap();
    assert_eq!(module.view(&State::default(), now).unwrap(), None);

    let state = State {
        workspaces: vec![Workspace {
            id: "w1".into(),
            host: "local".into(),
            name: "api".into(),
            focused: true,
            keeper: sheprd_mods::Keeper::Herdr,
            tabs: vec![Tab {
                id: "t1".into(),
                name: "server".into(),
                focused: true,
                backend: sheprd_mods::Backend::Herdr,
            }],
        }],
        agents: vec![Agent {
            id: "p1".into(),
            host: "local".into(),
            workspace: "w1".into(),
            name: "claude".into(),
            status: AgentStatus::Working,
            backend: sheprd_mods::Backend::Herdr,
        }],
        focus: Some(Focus {
            host: "local".into(),
            workspace: Some("w1".into()),
            tab: Some("t1".into()),
            name: Some("api".into()),
            path: Some("/src/api".into()),
        }),
        ..State::default()
    };
    let Some(Node::Column(column)) = module.view(&state, now).unwrap() else {
        panic!("expected a column");
    };
    assert_eq!(text(&column.children[0]), "/src/api");
    let Node::List(agents) = &column.children[2] else {
        panic!("expected the agents");
    };
    assert_eq!(agents.items.len(), 1);
}

/// The bundled chat rail draws TODO progress, PRs, sub-agents, shells,
/// monitors, tasks, and changed files, and folds sections via `update`.
#[test]
fn the_shipped_chat_rail_works() {
    use sheprd_mods::{
        Chat, ChatActivity, ChatActivityState, ChatChangedFile, ChatPlanItem, ChatPlanStatus,
        ChatPullRequest,
    };
    let sources = crate::mods::chat_rail::bundled_sources().unwrap();
    assert_eq!(sources.manifest.places, [sheprd_mods::Place::ChatRail]);
    let now = SystemTime::now();
    let mut module = Mod::load(&sources, crate::mods::chat_rail::rail_limits(), now).unwrap();

    assert_eq!(module.view(&State::default(), now).unwrap(), None);
    let empty_chat = State {
        chat: Some(Chat::default()),
        ..State::default()
    };
    assert_eq!(module.view(&empty_chat, now).unwrap(), None);

    let full = State {
        chat: Some(Chat {
            pane: "w1:p1".into(),
            busy: true,
            read_only: false,
            plan: vec![
                ChatPlanItem {
                    content: "Show the right pane".into(),
                    status: ChatPlanStatus::Completed,
                },
                ChatPlanItem {
                    content: "Wire real data".into(),
                    status: ChatPlanStatus::InProgress,
                },
            ],
            subagents: vec![ChatActivity {
                call_id: "sub-1".into(),
                label: "explore: find panel code".into(),
                detail: Some("reading rail.rs".into()),
                state: ChatActivityState::Running,
                elapsed: "4s".into(),
                stoppable: true,
                stop_label: "Stop explore".into(),
            }],
            shells: vec![ChatActivity {
                call_id: "sh-1".into(),
                label: "cargo test -p sheprd-mods".into(),
                detail: None,
                state: ChatActivityState::Finished,
                elapsed: "2s".into(),
                stoppable: false,
                stop_label: "Stop cargo".into(),
            }],
            monitors: Vec::new(),
            tasks: Vec::new(),
            changed: vec![ChatChangedFile {
                path: "crates/sheprd-gpui/src/mods/chat_rail.rs".into(),
                short_path: "mods/chat_rail.rs".into(),
                added: Some(42),
                removed: Some(3),
            }],
            pull_requests: vec![ChatPullRequest {
                number: 123,
                title: "Luau chat rail".into(),
                repo: "sheprd".into(),
                url: "https://github.com/sheprd-labs/sheprd/pull/123".into(),
                tone: Some("accent".into()),
            }],
            labels: sheprd_mods::ChatLabels {
                plan: "計画".into(),
                pull_requests: "プルリクエスト".into(),
                ..sheprd_mods::ChatLabels::default()
            },
        }),
        ..State::default()
    };
    let Some(Node::Column(root)) = module.view(&full, now).unwrap() else {
        panic!("expected a root column");
    };
    assert!(
        root.children
            .iter()
            .any(|node| matches!(node, Node::Divider))
    );

    // Pull requests leads the rail and auto-folds while busy; the first click
    // must unfold it immediately and expose localized aria_label and expanded
    // state for screen readers.
    let Node::Column(pr_col) = &root.children[0] else {
        panic!("expected pull requests section first");
    };
    assert_eq!(pr_col.children.len(), 1, "folded while busy");
    let Node::Row(pr_header) = &pr_col.children[0] else {
        panic!("expected pull requests header row");
    };
    assert_eq!(pr_header.expanded, Some(false));
    assert_eq!(pr_header.aria_label.as_deref(), Some("プルリクエスト"));
    let Some(sheprd_mods::Action::Message(toggle_msg)) = pr_header.action.clone() else {
        panic!("expected toggle message");
    };
    module.update(&toggle_msg, now).unwrap();
    let Some(Node::Column(unfolded_root)) = module.view(&full, now).unwrap() else {
        panic!("expected unfolded root");
    };
    let Node::Column(pr_col_open) = &unfolded_root.children[0] else {
        panic!("expected pull requests section first");
    };
    assert_eq!(pr_col_open.children.len(), 2, "unfolded on first click");
    let Node::Row(pr_header_open) = &pr_col_open.children[0] else {
        panic!("expected open header");
    };
    assert_eq!(pr_header_open.expanded, Some(true));
}
