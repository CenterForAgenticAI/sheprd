use super::{overlay, *};
use crate::{
    chat::{background, discovery, link::Link, session::Session},
    state::{ConnectionStatus, LiveState},
};
use sheprd_chat_protocol::{DeltaSnapshot, mux::Priority};
use sheprd_client::{ConnectTarget, protocol::ClientShellSnapshot};

const EP_A: &str = "0123456789abcdef0123456789abcdef";
const EP_B: &str = "fedcba9876543210fedcba9876543210";

fn sample_entry(id: u64, text: &str) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Agent {
            text: text.to_owned(),
        },
    }
}

#[test]
fn session_applies_delta_snapshot_without_resetting_snapshot_counter() {
    let mut session = Session::default();
    session.begin();
    session
        .receive(ServerMessage::Welcome {
            agent: "Claude".into(),
            pane: Some("p1".into()),
            version: VERSION,
        })
        .unwrap();

    let epoch = Cursor::new_epoch().epoch;
    let mut initial = Transcript::new("Claude");
    initial.entries = vec![sample_entry(1, "unchanged"), sample_entry(2, "streaming")];
    initial.status = Status::Working;
    session
        .receive(ServerMessage::Snapshot {
            cursor: Cursor { epoch, seq: 10 },
            transcript: Box::new(initial),
        })
        .unwrap();
    assert_eq!(session.snapshots(), 1);
    let keys_before = session.keys();
    assert_eq!(keys_before, vec![(EntryId(1), 0), (EntryId(2), 0)]);

    let mut next_meta = session.transcript().meta();
    next_meta.status = Status::Idle;
    next_meta.clients = 2;
    let delta = DeltaSnapshot {
        cursor: Cursor { epoch, seq: 600 },
        base_seq: 10,
        truncated_before: None,
        entries: vec![
            sample_entry(2, "streaming complete"),
            sample_entry(3, "new entry"),
        ],
        meta: next_meta,
    };
    assert!(
        session
            .receive(ServerMessage::DeltaSnapshot(Box::new(delta)))
            .unwrap()
    );

    // DeltaSnapshot updates in place without bumping `snapshots` (avoiding full view reset).
    assert_eq!(session.snapshots(), 1);
    assert_eq!(session.since(), Some(Cursor { epoch, seq: 600 }));
    assert_eq!(session.transcript().status, Status::Idle);
    assert_eq!(session.transcript().clients, 2);
    assert_eq!(session.transcript().entries.len(), 3);
    assert_eq!(
        session.transcript().entries[0].kind.text(),
        Some("unchanged")
    );
    assert_eq!(
        session.transcript().entries[1].kind.text(),
        Some("streaming complete")
    );
    assert_eq!(
        session.transcript().entries[2].kind.text(),
        Some("new entry")
    );
    // Only modified/new entries bumped their revision; entry 1 stayed at revision 0.
    let keys_after = session.keys();
    assert_eq!(keys_after[0], (EntryId(1), 0));
    assert!(keys_after[1].1 > 0);
    assert!(keys_after[2].1 > 0);
}

#[test]
fn session_recovers_from_mismatched_delta_base_seq_by_desyncing() {
    let mut session = Session::default();
    session.begin();
    session
        .receive(ServerMessage::Welcome {
            agent: "Claude".into(),
            pane: None,
            version: VERSION,
        })
        .unwrap();
    let epoch = Cursor::new_epoch().epoch;
    session
        .receive(ServerMessage::Snapshot {
            cursor: Cursor { epoch, seq: 10 },
            transcript: Box::new(Transcript::new("Claude")),
        })
        .unwrap();

    // Wrong base_seq (9 != 10) must return a desynced Stream error so reconnect fetches Snapshot.
    let bad = DeltaSnapshot {
        cursor: Cursor { epoch, seq: 50 },
        base_seq: 9,
        truncated_before: None,
        entries: Vec::new(),
        meta: session.transcript().meta(),
    };
    let error = session
        .receive(ServerMessage::DeltaSnapshot(Box::new(bad)))
        .unwrap_err();
    assert!(matches!(error, Error::Stream { .. }));
    assert!(error.desynced());
    session.lost(&error);
    assert_eq!(
        session.since(),
        None,
        "desync must clear cursor for full Snapshot"
    );
}

