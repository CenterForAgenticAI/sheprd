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
fn saved_report_ownership_distinguishes_live_acp_from_stale_acp_and_osc() {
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

    let osc_encoded = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&osc).unwrap());
    let acp_encoded = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&acp).unwrap());

    let live_osc = agent::parse_saved_report(&format!("0|{osc_encoded}|codex\n")).unwrap();
    assert_eq!(live_osc.report, osc);
    assert!(!live_osc.is_active_acp());

    let live_acp = agent::parse_saved_report(&format!("0|{acp_encoded}|sheprd-acp\n")).unwrap();
    assert_eq!(live_acp.report, acp);
    assert!(live_acp.is_active_acp());

    let live_herdr_acp =
        agent::parse_saved_report(&format!("0|{acp_encoded}|herdr-acp\n")).unwrap();
    assert!(live_herdr_acp.is_active_acp());

    // After `sheprd-acp` is killed inside a shell without cleanup, the shell or
    // next OSC program owns the pane foreground, so the stale ACP report must
    // not block subsequent OSC updates or clears.
    let stale_acp_in_shell = agent::parse_saved_report(&format!("0|{acp_encoded}|zsh\n")).unwrap();
    assert!(!stale_acp_in_shell.is_active_acp());

    let stale_acp_next_app =
        agent::parse_saved_report(&format!("0|{acp_encoded}|codex\n")).unwrap();
    assert!(!stale_acp_next_app.is_active_acp());

    let dead_acp_pane =
        agent::parse_saved_report(&format!("1|{acp_encoded}|sheprd-acp\n")).unwrap();
    assert!(!dead_acp_pane.is_active_acp());

    assert_eq!(agent::parse_saved_report("0||zsh\n"), None);
}
