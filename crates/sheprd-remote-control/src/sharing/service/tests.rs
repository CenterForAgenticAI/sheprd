use super::*;
use crate::{control::sharing::PreviewRole, sharing::gateway::peer::Peer};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sheprd_chat_protocol::{
    Cursor, Entry, EntryId, EntryKind, SessionInfo, Tool, ToolContent, ToolKind, ToolStatus,
    Transcript, sharing::Update,
};
use sheprd_relay::client;
use std::time::Duration;

fn sample_transcript() -> Transcript {
    Transcript {
        agent: "Codex".into(),
        session: Some(SessionInfo {
            can_steer: false,
            id: "session-phase2".into(),
            cwd: Some("/private/worktree".into()),
            title: Some("Private title".into()),
            continued: None,
        }),
        entries: vec![
            Entry {
                id: EntryId(1),
                kind: EntryKind::User {
                    guest: None,
                    text: "Can you fix the reconnect bug?".into(),
                    files: 0,
                    note: None,
                },
            },
            Entry {
                id: EntryId(2),
                kind: EntryKind::Thought {
                    text: "Internal chain of thought".into(),
                },
            },
            Entry {
                id: EntryId(3),
                kind: EntryKind::Tool(Tool {
                    call_id: "call-secret".into(),
                    parent: None,
                    title: "Read stream.rs".into(),
                    kind: ToolKind::Read,
                    status: ToolStatus::Completed,
                    locations: vec!["/private/secret/stream.rs".into()],
                    content: vec![ToolContent::Text {
                        text: "Checked cursor guard".into(),
                    }],
                    started_ms: None,
                }),
            },
            Entry {
                id: EntryId(4),
                kind: EntryKind::Agent {
                    text: "Moved the cursor check ahead of the update.".into(),
                },
            },
        ],
        ..Transcript::default()
    }
}

fn policy(history: ShareHistory, include_tools: bool) -> Policy {
    Policy {
        mode: ShareMode::Live,
        history,
        include_tools,
        card: ShareCard::None,
    }
}

#[test]
fn preview_enforces_from_now_and_tool_opt_in() {
    let transcript = sample_transcript();

    let from_now = project_preview(&transcript, policy(ShareHistory::FromNow, false), None)
        .unwrap()
        .0;
    assert!(from_now.entries.is_empty());
    assert_eq!(from_now.total_entries, 0);

    let all_no_tools = project_preview(&transcript, policy(ShareHistory::All, false), None)
        .unwrap()
        .0;
    assert_eq!(all_no_tools.total_entries, 2);
    assert_eq!(all_no_tools.entries[0].role, PreviewRole::User);
    assert_eq!(all_no_tools.entries[1].role, PreviewRole::Agent);
    assert!(!format!("{all_no_tools:?}").contains("Internal chain of thought"));
    assert!(!format!("{all_no_tools:?}").contains("Read stream.rs"));

    let all_with_tools = project_preview(&transcript, policy(ShareHistory::All, true), None)
        .unwrap()
        .0;
    assert_eq!(all_with_tools.total_entries, 3);
    assert_eq!(all_with_tools.entries[1].role, PreviewRole::Tool);
    assert!(all_with_tools.entries[1].text.contains("Read stream.rs"));
    assert!(!format!("{all_with_tools:?}").contains("/private/secret"));
    assert!(!format!("{all_with_tools:?}").contains("call-secret"));
}

#[test]
fn share_link_debug_is_redacted() {
    let link = ShareLink::new("https://relay.example/share/#super-secret-fragment".into());
    assert_eq!(format!("{link:?}"), "[redacted share link]");
    assert_eq!(
        link.expose(),
        "https://relay.example/share/#super-secret-fragment"
    );
}