#[test]
fn chat_pane_promotes_and_demotes_stream_priority_with_visibility() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("chat.sock");
    let listener = Listener::bind(&socket).unwrap();
    let _server = std::thread::spawn(move || {
        while let Ok(conn) = listener.accept() {
            let (mut reader, mut writer, _closer) = conn.split().unwrap();
            let _ = read_frame::<_, ClientMessage>(&mut reader);
            let _ = write_frame(
                &mut writer,
                &ServerMessage::Welcome {
                    agent: "Claude".into(),
                    pane: Some("p1".into()),
                    version: VERSION,
                },
            );
            let _ = write_frame(
                &mut writer,
                &ServerMessage::Snapshot {
                    cursor: Cursor::new_epoch(),
                    transcript: Box::new(Transcript::new("Claude")),
                },
            );
            // Keep open until client drops.
            let _ = read_frame::<_, ClientMessage>(&mut reader);
        }
    });

    let target = Target {
        endpoint: EP_A.parse().unwrap(),
        existing: None,
        pane_id: "p1".into(),
        route: Route::Ssh("studio".into()),
        surface: Surface::Herdr,
    };
    let mut chats = Chats::default();
    let now = Instant::now();
    // Reconcile while pane is NOT shown -> opens with Background priority.
    chats.reconcile_prioritized(
        vec![target.clone()],
        std::slice::from_ref(&target),
        now,
        |_| false,
        &mut |_, since, resend| Link::start(socket.clone(), since, resend),
    );
    assert_eq!(
        chats.pane("p1").unwrap().stream_priority(),
        Priority::Background
    );

    // Showing the pane immediately promotes its stream to High priority.
    chats.poll_targets(now, |t| t.pane_id == "p1");
    assert_eq!(chats.pane("p1").unwrap().stream_priority(), Priority::High);

    // Moving the pane off-screen immediately demotes its stream back to Background.
    chats.poll_targets(now, |_| false);
    assert_eq!(
        chats.pane("p1").unwrap().stream_priority(),
        Priority::Background
    );
}

fn host_snapshot(panes: &[(&str, &str)]) -> ClientShellSnapshot {
    let mut snapshot = crate::sidebar::layout_tests::snapshot(1);
    let template = snapshot.agents[0].clone();
    snapshot.agents = panes
        .iter()
        .map(|(pane, endpoint)| {
            let mut agent = template.clone();
            agent.pane_id = (*pane).into();
            agent.tokens = vec![(sheprd_chat_protocol::TOKEN.into(), (*endpoint).into())];
            agent
        })
        .collect();
    snapshot
}

fn live_with(snapshot: ClientShellSnapshot) -> LiveState {
    let mut live = LiveState::default();
    live.status = ConnectionStatus::Connected;
    live.snapshot = Some(Arc::new(snapshot));
    live
}

#[test]
fn background_sync_keeps_only_multiplexed_ssh_hosts_without_colliding_with_selected() {
    let selected_target = Target {
        endpoint: EP_A.parse().unwrap(),
        existing: None,
        pane_id: "shared-id".into(),
        route: Route::Local,
        surface: Surface::Herdr,
    };
    let muxed_ssh = ConnectTarget::Ssh {
        target: "muxed-host".into(),
        session: "default".into(),
    };
    let unmuxed_ssh = ConnectTarget::Ssh {
        target: "plain-host".into(),
        session: "default".into(),
    };
    let wsl = ConnectTarget::Wsl {
        distro: "Ubuntu".into(),
        session: "default".into(),
    };
    let muxed_live = live_with(host_snapshot(&[("shared-id", EP_B), ("remote-1", EP_B)]));
    let plain_live = live_with(host_snapshot(&[("plain-1", EP_B)]));
    let wsl_live = live_with(host_snapshot(&[("wsl-1", EP_B)]));

    let known = background::collect_background_targets(
        vec![selected_target.clone()],
        [
            (&muxed_ssh, &muxed_live),
            (&unmuxed_ssh, &plain_live),
            (&wsl, &wsl_live),
        ],
        |route| matches!(route, Route::Ssh(host) if host == "muxed-host"),
    );

    assert_eq!(known.len(), 2);
    assert_eq!(known[0], selected_target);
    assert_eq!(known[1].pane_id, "remote-1");
    assert_eq!(known[1].route, Route::Ssh("muxed-host".into()));

    // A background Herdr pane is never considered shown on screen for another selected route.
    assert!(background::is_shown_target(
        &known[0],
        Some(&Route::Local),
        &["shared-id".into(), "remote-1".into()],
        &[],
    ));
    assert!(!background::is_shown_target(
        &known[1],
        Some(&Route::Local),
        &["shared-id".into(), "remote-1".into()],
        &[],
    ));
    // Once the user switches back to muxed-host, remote-1 becomes shown and High priority.
    assert!(background::is_shown_target(
        &known[1],
        Some(&Route::Ssh("muxed-host".into())),
        &["remote-1".into()],
        &[],
    ));

    // Background host targets remain bounded by MAX_STREAMS per host.
    let many_panes: Vec<String> = (0..sheprd_chat_protocol::mux::MAX_STREAMS + 10)
        .map(|i| format!("bg-{i}"))
        .collect();
    let pairs: Vec<_> = many_panes.iter().map(|p| (p.as_str(), EP_B)).collect();
    let full_live = live_with(host_snapshot(&pairs));
    let all = background::collect_background_targets(
        vec![selected_target],
        [(&muxed_ssh, &full_live)],
        |_| true,
    );
    let bounded = discovery::bounded_with(
        all,
        |pane| u8::from(pane != "shared-id"),
        |route| matches!(route, Route::Ssh(_)),
    );
    let remote_count = bounded
        .iter()
        .filter(|target| target.route == Route::Ssh("muxed-host".into()))
        .count();
    assert_eq!(remote_count, sheprd_chat_protocol::mux::MAX_STREAMS);
}

