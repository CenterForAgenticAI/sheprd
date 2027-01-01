use super::*;
use crate::notifications::chat::split_pr_digest;
use sheprd_chat_protocol::{
    Automatic, Change, Cursor, Entry, EntryId, EntryKind, NoticeLevel, Permission, PermissionId,
    PermissionKind, PermissionOption, PullRequest, PullRequestAction, ServerMessage, Status,
    Transcript, TurnEnd, TurnSummary, VERSION,
};
use uuid::Uuid;

fn sample_alert(tag: &str, kind: DesktopAlertKind, title: &str, now: Instant) -> DesktopAlert {
    DesktopAlert {
        id: 0,
        tag: tag.to_owned(),
        kind,
        host_label: Some("framework".to_owned()),
        category_pill: None,
        agent: None,
        title: title.to_owned(),
        digest_line: None,
        body: Some("Summary body".to_owned()),
        wizz: false,
        target: DesktopAlertTarget::Automation {
            host: "framework".to_owned(),
        },
        request: None,
        permission_key: None,
        pr_url: None,
        next_step: None,
        at: SystemTime::now(),
        expires_at: now + kind.lifetime(),
        paused_remaining: None,
    }
}

#[test]
fn stack_replaces_same_tag_in_place_and_reports_overflow() {
    let mut store = DesktopAlerts::default();
    let now = Instant::now();
    store.push_active(
        sample_alert("chat:1", DesktopAlertKind::Finished, "First", now),
        now,
    );
    store.push_active(
        sample_alert("chat:2", DesktopAlertKind::PrWatch, "Second", now),
        now,
    );
    store.push_active(
        sample_alert("chat:3", DesktopAlertKind::PrReady, "Third", now),
        now,
    );
    store.push_active(
        sample_alert("chat:4", DesktopAlertKind::Error, "Fourth", now),
        now,
    );
    // Replacing an existing tag updates in place rather than adding a 5th card.
    store.push_active(
        sample_alert("chat:2", DesktopAlertKind::Question, "Second updated", now),
        now,
    );
    assert_eq!(store.active_len(), 4);
    let (visible, overflow) = store.visible_stack(STACK_VISIBLE_LIMIT);
    assert_eq!(visible.len(), 3);
    assert_eq!(overflow, 1);
    assert_eq!(visible[0].title, "Fourth");
    assert_eq!(visible[1].title, "Third");
    assert_eq!(visible[2].title, "Second updated");
}

#[test]
fn hover_pauses_expiry_and_resumes_on_leave() {
    let mut store = DesktopAlerts::default();
    let start = Instant::now();
    store.push_active(
        sample_alert("chat:hover", DesktopAlertKind::Finished, "Hover me", start),
        start,
    );
    let id = store.visible_stack(1).0[0].id;
    // Hover at t+2s (5s remaining of 7s lifetime).
    let hovered_at = start + Duration::from_secs(2);
    store.set_hovered(Some(id), hovered_at);
    // Still alive well past original 7s expiry while hovered.
    let later = start + Duration::from_secs(20);
    assert!(!store.tick(later));
    assert_eq!(store.active_len(), 1);
    // Unhover at t+20s; should stay alive for ~5 more seconds, then expire.
    store.set_hovered(None, later);
    assert!(!store.tick(later + Duration::from_secs(4)));
    assert_eq!(store.active_len(), 1);
    assert!(store.tick(later + Duration::from_secs(6)));
    assert_eq!(store.active_len(), 0);
}

#[test]
fn clear_all_drops_active_cards_and_history() {
    let mut store = DesktopAlerts::default();
    let now = Instant::now();
    let alert = sample_alert("pr:1", DesktopAlertKind::PrReady, "Ready to merge", now);
    store.record_history(&alert, "Local");
    store.push_active(alert, now);
    assert_eq!(store.active_len(), 1);
    assert_eq!(store.history().count(), 1);
    store.clear_all();
    assert_eq!(store.active_len(), 0);
    assert_eq!(store.history().count(), 0);
}

