use super::*;
use serde_json::json;
use sheprd_backend::{AgentStatus, Process, RunState, TerminalId, TerminalInfo};
use sheprd_chat_protocol::{EndpointId, TOKEN};

fn chat(n: u64) -> TerminalInfo {
    let id = TerminalId::new(format!("tmux-00000000-0000-4000-8000-{n:012x}")).unwrap();
    TerminalInfo {
        id,
        state: RunState::Running,
        agent: AgentStatus::Working,
        cwd: Some("/repo".into()),
        name: None,
        title: Some("Fix the build".into()),
        reporter: Some("Codex".into()),
        foreground: Some(Process {
            name: "sheprd-acp".into(),
            pid: 1,
            argv: vec![],
        }),
        labels: [(TOKEN.to_owned(), EndpointId::random().to_string())].into(),
    }
}

#[test]
fn discovers_each_live_helper_once_and_uses_its_saved_workspace_and_pane_name() {
    let info = chat(1);
    let saved = SavedTabs::parse(&serde_json::to_vec(&json!({
        "workspaces":[{"id":"kept", "scope":"s", "label":"Builds", "cwd":"/repo"}],
        "tabs":[{"id":7,"scope":"s","workspace_id":"kept","title":"Desktop tab",
            "location":{"kind":"core_terminal","panes":info.id.as_str(),"names":{(info.id.as_str()):"Release"}}}]
    })).unwrap()).unwrap();
    let mut shell = chat(2);
    shell.foreground.as_mut().unwrap().name = "zsh".into();
    let mut dead = chat(3);
    dead.state = RunState::Lost;
    let layout = project(
        vec![shell, dead, info.clone(), info.clone()],
        Some((&saved, "s")),
        &Default::default(),
    );
    assert!(layout.connected);
    // The shell's agent works in a terminal, which counts too.
    assert_eq!(layout.working, 2);
    let key = crate::control::favorites::tmux_pane(info.id.as_str());
    let (workspace, row) = layout.chat(&key).unwrap();
    assert_eq!((&*workspace.id, &*workspace.label), ("kept", "Builds"));
    assert_eq!(row.title, "Release");
    // In its saved tab, so a phone's rename reaches it there.
    assert_eq!(row.tab, "tmux:tab:7");
    assert_eq!(row.endpoint.as_str(), info.labels[TOKEN]);
    assert!(!crate::control::favorites::primary_pane(&key));
    assert_eq!(layout.chats().count(), 1);
}

#[test]
fn a_missing_or_unrelated_scope_never_claims_a_chat_and_the_inventory_is_bounded() {
    let layout = project((0..100).map(chat).collect(), None, &Default::default());
    assert_eq!(layout.workspaces[0].id, "tmux:chats");
    assert_eq!(layout.chats().count(), MAX_CHATS);
    // Every one works, listed or not.
    assert_eq!(layout.working, 100);
    assert!(!project(vec![], None, &Default::default()).connected);
}

#[test]
fn a_named_sessions_tab_joins_its_own_workspace() {
    let info = chat(42);
    let saved = SavedTabs::parse(
        &serde_json::to_vec(&json!({
            "tabs":[{"id":1,"scope":"side-socket","workspace_id":"w1","title":"Chat",
                "location":{"kind":"core_terminal","panes":info.id.as_str()}}]
        }))
        .unwrap(),
    )
    .unwrap();
    let scopes = [("side".into(), "side-socket".into())].into();
    let layout = project(vec![info], Some((&saved, "primary")), &scopes);
    assert_eq!(layout.workspaces[0].id, "herdr:side:w1");
}

/// A plain shell: no chat program in front, whatever its labels say.
fn shell(n: u64) -> TerminalInfo {
    let mut info = chat(n);
    info.foreground = None;
    info.agent = AgentStatus::Unknown;
    info.title = None;
    info.reporter = None;
    info.labels.clear();
    info
}

