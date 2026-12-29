use crate::hub::chat::*;
use sheprd_chat_protocol::{Change, DeltaSnapshot, RailPanel};

fn panel(id: &str, dot: &str) -> serde_json::Result<RailPanel> {
    serde_json::from_value(serde_json::json!({
        "id": id, "title": "Tests",
        "body": [{"type": "list", "id": "checks", "items": [{"title": "restores", "dot": dot}]}],
    }))
}

#[test]
fn panels_stay_out_of_the_transcript_and_still_tell_of_failed_tests()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let chat = Chat::dummy_for_test("p1");
    let mut cursor = Cursor::new_epoch();
    let transcript = Transcript {
        rail_panels: vec![panel("run", "success")?],
        ..Transcript::default()
    };
    let snapshot = ServerMessage::Snapshot {
        cursor,
        transcript: Box::new(transcript),
    };
    assert!(chat.receive(snapshot, &chat.all));
    assert!(chat.base().0.rail_panels.is_empty());
    assert_eq!(chat.rail().panels.len(), 1);
    assert_eq!(chat.summary().failed_tests, None);

    let (_, mut events) = chat.subscribe();
    cursor.seq += 1;
    let change = Change::RailPanelUpsert {
        panel: Box::new(panel("run", "danger")?),
    };
    assert!(chat.receive(ServerMessage::Change { change, cursor }, &chat.all));
    assert!(chat.summary().failed_tests.is_some());
    assert!(chat.view().transcript.rail_panels.is_empty());
    let Ok(Event::Change { change, cursor: at }) = events.try_recv() else {
        panic!("the cursor did not move");
    };
    assert_eq!(at, cursor);
    assert!(matches!(*change, Change::Clients { .. }));
    assert!(matches!(events.try_recv(), Ok(Event::Rail)));

    cursor.seq += 1;
    let change = Change::RailPanelRemove { id: "run".into() };
    assert!(chat.receive(ServerMessage::Change { change, cursor }, &chat.all));
    assert_eq!(chat.rail(), rail::Rail::default());
    Ok(())
}

#[test]
fn a_delta_snapshot_replaces_the_rail_and_keeps_it_out_of_the_transcript()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let chat = Chat::dummy_for_test("p1");
    let mut cursor = Cursor::new_epoch();
    let transcript = Transcript {
        rail_panels: vec![panel("old", "success")?],
        ..Transcript::default()
    };
    assert!(chat.receive(
        ServerMessage::Snapshot {
            cursor,
            transcript: Box::new(transcript),
        },
        &chat.all,
    ));

    for panels in [vec![panel("new", "danger")?], Vec::new()] {
        let base_seq = cursor.seq;
        cursor.seq += 1;
        let meta = Transcript {
            rail_panels: panels.clone(),
            ..Transcript::default()
        }
        .meta();
        let delta = DeltaSnapshot {
            cursor,
            base_seq,
            truncated_before: None,
            entries: Vec::new(),
            meta,
        };
        assert!(chat.receive(ServerMessage::DeltaSnapshot(Box::new(delta)), &chat.all));
        assert!(chat.view().transcript.rail_panels.is_empty());
        assert_eq!(chat.rail().panels, panels);
        assert_eq!(chat.summary().failed_tests.is_some(), !panels.is_empty());
    }
    Ok(())
}
