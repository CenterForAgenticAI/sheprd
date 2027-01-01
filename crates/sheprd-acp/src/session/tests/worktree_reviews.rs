use super::*;
use crate::attach::Downgrade;
use sheprd_chat_protocol::{
    ReviewKind, ReviewSeverity, ReviewStatus, WorktreeReviewFinding, WorktreeReviewReport,
};
use std::time::{Duration, Instant};
use tempfile::TempDir;

fn sample_report() -> WorktreeReviewReport {
    WorktreeReviewReport {
        id: "code-review".to_owned(),
        name: "Review agent".to_owned(),
        tag: Some("RA".to_owned()),
        summary: Some("1 critical issue".to_owned()),
        findings: vec![WorktreeReviewFinding {
            id: "f-1".to_owned(),
            title: "Potential panic on malformed header".to_owned(),
            body: "Unchecked unwrap on header parsing.".to_owned(),
            severity: ReviewSeverity::P0,
            kind: ReviewKind::Review,
            status: ReviewStatus::Open,
            file_path: Some("src/http.rs".to_owned()),
            line_start: Some(88),
            line_end: Some(92),
            rule: Some("clippy::unwrap_used".to_owned()),
            suggested_code: Some("let header = parse_header(raw)?;".to_owned()),
            created_at: Some(1_700_000_000),
        }],
        updated_at: Some(1_700_000_000),
    }
}

#[test]
fn sibling_chats_share_worktree_reviews_and_status_updates() {
    let dir = TempDir::new().unwrap();
    let store_dir = dir.path().join("chats").join("worktree-rail");
    let wt = dir.path().join("worktree-a");
    let nested = wt.join("crates").join("api");
    std::fs::create_dir_all(wt.join(".git")).unwrap();
    std::fs::create_dir_all(&nested).unwrap();

    let mut cfg_a = config();
    cfg_a.cwd = wt;
    let mut tab_a = harness_with(cfg_a);
    tab_a.session.keep_worktree_rail(store_dir.clone());

    let mut cfg_b = config();
    cfg_b.cwd = nested;
    let mut tab_b = harness_with(cfg_b);
    tab_b.session.keep_worktree_rail(store_dir);

    let (tx_b, rx_b) = bounded(16);
    tab_b.session.handle(Input::Attach(Attach {
        caps: ClientCaps::default(),
        conn: ConnId(1),
        delta: false,
        local: false,
        outbox: tx_b.into(),
        since: None,
    }));
    let cmd_id = CommandId::random();
    tab_b.session.handle(Input::Command {
        command: Command::UpsertWorktreeReview {
            report: Box::new(sample_report()),
        },
        conn: ConnId(1),
        id: cmd_id,
    });
    assert_eq!(tab_b.session.transcript().worktree_reviews.len(), 1);
    assert!(rx_b.try_iter().any(|msg| matches!(
        msg,
        ServerMessage::Ack {
            id,
            rejected: None
        } if id == cmd_id
    )));

    // Tab A sees the review report on its next poll tick.
    let later = Instant::now() + Duration::from_secs(2);
    tab_a.session.tick(later);
    assert_eq!(tab_a.session.transcript().worktree_reviews.len(), 1);
    assert_eq!(
        tab_a.session.transcript().worktree_reviews[0].findings[0].status,
        ReviewStatus::Open
    );

    // Missing report or finding ids must be rejected rather than claiming success.
    let (tx_a, rx_a) = bounded(16);
    tab_a.session.handle(Input::Attach(Attach {
        caps: ClientCaps::default(),
        conn: ConnId(2),
        delta: false,
        local: false,
        outbox: tx_a.into(),
        since: None,
    }));
    let missing_finding = CommandId::random();
    tab_a.session.handle(Input::Command {
        command: Command::SetWorktreeReviewStatus {
            report_id: "code-review".to_owned(),
            finding_id: "does-not-exist".to_owned(),
            status: ReviewStatus::Resolved,
        },
        conn: ConnId(2),
        id: missing_finding,
    });
    assert!(rx_a.try_iter().any(|msg| matches!(
        msg,
        ServerMessage::Ack {
            id,
            rejected: Some(Rejection::UnknownReview),
        } if id == missing_finding
    )));
    let missing_report = CommandId::random();
    tab_a.session.handle(Input::Command {
        command: Command::SetWorktreeReviewStatus {
            report_id: "missing-report".to_owned(),
            finding_id: "f-1".to_owned(),
            status: ReviewStatus::Resolved,
        },
        conn: ConnId(2),
        id: missing_report,
    });
    assert!(rx_a.try_iter().any(|msg| matches!(
        msg,
        ServerMessage::Ack {
            id,
            rejected: Some(Rejection::UnknownReview),
        } if id == missing_report
    )));

    // Tab A marks the finding resolved; Tab B sees the update.
    tab_a.session.handle(Input::Command {
        command: Command::SetWorktreeReviewStatus {
            report_id: "code-review".to_owned(),
            finding_id: "f-1".to_owned(),
            status: ReviewStatus::Resolved,
        },
        conn: ConnId(2),
        id: CommandId::random(),
    });
    assert_eq!(
        tab_a.session.transcript().worktree_reviews[0].findings[0].status,
        ReviewStatus::Resolved
    );

    tab_b.session.tick(later + Duration::from_secs(2));
    assert_eq!(
        tab_b.session.transcript().worktree_reviews[0].findings[0].status,
        ReviewStatus::Resolved
    );

    // Clearing removes the report for both tabs.
    tab_a.session.handle(Input::Command {
        command: Command::RemoveWorktreeReview {
            id: "code-review".to_owned(),
        },
        conn: ConnId(2),
        id: CommandId::random(),
    });
    assert!(tab_a.session.transcript().worktree_reviews.is_empty());
    tab_b.session.tick(later + Duration::from_secs(4));
    assert!(tab_b.session.transcript().worktree_reviews.is_empty());
}

#[test]
fn downgrade_strips_worktree_reviews_for_older_clients() {
    let transcript = Transcript {
        clients: 2,
        worktree_reviews: vec![sample_report()],
        ..Transcript::default()
    };

    let mut old = Downgrade::new(23, false, false, false);
    let snap = old
        .message(ServerMessage::Snapshot {
            cursor: Cursor::new_epoch(),
            transcript: Box::new(transcript),
        })
        .unwrap();
    let ServerMessage::Snapshot { transcript, .. } = snap else {
        panic!("expected snapshot");
    };
    assert!(transcript.worktree_reviews.is_empty());

    let downgraded = old
        .message(ServerMessage::Change {
            change: Change::WorktreeReviews {
                reports: vec![sample_report()],
            },
            cursor: Cursor::new_epoch(),
        })
        .unwrap();
    assert!(matches!(
        downgraded,
        ServerMessage::Change {
            change: Change::Clients { count: 2 },
            ..
        }
    ));
}