#[test]
fn os_formatting_combines_host_digest_and_body_and_strips_bidi_controls() {
    let now = Instant::now();
    let mut alert = sample_alert("chat:pr", DesktopAlertKind::PrWatch, "tinyASR", now);
    alert.digest_line = Some("#908 · New comment\u{202E} from Greptile\u{0007}".to_owned());
    alert.body = Some("Greptile's comment\u{2066} on #908 is a security review.".to_owned());
    assert_eq!(alert.os_title(), "framework · tinyASR");
    assert_eq!(
        alert.os_body(),
        "#908 · New comment from Greptile\nGreptile's comment on #908 is a security review."
    );
}

#[test]
fn split_pr_digest_separates_pr_watch_and_ci_lines() {
    let (digest, body) = split_pr_digest(
        "#908 · New comment from Greptile\nGreptile's comment on #908 is a security review.",
    );
    assert_eq!(digest.as_deref(), Some("#908 · New comment from Greptile"));
    assert_eq!(
        body.as_deref(),
        Some("Greptile's comment on #908 is a security review.")
    );
    let (digest, body) = split_pr_digest("✅ All checks passed\nReady to merge.");
    assert_eq!(digest.as_deref(), Some("✅ All checks passed"));
    assert_eq!(body.as_deref(), Some("Ready to merge."));
    let (digest, body) = split_pr_digest("Finished refactoring the module.");
    assert_eq!(digest, None);
    assert_eq!(body.as_deref(), Some("Finished refactoring the module."));
}

