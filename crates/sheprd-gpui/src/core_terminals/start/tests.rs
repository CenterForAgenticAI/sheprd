use super::*;

fn started() -> TerminalInfo {
    TerminalInfo {
        id: TerminalId::new("owned-new-terminal").unwrap(),
        agent: sheprd_client::protocol::AgentStatus::Unknown,
        cwd: None,
        foreground: None,
        labels: Default::default(),
        name: None,
        reporter: None,
        state: sheprd_backend::RunState::Running,
        title: None,
    }
}

#[test]
fn cancelling_a_start_ends_only_the_terminal_returned_by_its_original_core() {
    let (send, receive) = mpsc::sync_channel(1);
    drop(receive);
    let mut ended = None;
    deliver(Ok(started()), None, send, |terminal| {
        ended = Some(terminal.clone())
    });
    assert_eq!(ended, Some(started().id));
}

#[test]
fn an_accepted_start_stays_running_and_a_failed_start_never_kills_anything() {
    let (send, receive) = mpsc::sync_channel(1);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            deliver(Ok(started()), None, send, |_| {
                panic!("accepted terminal killed")
            })
        });
        assert_eq!(
            receive
                .recv_timeout(std::time::Duration::from_secs(2))
                .unwrap()
                .take()
                .unwrap(),
            started()
        );
    });
    let (send, receive) = mpsc::sync_channel(1);
    drop(receive);
    deliver(
        Err(sheprd_core_client::Error::Busy.into()),
        None,
        send,
        |_| panic!("failure killed a terminal"),
    );
}

#[test]
fn dropping_a_buffered_unclaimed_result_also_ends_the_created_terminal() {
    let (send, receive) = mpsc::sync_channel(1);
    let mut ended = None;
    std::thread::scope(|scope| {
        scope.spawn(|| {
            deliver(Ok(started()), None, send, |terminal| {
                ended = Some(terminal.clone())
            })
        });
        let buffered = receive
            .recv_timeout(std::time::Duration::from_secs(2))
            .unwrap();
        drop(buffered);
    });
    assert_eq!(ended, Some(started().id));
}

#[cfg(unix)]
#[test]
fn the_window_gets_the_link_to_a_core_the_start_restarted() {
    let dir = tempfile::tempdir().unwrap();
    let core = crate::core_terminals::testing::idle_core(dir.path());
    let (send, receive) = mpsc::sync_channel(1);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            deliver(Ok(started()), Some(core), send, |_| {
                panic!("accepted terminal killed")
            })
        });
        let mut outcome = receive
            .recv_timeout(std::time::Duration::from_secs(2))
            .unwrap();
        assert!(outcome.replaced().is_some());
        assert!(outcome.replaced().is_none(), "taken once");
        assert_eq!(outcome.take().unwrap(), started());
    });
}

#[test]
fn a_dropped_brief_handoff_is_deleted_while_a_kept_one_remains() {
    let dropped = crate::chat::brief::Brief::write("Fix the relay", None).unwrap();
    let dropped_file = dropped.file.clone();
    let handoff = Handoff::Brief(crate::chat::brief::Unread::new(dropped));
    assert!(dropped_file.exists());
    drop(handoff);
    assert!((0..100).any(|_| {
        let gone = !dropped_file.exists();
        if !gone {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        gone
    }));

    let kept = crate::chat::brief::Brief::write("Fix the relay", None).unwrap();
    let kept_file = kept.file.clone();
    let handoff = Handoff::Brief(crate::chat::brief::Unread::new(kept));
    handoff.keep();
    assert!(kept_file.exists());
    let _ = std::fs::remove_file(&kept_file);
}
