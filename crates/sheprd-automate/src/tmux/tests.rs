use super::{Error, agent, chat_spawn, endpoint, quiet};
use crate::herdr_core::{RUN_LABEL, SPACE_LABEL};
use sheprd_backend::{AgentStatus, RunState, TerminalId, TerminalInfo};
use sheprd_chat_protocol::{ENDPOINT_ENV, EndpointId, TOKEN};
use std::path::Path;

#[test]
fn a_chat_session_carries_its_run_endpoint_and_space_from_the_start() {
    let id = EndpointId::random();
    let spawn = chat_spawn(
        Path::new("/w/repo-fix"),
        "claude",
        &[],
        "nightly-7",
        Some("space-1"),
        Path::new("/bin/sheprd-acp"),
        &id,
    );
    assert_eq!(spawn.argv, ["/bin/sheprd-acp", "claude"]);
    assert_eq!(spawn.cwd.as_deref(), Some(Path::new("/w/repo-fix")));
    assert_eq!(spawn.env, [(ENDPOINT_ENV.to_owned(), id.to_string())]);
    assert_eq!(spawn.labels[RUN_LABEL], "nightly-7");
    assert_eq!(spawn.labels[TOKEN], id.to_string());
    assert_eq!(spawn.labels[SPACE_LABEL], "space-1");
    // A name would derive the session ID and collide across runs.
    assert_eq!(spawn.name, None);

    let bare = chat_spawn(
        Path::new("/w"),
        "codex",
        &["-c".to_owned(), "sandbox_mode=\"read-only\"".to_owned()],
        "r",
        Some(""),
        Path::new("acp"),
        &id,
    );
    assert!(!bare.labels.contains_key(SPACE_LABEL));
    // Agent arguments follow `--`, so `sheprd-acp` hands them to the agent.
    assert_eq!(
        bare.argv,
        ["acp", "codex", "--", "-c", "sandbox_mode=\"read-only\""]
    );
}

#[test]
fn reads_a_chat_endpoint_and_status_from_a_listed_session() {
    let id = EndpointId::random();
    let mut info = TerminalInfo {
        id: TerminalId::new("tmux-1").unwrap(),
        agent: AgentStatus::Idle,
        cwd: None,
        foreground: None,
        labels: [(TOKEN.to_owned(), id.to_string())].into(),
        name: None,
        reporter: None,
        state: RunState::Running,
        title: None,
    };
    assert_eq!(endpoint(&info), Some(id));
    assert!(quiet(&info));
    // A chat reports its display name; usage reads only the agent's name.
    info.reporter = Some("Claude".to_owned());
    assert_eq!(agent(&info).as_deref(), Some("claude"));
    info.agent = AgentStatus::Working;
    info.labels.clear();
    assert!(!quiet(&info));
    assert_eq!(endpoint(&info), None);
}

#[test]
fn a_terminal_agent_refusal_names_both_ways_forward() {
    let message = Error::TerminalAgent.to_string();
    assert!(message.contains("mode = \"chat\""), "{message}");
    assert!(message.contains("terminals = \"herdr-core\""), "{message}");
}

/// Runs against a real tmux. Opt in with an isolated server, never the
/// user's: `TMUX_TMPDIR=$(mktemp -d) cargo test -p sheprd-automate -- --ignored tmux::tests::live`.
#[test]
#[ignore = "requires tmux and an isolated TMUX_TMPDIR"]
fn live_session_is_listed_with_its_labels_then_ends() {
    assert!(
        std::env::var_os("TMUX_TMPDIR").is_some_and(|dir| !dir.is_empty()),
        "set an isolated TMUX_TMPDIR"
    );
    let drive = super::TmuxDrive::new();
    let dir = tempfile::tempdir().unwrap();
    let id = EndpointId::random();
    // `sleep 30` stands in for `sheprd-acp HARNESS`.
    let pane = drive
        .start_chat_in_dir(
            dir.path(),
            "30",
            &[],
            "run-1",
            None,
            Path::new("/bin/sleep"),
            &id,
        )
        .unwrap();
    let listed = drive.terminals().unwrap();
    let session = listed.iter().find(|s| s.id.as_str() == pane).unwrap();
    assert_eq!(session.labels[RUN_LABEL], "run-1");
    assert_eq!(endpoint(session), Some(id));
    assert!(super::live(session));
    assert!(drive.root_pid(&pane).is_some());
    let tmux = sheprd_tmux::Tmux::new(10);
    sheprd_backend::Backend::kill(&tmux, &session.id).unwrap();
    assert!(
        drive
            .terminals()
            .unwrap()
            .iter()
            .all(|s| s.id.as_str() != pane)
    );
}