#[test]
fn live_session_changes_emit_pr_watch_permission_clear_error_and_wizz() {
    use crate::chat::session::Session;
    use sheprd_remote_control::push::{Kind, Urgency};

    let epoch = Uuid::new_v4();
    let mut session = Session::default();
    session.set_notify_context("pane-1".into(), "Review".into(), "tinyASR".into());
    session
        .receive(ServerMessage::Welcome {
            agent: "Claude".into(),
            pane: Some("pane-1".into()),
            version: VERSION,
        })
        .unwrap();
    // Initial snapshot never emits notifications.
    session
        .receive(ServerMessage::Snapshot {
            cursor: Cursor { epoch, seq: 1 },
            transcript: Box::new(Transcript::default()),
        })
        .unwrap();
    assert!(session.take_notifications().is_empty());

    // 1) PR watch automatic prompt -> agent replies with ::wizz -> TurnEnded emits rich PR watch digest.
    let mut seq = 1;
    let mut push_change = |session: &mut Session, change: Change| {
        seq += 1;
        session
            .receive(ServerMessage::Change {
                cursor: Cursor { epoch, seq },
                change,
            })
            .unwrap();
    };
    // Silent PR-watch turn (no ::wizz) stays quiet, matching mobile push.
    push_change(
        &mut session,
        Change::Push {
            entry: Entry {
                id: EntryId(1),
                kind: EntryKind::User {
                    text: format!(
                        "{}\n\nsheprd-labs/tinyASR#908 (https://github.com/sheprd-labs/tinyASR/pull/908):\n- A check passed.",
                        Automatic::PullRequests.header()
                    ),
                    files: 0,
                    guest: None,
                    note: None,
                },
            },
        },
    );
    push_change(
        &mut session,
        Change::Push {
            entry: Entry {
                id: EntryId(2),
                kind: EntryKind::Agent {
                    text: "Noted.".into(),
                },
            },
        },
    );
    push_change(
        &mut session,
        Change::Push {
            entry: Entry {
                id: EntryId(3),
                kind: EntryKind::Turn(TurnSummary {
                    model: None,
                    end: TurnEnd::Done,
                    ended_ms: None,
                    duration_ms: 400,
                    patch: None,
                    tokens: None,
                }),
            },
        },
    );
    assert!(session.take_notifications().is_empty());

    // PR-watch comment where the agent calls ::wizz (as in the Greptile screenshot).
    push_change(
        &mut session,
        Change::Push {
            entry: Entry {
                id: EntryId(4),
                kind: EntryKind::User {
                    text: format!(
                        "{}\n\nsheprd-labs/tinyASR#908 (https://github.com/sheprd-labs/tinyASR/pull/908):\n- New comment from Greptile.",
                        Automatic::PullRequests.header()
                    ),
                    files: 0,
                    guest: None,
                    note: None,
                },
            },
        },
    );
    push_change(
        &mut session,
        Change::PullRequest {
            pull_request: PullRequest {
                actions: vec![PullRequestAction::Pushed],
                number: 908,
                repo: "sheprd-labs/tinyASR".into(),
                url: "https://github.com/sheprd-labs/tinyASR/pull/908".into(),
            },
        },
    );
    push_change(
        &mut session,
        Change::Push {
            entry: Entry {
                id: EntryId(5),
                kind: EntryKind::Agent {
                    text: "::wizz\nGreptile's comment on #908 is a security review.\n::next Address review comments".into(),
                },
            },
        },
    );
    push_change(
        &mut session,
        Change::Push {
            entry: Entry {
                id: EntryId(6),
                kind: EntryKind::Turn(TurnSummary {
                    model: None,
                    end: TurnEnd::Done,
                    ended_ms: None,
                    duration_ms: 1200,
                    patch: None,
                    tokens: None,
                }),
            },
        },
    );
    let events = session.take_notifications();
    assert_eq!(events.len(), 1);
    let crate::chat::session::notifications::Event::Notify(note) = &events[0] else {
        panic!("expected Notify event");
    };
    assert_eq!(note.kind, Kind::TurnEnded);
    assert_eq!(note.title, "tinyASR");
    assert!(note.wizz);
    assert_eq!(note.urgency, Urgency::High);
    assert_eq!(
        note.body,
        "#908 · New comment from Greptile\nGreptile's comment on #908 is a security review."
    );
    assert_eq!(
        note.pr.as_deref(),
        Some("https://github.com/sheprd-labs/tinyASR/pull/908")
    );
    assert_eq!(note.next, vec!["Address review comments"]);

    // 2) PermissionAsked -> Question, PermissionResolved -> ClearPermission(epoch, perm_id).
    let perm_id = PermissionId(42);
    push_change(
        &mut session,
        Change::PermissionAsked {
            permission: Permission {
                id: perm_id,
                title: "Run cargo test".into(),
                call_id: None,
                options: vec![PermissionOption {
                    id: "allow".into(),
                    name: "Allow".into(),
                    kind: PermissionKind::AllowOnce,
                }],
                question: None,
                guest: None,
            },
        },
    );
    let events = session.take_notifications();
    assert_eq!(events.len(), 1);
    let crate::chat::session::notifications::Event::Notify(note) = &events[0] else {
        panic!("expected Notify event");
    };
    assert_eq!(note.kind, Kind::Question);
    assert!(!note.clear);

    push_change(&mut session, Change::PermissionResolved { id: perm_id });
    let events = session.take_notifications();
    assert_eq!(events.len(), 1);
    assert!(matches!(
        events[0],
        crate::chat::session::notifications::Event::ClearPermission {
            epoch: e,
            permission: p
        } if e == epoch && p == perm_id
    ));

    // 3) Error notice -> Kind::Error.
    push_change(
        &mut session,
        Change::Push {
            entry: Entry {
                id: EntryId(7),
                kind: EntryKind::Notice {
                    level: NoticeLevel::Error,
                    text: "API rate limit exceeded".into(),
                    details: None,
                    answers: Vec::new(),
                },
            },
        },
    );
    let events = session.take_notifications();
    assert_eq!(events.len(), 1);
    assert!(matches!(
        &events[0],
        crate::chat::session::notifications::Event::Notify(note) if note.kind == Kind::Error
    ));
    assert_eq!(session.transcript().status, Status::Starting);
}

#[test]
fn alloc_id_returns_strictly_unique_nonzero_ids() {
    let mut store = DesktopAlerts::default();
    let a = store.alloc_id();
    let b = store.alloc_id();
    let c = store.alloc_id();
    assert_eq!((a, b, c), (1, 2, 3));
}

