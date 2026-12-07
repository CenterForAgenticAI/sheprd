use super::*;
use sheprd_backend::{BlockedKind, ProgramState, ProgramStatus, SurfaceUpdate, Terminal};

#[test]
fn tmux_terminal_surfaces_osc_7501_and_answers_queries() {
    let (cmd_tx, cmd_rx) = mpsc::sync_channel(8);
    let (out_tx, out_rx) = mpsc::sync_channel(8);
    let mut terminal = TmuxTerminal::for_test(cmd_tx, out_rx, Size::new(20, 4).unwrap());

    out_tx
        .send(control::Message::Bytes(
            b"\x1b]7501;?\x1b\\\x1b]7501;state=blocked:kind=permission:app=codex\x07".to_vec(),
        ))
        .unwrap();

    let updates = terminal.next(Duration::from_millis(20)).unwrap();
    assert!(
        updates.contains(&SurfaceUpdate::ProgramStatus(ProgramStatus {
            app: Some("codex".into()),
            id: None,
            kind: Some(BlockedKind::Permission),
            msg: None,
            progress: None,
            state: ProgramState::Blocked,
            title: None,
        }))
    );

    let reply = cmd_rx.try_recv().expect("expected OSC 7501 query reply");
    match reply {
        terminal::Command::Keys(bytes) => {
            assert_eq!(
                String::from_utf8(bytes).unwrap(),
                "\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\"
            );
        }
        terminal::Command::Resize(_) => panic!("expected key reply"),
    }
}

#[test]
fn tmux_terminal_preserves_root_status_when_followed_by_child_record() {
    let (cmd_tx, _cmd_rx) = mpsc::sync_channel(8);
    let (out_tx, out_rx) = mpsc::sync_channel(8);
    let mut terminal = TmuxTerminal::for_test(cmd_tx, out_rx, Size::new(20, 4).unwrap());

    out_tx
        .send(control::Message::Bytes(
            b"\x1b]7501;state=done:app=codex\x07\x1b]7501;state=working:id=build/tests:app=cargo\x07"
                .to_vec(),
        ))
        .unwrap();

    let updates = terminal.next(Duration::from_millis(20)).unwrap();
    let root = updates.iter().find(|u| {
        matches!(
            u,
            SurfaceUpdate::ProgramStatus(s) if s.id.is_none() && s.state == ProgramState::Done
        )
    });
    let child = updates.iter().find(|u| {
        matches!(
            u,
            SurfaceUpdate::ProgramStatus(s)
                if s.id.as_deref() == Some("build/tests") && s.state == ProgramState::Working
        )
    });
    assert!(root.is_some(), "root status must survive child status");
    assert!(child.is_some(), "child status must also be surfaced");
}

#[test]
fn osc_report_ownership_distinguishes_osc_from_acp_and_round_trips_env_line() {
    let osc = AgentReport {
        pid: 0,
        status: AgentStatus::Working,
        display: "codex".into(),
        title: Some("Thinking".into()),
        endpoint: None,
    };
    assert!(osc.is_osc_report());

    let acp = AgentReport {
        pid: 4242,
        status: AgentStatus::Blocked,
        display: "Claude".into(),
        title: None,
        endpoint: Some("tok".into()),
    };
    assert!(!acp.is_osc_report());

    let encoded = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&osc).unwrap());
    let env_line = format!("SHEPRD_TMUX_REPORT={encoded}\n");
    assert_eq!(agent::parse_env_report(&env_line), Some(osc));
    assert_eq!(agent::parse_env_report("-SHEPRD_TMUX_REPORT\n"), None);
}