#[test]
fn terminals_list_in_their_saved_tab_with_its_split_names_and_focus() {
    let (left, right, chat_pane) = (shell(1), shell(2), chat(3));
    let mut agent = shell(4);
    agent.agent = AgentStatus::Blocked;
    agent.reporter = Some("claude".into());
    let saved = SavedTabs::parse(
        &serde_json::to_vec(&json!({
            "workspaces":[{"id":"kept", "scope":"s", "label":"Builds", "cwd":"/repo"}],
            "tabs":[{"id":7,"scope":"s","workspace_id":"kept","title":"Desktop tab",
                "location":{"kind":"core_terminal","name":"Servers","active":right.id.as_str(),
                    "panes":{"axis":"row","first":left.id.as_str(),"second":right.id.as_str()},
                    "names":{(right.id.as_str()):"api"}}},
                {"id":8,"scope":"s","workspace_id":"kept","title":"Agent",
                "location":{"kind":"core_terminal","panes":agent.id.as_str()}}]
        }))
        .unwrap(),
    )
    .unwrap();
    let layout = project(
        vec![right.clone(), chat_pane, agent.clone(), left.clone()],
        Some((&saved, "s")),
        &Default::default(),
    );
    let workspace = layout.workspace("kept").unwrap();
    assert_eq!(workspace.label, "Builds");
    assert_eq!(workspace.chats.len(), 0, "the chat has no saved tab here");
    let [servers, agent_tab] = &workspace.terminals[..] else {
        panic!("{:?}", workspace.terminals);
    };
    assert_eq!((&*servers.tab, &*servers.label), ("tmux:tab:7", "Servers"));
    let panes: Vec<_> = servers.panes.iter().map(|p| p.pane.clone()).collect();
    let pane = |info: &TerminalInfo| crate::control::favorites::tmux_pane(info.id.as_str());
    assert_eq!(panes, [pane(&left), pane(&right)]);
    assert_eq!(servers.panes[1].label.as_deref(), Some("api"));
    assert_eq!(servers.first_pane().unwrap().pane, pane(&right));
    assert!(layout.terminal(&pane(&right)).is_some());
    assert_eq!(servers.agent, None);
    assert_eq!(agent_tab.label, "Agent");
    let found = agent_tab.agent.as_ref().unwrap();
    assert_eq!(
        (found.status, found.name.as_deref()),
        (AgentStatus::Blocked, Some("claude"))
    );
    assert_eq!(found.pane, pane(&agent));
    // A CLI agent is offered to move into a chat; a shell is not.
    assert_eq!(
        agent_tab.convert,
        Some((pane(&agent), sheprd_chat_protocol::Agent::Claude))
    );
    assert_eq!(servers.convert, None);
}

#[test]
fn a_terminal_no_tab_holds_lists_where_its_labels_say_in_a_tab_of_its_own() {
    let mut placed = shell(1);
    placed
        .labels
        .insert(sheprd_session::WORKSPACE_LABEL.into(), "w2".into());
    let loose = shell(2);
    let mut ended = shell(3);
    ended.state = RunState::Lost;
    let layout = project(
        vec![placed.clone(), loose.clone(), ended],
        None,
        &Default::default(),
    );
    assert!(layout.connected);
    assert_eq!(layout.boot, "tmux");
    let pane = crate::control::favorites::tmux_pane(placed.id.as_str());
    let (workspace, terminal) = layout.terminal(&pane).unwrap();
    assert_eq!((&*workspace.id, &*terminal.tab), ("w2", &*pane));
    assert_eq!(workspace.cwd, "/repo");
    let pane = crate::control::favorites::tmux_pane(loose.id.as_str());
    assert_eq!(layout.terminal(&pane).unwrap().0.id, "tmux:chats");
    assert_eq!(
        layout
            .workspaces
            .iter()
            .map(|w| w.terminals.len())
            .sum::<usize>(),
        2
    );
}

/// An absolute folder `name` on this platform: `/repo/name`, or
/// `C:\\repo\\name` on Windows, where a path without a drive is not absolute
/// and so no folder a phone's new workspace may ask for.
fn repo_folder(name: &str) -> String {
    if cfg!(windows) {
        format!(r"C:\repo\{name}")
    } else {
        format!("/repo/{name}")
    }
}