#[test]
fn delay_chat_holds_replaces_cancels_on_dismiss_and_releases_when_due() {
    let mut store = DesktopAlerts::default();
    let start = Instant::now();
    let win_a = WindowId::from(1);
    let win_b = WindowId::from(2);
    let target = Box::new(crate::chat::Target {
        endpoint: sheprd_chat_protocol::EndpointId::random(),
        existing: None,
        pane_id: "pane-1".into(),
        route: crate::chat::Route::Local,
        surface: crate::chat::Surface::Herdr,
    });
    store.delay_chat(DelayedChatAlert {
        window_id: win_a,
        ready_at: start + Duration::from_secs(3),
        alert: sample_alert(
            "chat:local:pane-1",
            DesktopAlertKind::Question,
            "First",
            start,
        ),
        chat_key: "pane-1".into(),
        target: target.clone(),
        permission_id: Some(PermissionId(1)),
    });
    // Not due yet at t+2s.
    assert!(
        store
            .take_due_chat(win_a, start + Duration::from_secs(2), |_| true)
            .is_empty()
    );
    // Another window cannot consume win_a's delayed alert even once due.
    assert!(
        store
            .take_due_chat(win_b, start + Duration::from_secs(5), |_| true)
            .is_empty()
    );
    // Dismissing the tag cancels the delayed alert before it fires.
    assert!(store.dismiss_tag("chat:local:pane-1"));
    assert!(
        store
            .take_due_chat(win_a, start + Duration::from_secs(5), |_| true)
            .is_empty()
    );

    // Queueing again and advancing past ready_at releases it only to win_a.
    store.delay_chat(DelayedChatAlert {
        window_id: win_a,
        ready_at: start + Duration::from_secs(2),
        alert: sample_alert(
            "chat:local:pane-1",
            DesktopAlertKind::Finished,
            "Done",
            start,
        ),
        chat_key: "pane-1".into(),
        target,
        permission_id: None,
    });
    let due = store.take_due_chat(win_a, start + Duration::from_secs(2), |_| true);
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].alert.title, "Done");
}

#[test]
fn clear_all_forgets_remote_pending_posts_even_when_presentation_queues_empty() {
    let mut store = DesktopAlerts::default();
    let host = crate::core_terminals::Host::Remote(crate::browser::Scope::endpoint("framework"));
    let start = Instant::now();
    let term = TerminalId::new("t-remote").unwrap();
    let heard = store.remote_heard.entry(host.clone()).or_default();
    heard.hear(
        start,
        [(&term, sheprd_backend::AgentStatus::Working, None)],
        |_| true,
    );
    for (t, news) in heard.hear(
        start + Duration::from_millis(10),
        [(&term, sheprd_backend::AgentStatus::Done, None)],
        |_| true,
    ) {
        heard.push(start + Duration::from_millis(10), t, news);
    }
    // Presentation queues are empty, yet clear_all must still drop pending remote posts.
    assert_eq!(store.active_len(), 0);
    store.clear_all();
    let posts = store
        .remote_heard
        .get_mut(&host)
        .unwrap()
        .take_posts(start + Duration::from_secs(5), Duration::from_secs(1));
    assert!(posts.is_empty());
}