#[tokio::test]
async fn service_creates_lists_streams_and_revokes_over_real_loopback_relay() {
    let (endpoint, info) =
        sheprd_relay::bind_quic("127.0.0.1:0".parse().unwrap(), None, None).unwrap();
    let quic = endpoint.local_addr().unwrap();
    let pin = URL_SAFE_NO_PAD
        .decode(&info.pin)
        .unwrap()
        .try_into()
        .unwrap();
    let (_, hub) = sheprd_relay::app(&sheprd_relay::Options::default(), Some(info)).unwrap();
    tokio::spawn(sheprd_relay::quic::run(endpoint, hub));

    let dir = tempfile::tempdir().unwrap();
    let sharing_dir = dir.path().join("sharing");
    let service = tokio::task::spawn_blocking(move || Service::open(&sharing_dir))
        .await
        .unwrap()
        .unwrap();
    assert!(service.list().is_empty());

    let endpoint_id = EndpointId::random();
    let cursor = Cursor::new_epoch();
    let initial = sample_transcript();
    let (source_tx, feed) = watch::channel(Some(Snapshot {
        endpoint: endpoint_id.clone(),
        cursor,
        transcript: Arc::new(initial.clone()),
    }));
    let feed_task = tokio::spawn(std::future::pending::<()>());
    let relay = Endpoint::parse("https://relay.example.test").unwrap();
    let host_conn = client::connect(quic, pin).await.unwrap();
    let guest_conn = client::connect(quic, pin).await.unwrap();

    let created = service
        .create_on(
            "w1:p1",
            feed,
            feed_task,
            &relay,
            host_conn,
            Support {
                invitations: false,
                cards: false,
                static_max_secs: None,
            },
            &[],
            Policy {
                mode: ShareMode::Live,
                history: ShareHistory::All,
                include_tools: false,
                card: ShareCard::None,
            },
            None,
            Duration::from_secs(600),
        )
        .await
        .unwrap();

    assert_eq!(created.share.pane, "w1:p1");
    assert_eq!(created.share.grants, 1);
    assert_eq!(created.share.relay, "https://relay.example.test");
    assert_eq!(service.list().len(), 1);

    let (invite, offer) = link::decode(created.link.expose(), &relay, now_ms()).unwrap();
    let mut peer = Peer::connect(
        &guest_conn,
        &offer,
        invite.share,
        invite.grant,
        &invite.capability,
    )
    .await
    .unwrap();
    let first = peer.read(None).await.unwrap();
    let Update::Snapshot {
        cursor: pub_cursor,
        transcript,
    } = first
    else {
        panic!("expected snapshot, got {first:?}");
    };
    assert_eq!(transcript.entries.len(), 2);

    // Push a live update and verify the guest sees only allowed content.
    let mut updated = initial;
    updated.entries.push(Entry {
        id: EntryId(5),
        kind: EntryKind::Agent {
            text: "Regression test passes.".into(),
        },
    });
    source_tx
        .send(Some(Snapshot {
            endpoint: endpoint_id,
            cursor: Cursor {
                seq: cursor.seq + 1,
                ..cursor
            },
            transcript: Arc::new(updated),
        }))
        .unwrap();
    let delta = peer.read(Some(pub_cursor)).await.unwrap();
    assert!(matches!(delta, Update::Changes { .. }));

    // Revoking the share closes the live stream and clears the list.
    service
        .revoke(None, ShareId(created.share.share), None)
        .await
        .unwrap();
    assert!(service.list().is_empty());
    assert!(peer.read(Some(pub_cursor)).await.is_err());
}