#[gpui::test]
fn disk_cache_hydrates_remote_pane_and_applies_delta_snapshot_and_updates_cache(
    cx: &mut gpui::TestAppContext,
) {
    use crate::chat::cache::{Key, Limits, Store, TranscriptCache};

    let dir = tempfile::tempdir().unwrap();
    let cache_root = dir.path().join("chat-cache");
    let target = Target {
        endpoint: EP_A.parse().unwrap(),
        existing: None,
        pane_id: "w1:p1".into(),
        route: Route::Ssh("penso@studio".into()),
        surface: Surface::Herdr,
    };
    let cached_cursor = cursor(88, 10);
    let mut cached_transcript = Transcript::new("Claude");
    cached_transcript.status = Status::Working;
    cached_transcript.entries = vec![
        sample_entry(1, "unchanged cached turn"),
        sample_entry(2, "partial cached reply"),
    ];

    let store = Store::new(cache_root.clone(), Limits::default());
    store
        .save(&Key::for_target(&target), cached_cursor, &cached_transcript)
        .unwrap();

    let (view, _peer, cx) = overlay::open(
        cx,
        ConnectTarget::Ssh {
            target: "penso@studio".into(),
            session: "default".into(),
        },
    );
    cx.update(|_, cx| {
        TranscriptCache::in_dir(cache_root, Limits::default()).install(cx);
    });

    let program = Program::new();
    overlay::poll(&view, &program, cx);
    wait_until(|| {
        cx.run_until_parked();
        overlay::poll(&view, &program, cx);
        cx.debug_bounds("chat-view").is_some()
    });
    assert!(cx.debug_bounds("chat-syncing").is_some());

    // Live dial must send `since: Some(cached_cursor)` at High priority for the visible pane.
    let (mut stream, greeting) = program.accept();
    assert_eq!(greeting, hello(Some(cached_cursor)));
    assert_eq!(
        view.read_with(cx, |v, _| v.chats.pane("w1:p1").unwrap().stream_priority()),
        Priority::High
    );

    // Server replies with a protocol v11 DeltaSnapshot instead of a full Snapshot.
    send(&mut stream, &welcome());
    let mut next_meta = cached_transcript.meta();
    next_meta.status = Status::Idle;
    let delta_cursor = cursor(88, 620);
    send(
        &mut stream,
        &ServerMessage::DeltaSnapshot(Box::new(DeltaSnapshot {
            cursor: delta_cursor,
            base_seq: cached_cursor.seq,
            truncated_before: None,
            entries: vec![
                sample_entry(2, "complete delta reply"),
                sample_entry(3, "fresh entry from delta"),
            ],
            meta: next_meta,
        })),
    );
    wait_until(|| {
        overlay::poll(&view, &program, cx);
        view.read_with(cx, |v, _| {
            v.chats.pane("w1:p1").is_some_and(|p| {
                p.attached()
                    && p.session.since() == Some(delta_cursor)
                    && p.session.transcript().entries.len() == 3
            })
        })
    });
    assert!(cx.debug_bounds("chat-syncing").is_none());
    view.read_with(cx, |v, _| {
        let pane = v.chats.pane("w1:p1").unwrap();
        // DeltaSnapshot applied cleanly in place without resetting the snapshot counter.
        assert_eq!(pane.session.snapshots(), 1);
        assert_eq!(
            pane.session.transcript().entries[0].kind.text(),
            Some("unchanged cached turn")
        );
        assert_eq!(
            pane.session.transcript().entries[1].kind.text(),
            Some("complete delta reply")
        );
        assert_eq!(
            pane.session.transcript().entries[2].kind.text(),
            Some("fresh entry from delta")
        );
    });

    // After the idle debounce, the updated transcript and cursor are persisted back to disk.
    let later = Instant::now() + Duration::from_secs(2);
    view.update(cx, |view, cx| {
        view.flush_chat_cache_writes(later, cx);
    });
    wait_until(|| {
        store
            .load(&Key::for_target(&target))
            .is_some_and(|(cur, tr)| cur == delta_cursor && tr.entries.len() == 3)
    });
}