#[test]
fn a_phones_new_workspace_lists_apart_named_as_asked_until_sheprd_keeps_it() {
    let (feature, other) = (repo_folder("feature"), repo_folder("other"));
    let mut info = shell(1);
    info.labels.extend([
        (
            sheprd_session::NEW_WORKSPACE_LABEL.to_owned(),
            feature.clone(),
        ),
        (
            sheprd_session::NEW_WORKSPACE_TITLE_LABEL.to_owned(),
            "Feature".to_owned(),
        ),
    ]);
    let mut untitled = shell(2);
    untitled.labels.insert(
        sheprd_session::NEW_WORKSPACE_LABEL.to_owned(),
        other.clone(),
    );
    let layout = project(vec![info, untitled], None, &Default::default());
    let id = create::new_workspace_id(&feature);
    // In tmux's namespace, so no request for it reaches the core.
    assert!(is_new_workspace(&id) && !core::is_new_workspace(&id));
    let row = layout.workspace(&id).unwrap();
    assert_eq!((&*row.label, &*row.cwd), ("Feature", feature.as_str()));
    assert_eq!(row.terminals.len(), 1);
    let listed = layout.workspace(&create::new_workspace_id(&other)).unwrap();
    assert_eq!(listed.label, "other");
    // More work there joins it, labelled for the same folder.
    assert!(matches!(
        crate::hub::place(&id, &feature),
        core::Place::New { cwd, title: None } if cwd == feature
    ));
}

#[test]
fn the_terminals_listed_are_bounded() {
    let waits = |n| TerminalInfo {
        agent: AgentStatus::Blocked,
        ..shell(n)
    };
    let layout = project((0..400).map(waits).collect(), None, &Default::default());
    assert_eq!(layout.waiting, 400);
    assert_eq!(layout.workspaces[0].terminals.len(), project::MAX_TERMINALS);
}

#[test]
fn a_host_using_tmux_offers_a_home_to_start_its_first_chat() {
    let mut layout = project(vec![], None, &Default::default());
    list_home(&mut layout, None, Path::new("/home/guest"));
    list_home(&mut layout, None, Path::new("/home/guest"));
    assert!(layout.connected);
    assert_eq!(layout.workspaces.len(), 1);
    let home = layout.workspace(sheprd_session::DEFAULT_WORKSPACE).unwrap();
    assert_eq!(home.cwd, "/home/guest");
    assert!(home.chats.is_empty());
}