#[test]
fn reconnect_catch_up_replays_emit_no_notifications_but_keep_turn_pull() {
    use crate::chat::session::Session;

    let epoch = Uuid::new_v4();
    let mut session = Session::default();
    session.set_notify_context("pane-1".into(), "Review".into(), "tinyASR".into());
    session
        .receive(ServerMessage::Welcome {
            agent: "Claude".into(),
            pane: Some("pane-1".into()),
            version: VERSION,
        })
        .unwrap();
    // Initial snapshot with a pending permission brings session current; then
    // begin() simulates a reconnect where catch_up resets to Behind.
    let perm_id = PermissionId(77);
    let mut initial = Transcript::default();
    initial.permissions.push(Permission {
        id: perm_id,
        title: "Run deploy".into(),
        call_id: None,
        options: vec![PermissionOption {
            id: "allow".into(),
            name: "Allow".into(),
            kind: PermissionKind::AllowOnce,
        }],
        question: None,
        guest: None,
    });
    session
        .receive(ServerMessage::Snapshot {
            cursor: Cursor { epoch, seq: 1 },
            transcript: Box::new(initial),
        })
        .unwrap();
    session.begin();
    session
        .receive(ServerMessage::Welcome {
            agent: "Claude".into(),
            pane: Some("pane-1".into()),
            version: VERSION,
        })
        .unwrap();
    // Replayed error during catch-up must NOT emit a fresh notification.
    session
        .receive(ServerMessage::Change {
            cursor: Cursor { epoch, seq: 2 },
            change: Change::Push {
                entry: Entry {
                    id: EntryId(1),
                    kind: EntryKind::Notice {
                        level: NoticeLevel::Error,
                        text: "Old replayed error".into(),
                        details: None,
                        answers: Vec::new(),
                    },
                },
            },
        })
        .unwrap();
    assert!(session.take_notifications().is_empty());
    // Replayed PermissionResolved during catch-up MUST still emit a scoped
    // ClearPermission so an already-delivered approval banner is dismissed
    // without touching any newer approval shown by another window.
    session
        .receive(ServerMessage::Change {
            cursor: Cursor { epoch, seq: 3 },
            change: Change::PermissionResolved { id: perm_id },
        })
        .unwrap();
    let events = session.take_notifications();
    assert_eq!(events.len(), 1);
    assert!(matches!(
        events[0],
        crate::chat::session::notifications::Event::ClearPermission {
            epoch: e,
            permission: p
        } if e == epoch && p == perm_id
    ));
}

#[test]
fn dismiss_permission_leaves_newer_approval_for_same_chat_intact() {
    let mut store = DesktopAlerts::default();
    let now = Instant::now();
    let epoch = Uuid::new_v4();
    let perm_a = PermissionId(1);
    let perm_b = PermissionId(2);
    let mut alert_b = sample_alert(
        "chat:local:pane-1",
        DesktopAlertKind::Question,
        "Approve B",
        now,
    );
    alert_b.permission_key = Some((epoch, perm_b));
    store.push_active(alert_b, now);
    // Replaying resolution of older permission A must NOT dismiss B.
    assert!(!store.dismiss_permission("chat:local:pane-1", (epoch, perm_a)));
    assert_eq!(store.active_len(), 1);
    // Resolving B with the matching epoch DOES dismiss B.
    assert!(store.dismiss_permission("chat:local:pane-1", (epoch, perm_b)));
    assert_eq!(store.active_len(), 0);
}

#[test]
fn request_for_permission_targets_exact_permission_when_multiple_are_pending() {
    use crate::window::system_notifications::answers::Request;

    let perm_a = Permission {
        id: PermissionId(10),
        title: "Read file".into(),
        call_id: None,
        options: vec![PermissionOption {
            id: "allow-a".into(),
            name: "Allow A".into(),
            kind: PermissionKind::AllowOnce,
        }],
        question: None,
        guest: None,
    };
    let perm_b = Permission {
        id: PermissionId(20),
        title: "Run deploy".into(),
        call_id: None,
        options: vec![PermissionOption {
            id: "allow-b".into(),
            name: "Allow B".into(),
            kind: PermissionKind::AllowOnce,
        }],
        question: None,
        guest: None,
    };
    let mut transcript = Transcript::default();
    transcript.permissions.push(perm_a.clone());
    transcript.permissions.push(perm_b.clone());
    let target = crate::chat::Target {
        endpoint: sheprd_chat_protocol::EndpointId::random(),
        existing: None,
        pane_id: "pane-1".into(),
        route: crate::chat::Route::Local,
        surface: crate::chat::Surface::Herdr,
    };
    let req = Request::for_permission(
        "pane-1",
        &target,
        Some(Uuid::new_v4()),
        &transcript,
        &perm_b,
    )
    .unwrap();
    assert_eq!(req.permission, PermissionId(20));
    assert_eq!(req.answers[0].label, "Allow B");
}
