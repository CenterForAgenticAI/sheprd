use super::*;

#[test]
fn delta_snapshot_wire_round_trips_and_omits_optional_fields() {
    let cursor = Cursor {
        epoch: Cursor::new_epoch().epoch,
        seq: 512,
    };
    let mut base = Transcript::new("Claude");
    base.status = Status::Working;
    base.clients = 2;
    base.turn = Some(Turn { started_ms: 42_000 });
    base.usage = Some(Usage {
        cost: None,
        size: 200_000,
        used: 12_345,
    });
    let delta = DeltaSnapshot {
        cursor,
        base_seq: 100,
        truncated_before: None,
        entries: vec![agent(5, "updated text"), user(6, "follow-up")],
        meta: base.meta(),
    };
    let message = ServerMessage::DeltaSnapshot(Box::new(delta));
    let json = serde_json::to_value(&message).unwrap();
    assert_eq!(json["type"], "delta_snapshot");
    assert_eq!(json["base_seq"], 100);
    assert!(json.get("truncated_before").is_none());
    let decoded: ServerMessage = serde_json::from_value(json).unwrap();
    assert_eq!(decoded, message);
}

#[test]
fn apply_delta_replaces_appends_truncates_and_syncs_metadata() {
    let mut transcript = Transcript::new("Claude");
    transcript.entries = vec![
        user(1, "old prompt"),
        agent(2, "old reply"),
        tool(3, ToolStatus::InProgress),
    ];
    let mut expected = transcript.clone();
    expected
        .apply(&Change::Truncate { before: EntryId(2) })
        .unwrap();
    expected
        .apply(&Change::Replace {
            entry: tool(3, ToolStatus::Completed),
        })
        .unwrap();
    expected
        .apply(&Change::Push {
            entry: agent(4, "final answer"),
        })
        .unwrap();
    expected
        .apply(&Change::Status {
            status: Status::Idle,
        })
        .unwrap();
    expected
        .apply(&Change::PermissionAsked {
            permission: permission(7),
        })
        .unwrap();
    expected.apply(&Change::AutoAccept { on: true }).unwrap();

    let delta = DeltaSnapshot {
        cursor: Cursor {
            epoch: Cursor::new_epoch().epoch,
            seq: 999,
        },
        base_seq: 10,
        truncated_before: Some(EntryId(2)),
        entries: vec![tool(3, ToolStatus::Completed), agent(4, "final answer")],
        meta: expected.meta(),
    };
    transcript.apply_delta(&delta, false).unwrap();
    assert_eq!(transcript, expected);
}

#[test]
fn apply_delta_preserving_history_retains_entries_before_truncation() {
    let mut transcript = Transcript::new("Claude");
    transcript.entries = vec![user(1, "paged history"), agent(2, "kept"), user(3, "newer")];
    let mut meta = transcript.meta();
    meta.truncated = true;
    let delta = DeltaSnapshot {
        cursor: Cursor {
            epoch: Cursor::new_epoch().epoch,
            seq: 500,
        },
        base_seq: 10,
        truncated_before: Some(EntryId(3)),
        entries: vec![agent(4, "latest")],
        meta,
    };
    transcript.apply_delta(&delta, true).unwrap();
    let ids: Vec<u64> = transcript.entries.iter().map(|entry| entry.id.0).collect();
    assert_eq!(ids, vec![1, 2, 3, 4]);
    assert!(transcript.truncated);
}

#[test]
fn apply_delta_rejects_invalid_deltas_atomically() {
    let mut transcript = Transcript::new("Claude");
    transcript.entries = vec![user(1, "first"), agent(2, "second")];
    transcript.status = Status::Idle;
    let before = transcript.clone();

    // Non-increasing entry ids must fail without mutating the transcript.
    let mut meta = transcript.meta();
    meta.status = Status::Working;
    let bad_order = DeltaSnapshot {
        cursor: Cursor {
            epoch: Cursor::new_epoch().epoch,
            seq: 20,
        },
        base_seq: 5,
        truncated_before: Some(EntryId(2)),
        entries: vec![agent(4, "four"), agent(3, "three")],
        meta,
    };
    assert!(matches!(
        transcript.apply_delta(&bad_order, false),
        Err(Error::EntryOrder {
            id: EntryId(3),
            last: EntryId(4)
        })
    ));
    assert_eq!(transcript, before, "failed apply_delta must be atomic");
}