#[test]
fn a_host_using_tmux_lists_the_workspaces_it_keeps_before_they_hold_a_terminal() {
    let saved = SavedTabs::parse(
        &serde_json::to_vec(&json!({
            "workspaces":[{"id":"kept", "scope":"s", "label":"Builds", "cwd":"/repo"},
                {"id":"other", "scope":"elsewhere", "label":"Not here", "cwd":"/x"}],
            "tabs":[]
        }))
        .unwrap(),
    )
    .unwrap();
    let mut layout = project(vec![], Some((&saved, "s")), &Default::default());
    list_home(&mut layout, Some((&saved, "s")), Path::new("/home/guest"));
    let ids: Vec<_> = layout.workspaces.iter().map(|w| w.id.as_str()).collect();
    assert_eq!(ids, [sheprd_session::DEFAULT_WORKSPACE, "kept"]);
    let kept = layout.workspace("kept").unwrap();
    assert_eq!((&*kept.label, &*kept.cwd), ("Builds", "/repo"));
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn remote_client_subscribes_and_sends_a_command_without_either_herdr() {
    use sheprd_chat_protocol::{
        ClientMessage, Command, Cursor, ServerMessage, Transcript, read_frame, write_frame,
    };
    use sheprd_client::private_endpoint::Listener;
    let dir = tempfile::tempdir().unwrap();
    let layout = project(vec![chat(1)], None, &Default::default());
    let row = layout.chats().next().unwrap();
    let pane = row.pane.clone();
    let path = sheprd_chat_protocol::endpoint_path(dir.path(), &row.endpoint);
    let listener = Listener::bind(&path).unwrap();
    let epoch = uuid::Uuid::new_v4();
    let (opened, provider) = std::sync::mpsc::channel();
    let server = std::thread::spawn(move || {
        let (mut reader, mut writer, _close) = listener.accept().unwrap().split().unwrap();
        assert!(matches!(
            read_frame::<_, ClientMessage>(&mut reader).unwrap(),
            Some(ClientMessage::Hello { .. })
        ));
        write_frame(
            &mut writer,
            &ServerMessage::Welcome {
                version: sheprd_chat_protocol::VERSION,
                agent: "Codex".into(),
                pane: None,
            },
        )
        .unwrap();
        write_frame(
            &mut writer,
            &ServerMessage::Snapshot {
                cursor: Cursor { epoch, seq: 0 },
                transcript: Box::new(Transcript::new("Codex")),
            },
        )
        .unwrap();
        provider.recv_timeout(Duration::from_secs(5)).unwrap();
        write_frame(
            &mut writer,
            &ServerMessage::Change {
                cursor: Cursor { epoch, seq: 1 },
                change: sheprd_chat_protocol::Change::Status {
                    status: sheprd_chat_protocol::Status::Idle,
                },
            },
        )
        .unwrap();
        let Some(ClientMessage::Command {
            id,
            command: Command::Cancel,
        }) = read_frame(&mut reader).unwrap()
        else {
            panic!("missing client command")
        };
        write_frame(&mut writer, &ServerMessage::Ack { id, rejected: None }).unwrap();
    });
    let hub = crate::hub::Hub::offline_with_chats(layout, dir.path().to_owned());
    let link = hub.chat(&pane).unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while !link.view().connected {
            tokio::time::sleep(Duration::from_millis(10)).await
        }
    })
    .await
    .unwrap();
    assert!(!hub.chat_ready(&pane, Duration::from_millis(25)).await);
    opened.send(()).unwrap();
    assert!(hub.chat_ready(&pane, Duration::from_secs(2)).await);
    assert_eq!(link.command(Command::Cancel).await.unwrap(), None);
    link.close();
    server.join().unwrap();
}

/// In tmux only Claude moves into a chat, so a split holding Codex before
/// Claude still offers the Claude pane, and a tab with only Codex offers none.
#[test]
fn tmux_convert_skips_unsupported_agents_to_offer_claude() {
    let mut codex = shell(1);
    codex.reporter = Some("codex".into());
    let mut claude = shell(2);
    claude.reporter = Some("claude".into());
    let mut only_codex = shell(3);
    only_codex.reporter = Some("codex".into());
    let saved = SavedTabs::parse(
        &serde_json::to_vec(&json!({
            "workspaces":[{"id":"kept", "scope":"s", "label":"Builds", "cwd":"/repo"}],
            "tabs":[
                {"id":7,"scope":"s","workspace_id":"kept","title":"Split",
                    "location":{"kind":"core_terminal","active":codex.id.as_str(),
                        "panes":{"axis":"row","first":codex.id.as_str(),"second":claude.id.as_str()}}},
                {"id":8,"scope":"s","workspace_id":"kept","title":"Codex",
                    "location":{"kind":"core_terminal","panes":only_codex.id.as_str()}}
            ]
        }))
        .unwrap(),
    )
    .unwrap();
    let layout = project(
        vec![codex, claude.clone(), only_codex],
        Some((&saved, "s")),
        &Default::default(),
    );
    let [split, solo] = &layout.workspace("kept").unwrap().terminals[..] else {
        panic!("expected two terminals");
    };
    assert_eq!(
        split.convert,
        Some((
            crate::control::favorites::tmux_pane(claude.id.as_str()),
            sheprd_chat_protocol::Agent::Claude,
        ))
    );
    assert_eq!(solo.convert, None);
}