#[tokio::test]
async fn expired_share_closes_remote_chat_and_feed_without_list() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("store");
    let service = Service::open(&store).unwrap();

    let (endpoint, info) =
        sheprd_relay::bind_quic("127.0.0.1:0".parse().unwrap(), None, None).unwrap();
    let quic = endpoint.local_addr().unwrap();
    let pin: [u8; 32] = URL_SAFE_NO_PAD
        .decode(&info.pin)
        .unwrap()
        .try_into()
        .unwrap();
    let options = sheprd_relay::Options::default();
    let (_app, hub) = sheprd_relay::app(&options, Some(info)).unwrap();
    tokio::spawn(sheprd_relay::quic::run(endpoint, hub));

    let endpoint_id = EndpointId::random();
    let cursor = Cursor::new_epoch();
    let (_source_tx, feed) = watch::channel(Some(Snapshot {
        endpoint: endpoint_id,
        cursor,
        transcript: Arc::new(sample_transcript()),
    }));
    let feed_task = tokio::spawn(std::future::pending::<()>());
    let feed_handle = feed_task.abort_handle();
    let remote_chat = Chat::dummy_for_test("ssh:m4max/w1:p1");
    let relay = Endpoint::parse("https://relay.example.test").unwrap();
    let host_conn = client::connect(quic, pin).await.unwrap();

    service
        .create_with_chat(
            "ssh:m4max/w1:p1",
            feed,
            feed_task,
            Some(Arc::clone(&remote_chat)),
            &relay,
            host_conn,
            Support {
                invitations: false,
                cards: false,
                static_max_secs: None,
            },
            &[],
            Policy {
                mode: ShareMode::Live,
                history: ShareHistory::All,
                include_tools: false,
                card: ShareCard::None,
            },
            None,
            Duration::from_secs(1),
        )
        .await
        .unwrap();

    assert!(!remote_chat.is_closed());
    // Wait for expiry without ever calling service.list().
    tokio::time::timeout(Duration::from_secs(5), async {
        while !remote_chat.is_closed() || !feed_handle.is_finished() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("expired fallback share should close remote_chat and abort feed_task automatically");
}

mod browser;

#[tokio::test]
async fn a_short_link_opens_the_sealed_invitation_its_relay_holds_until_the_share_ends() {
    let (endpoint, info) =
        sheprd_relay::bind_quic("127.0.0.1:0".parse().unwrap(), None, None).unwrap();
    let quic = endpoint.local_addr().unwrap();
    let pin = URL_SAFE_NO_PAD
        .decode(&info.pin)
        .unwrap()
        .try_into()
        .unwrap();
    let (_, hub) = sheprd_relay::app(&sheprd_relay::Options::default(), Some(info)).unwrap();
    tokio::spawn(sheprd_relay::quic::run(endpoint, Arc::clone(&hub)));
    let dir = tempfile::tempdir().unwrap();
    let sharing_dir = dir.path().join("sharing");
    let service = tokio::task::spawn_blocking(move || Service::open(&sharing_dir))
        .await
        .unwrap()
        .unwrap();
    let (_source, feed) = watch::channel(Some(Snapshot {
        endpoint: EndpointId::random(),
        cursor: Cursor::new_epoch(),
        transcript: Arc::new(sample_transcript()),
    }));
    let relay = Endpoint::parse("https://relay.example.test").unwrap();
    let created = service
        .create_on(
            "w1:p1",
            feed,
            tokio::spawn(std::future::pending::<()>()),
            &relay,
            client::connect(quic, pin).await.unwrap(),
            Support {
                invitations: true,
                cards: true,
                static_max_secs: None,
            },
            &[],
            Policy {
                mode: ShareMode::Live,
                history: ShareHistory::All,
                include_tools: false,
                card: ShareCard::Activity,
            },
            // The image the owner approved in the preview.
            card::png(&sample_transcript(), ShareCard::Activity, None)
                .ok()
                .flatten(),
            Duration::from_secs(600),
        )
        .await
        .unwrap();

    // Only a 32-byte secret is in the link; the relay holds the rest sealed,
    // and the card the link names, which is public.
    let (landing, fragment) = created.link.expose().split_once('#').unwrap();
    // Without fonts (a bare CI image) the link falls back to no card.
    let card = landing
        .strip_prefix("https://relay.example.test/share/")
        .unwrap();
    let card: Option<[u8; 16]> = card::available().then(|| {
        assert_eq!(card.len(), 22);
        assert_eq!(created.share.card, ShareCard::Activity);
        let card = URL_SAFE_NO_PAD.decode(card).unwrap().try_into().unwrap();
        assert!(hub.card(&card).unwrap().starts_with(b"\x89PNG"));
        card
    });
    let landing = "https://relay.example.test/share/";
    let secret: [u8; 32] = URL_SAFE_NO_PAD
        .decode(fragment)
        .unwrap()
        .try_into()
        .unwrap();
    let id = sheprd_tunnel::sealed::id(&secret);
    let held = hub.invitation(&id).unwrap();
    assert!(!String::from_utf8_lossy(&held).contains("capability"));
    let envelope = sheprd_tunnel::sealed::open(&secret, &held).unwrap();
    let long = format!("{landing}#{}", URL_SAFE_NO_PAD.encode(&envelope));
    let (invite, offer) = link::decode(&long, &relay, now_ms()).unwrap();
    let mut peer = Peer::connect(
        &client::connect(quic, pin).await.unwrap(),
        &offer,
        invite.share,
        invite.grant,
        &invite.capability,
    )
    .await
    .unwrap();
    assert!(matches!(
        peer.read(None).await.unwrap(),
        Update::Snapshot { .. }
    ));
    // The daemon's status counts the guest under its pane.
    assert_eq!(service.watching().get("w1:p1"), Some(&1));
    assert_eq!(service.list()[0].viewers, 1);

    service
        .revoke(None, ShareId(created.share.share), None)
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while hub.invitation(&id).is_some() || card.is_some_and(|card| hub.card(&card).is_some()) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn static_snapshot_uploads_sealed_survives_service_drop_and_clamps_to_relay_max() {
    use sheprd_chat_protocol::sharing::snapshot::{STATIC_FRAGMENT_PREFIX, StaticSnapshot};

    let (endpoint, info) =
        sheprd_relay::bind_quic("127.0.0.1:0".parse().unwrap(), None, None).unwrap();
    let quic = endpoint.local_addr().unwrap();
    let pin = URL_SAFE_NO_PAD
        .decode(&info.pin)
        .unwrap()
        .try_into()
        .unwrap();
    let options = sheprd_relay::Options {
        share_viewer: true,
        public_host: Some("relay.example.test".into()),
        max_static_share_duration: Some(Some(Duration::from_secs(1800))),
        ..Default::default()
    };
    let (_, hub) = sheprd_relay::app(&options, Some(info)).unwrap();
    let quic_task = tokio::spawn(sheprd_relay::quic::run(endpoint, Arc::clone(&hub)));

    let dir = tempfile::tempdir().unwrap();
    let sharing_dir = dir.path().join("sharing");
    let open_dir = sharing_dir.clone();
    let service = tokio::task::spawn_blocking(move || Service::open(&open_dir))
        .await
        .unwrap()
        .unwrap();

    let relay = Endpoint::parse("https://relay.example.test").unwrap();
    let transcript = sample_transcript();

    // Asking for 24h on a relay capped at 30m (1800s) clamps to 1800s.
    let created = service
        .create_static_on(
            "w1:p1",
            &transcript,
            &relay,
            client::connect(quic, pin).await.unwrap(),
            Support {
                invitations: true,
                cards: true,
                static_max_secs: Some(1800),
            },
            &[],
            false,
            ShareCard::None,
            None,
            Duration::from_secs(24 * 60 * 60),
        )
        .await
        .unwrap();

    assert_eq!(created.share.mode, ShareMode::Static);
    assert_eq!(created.share.history, ShareHistory::All);
    assert!(!created.share.include_tools);
    assert_eq!(
        created.share.expires_ms - created.share.created_ms,
        1800 * 1000
    );

    // Asking for less time (10m = 600s) uses the shorter duration.
    let shorter = service
        .create_static_on(
            "w1:p1",
            &transcript,
            &relay,
            client::connect(quic, pin).await.unwrap(),
            Support {
                invitations: true,
                cards: false,
                static_max_secs: Some(1800),
            },
            &[],
            true,
            ShareCard::None,
            None,
            Duration::from_secs(600),
        )
        .await
        .unwrap();
    assert_eq!(
        shorter.share.expires_ms - shorter.share.created_ms,
        600 * 1000
    );

    // Drop the host Service completely (simulating the computer shutting down).
    drop(service);

    // The relay still holds the sealed snapshot, cannot read plaintext, and
    // opening with the link's `#s.<secret>` reveals only allowlisted content.
    let (landing, fragment) = created.link.expose().split_once('#').unwrap();
    assert_eq!(landing, "https://relay.example.test/share/");
    let raw_secret = fragment.strip_prefix(STATIC_FRAGMENT_PREFIX).unwrap();
    let secret: [u8; 32] = URL_SAFE_NO_PAD
        .decode(raw_secret)
        .unwrap()
        .try_into()
        .unwrap();
    let id = sheprd_tunnel::sealed::id(&secret);
    let sealed = hub.snapshot(&id).unwrap();
    assert!(!String::from_utf8_lossy(&sealed).contains("Can you fix"));

    let plain = sheprd_tunnel::sealed::open(&secret, &sealed).unwrap();
    let decoded: StaticSnapshot = serde_json::from_slice(&plain).unwrap();
    assert_eq!(decoded.validate("https://relay.example.test"), Ok(()));
    assert_eq!(decoded.transcript.entries.len(), 2);
    assert!(!String::from_utf8_lossy(&plain).contains("Internal chain of thought"));
    assert!(!String::from_utf8_lossy(&plain).contains("/private/"));
    assert!(!String::from_utf8_lossy(&plain).contains("call-secret"));

    // Reopening the Service after restart still remembers the active static
    // shares (metadata + delete token, never the link secret).
    let reopened = tokio::task::spawn_blocking(move || Service::open(&sharing_dir))
        .await
        .unwrap()
        .unwrap();
    let listed = reopened.list();
    assert_eq!(listed.len(), 2);
    assert!(listed.iter().all(|s| s.mode == ShareMode::Static));
    let on_disk = std::fs::read_to_string(dir.path().join("sharing/static-shares.json")).unwrap();
    assert!(!on_disk.contains(raw_secret));
    assert!(!on_disk.contains("Can you fix"));

    quic_task.abort();
}
