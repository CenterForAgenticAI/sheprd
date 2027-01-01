use sheprd_chat_protocol::{
    Cursor, DeltaSnapshot, HandedOver, OnceContext, OnceMark, REVISION, ServerMessage, Transcript,
};

use super::*;

fn divider() -> Entry {
    let mut entry = handoff_entry();
    if let EntryKind::Handoff(HandedOver { once, .. }) = &mut entry.kind {
        *once = Some(OnceMark::Began {
            model: Some("Haiku 5.5".to_owned()),
            context: OnceContext::Short,
        });
    }
    entry
}

/// Every message that carries entries, holding `entry`.
fn carriers(entry: &Entry) -> [ServerMessage; 4] {
    let epoch = Cursor::new_epoch();
    let mut transcript = Transcript::new("Claude");
    let delta = DeltaSnapshot {
        cursor: epoch,
        base_seq: 0,
        truncated_before: None,
        entries: vec![entry.clone()],
        meta: transcript.meta(),
    };
    transcript.entries.push(entry.clone());
    [
        ServerMessage::Snapshot {
            cursor: epoch,
            transcript: Box::new(transcript),
        },
        change(
            Change::Push {
                entry: entry.clone(),
            },
            1,
            epoch,
        ),
        ServerMessage::DeltaSnapshot(Box::new(delta)),
        ServerMessage::History {
            id: sheprd_chat_protocol::CommandId::random(),
            entries: vec![entry.clone()],
            has_more: false,
            trimmed: false,
        },
    ]
}

fn entries(message: ServerMessage) -> Vec<Entry> {
    match message {
        ServerMessage::Snapshot { transcript, .. } => transcript.entries,
        ServerMessage::Change {
            change: Change::Push { entry },
            ..
        } => vec![entry],
        ServerMessage::DeltaSnapshot(delta) => delta.entries,
        ServerMessage::History { entries, .. } => entries,
        other => panic!("carries no entries: {other:?}"),
    }
}

/// The chat did not change agents, which is all an earlier client could read
/// in the divider, whether it comes live, on attaching or by scrolling back.
#[test]
fn an_earlier_client_reads_dividers_around_one_prompt_as_notices() {
    let plain = handoff_entry();
    for (once, switch) in carriers(&divider()).into_iter().zip(carriers(&plain)) {
        let mut older = Downgrade::new(ONCE - 1, false, false, false);
        let read = entries(older.message(once.clone()).unwrap());
        let EntryKind::Notice { text, .. } = &read[0].kind else {
            panic!("not a notice: {read:?}");
        };
        assert_eq!(text, "Haiku 5.5 for one prompt \u{b7} short handoff");
        // A change of agents is still one.
        assert_eq!(
            entries(older.message(switch).unwrap()),
            std::slice::from_ref(&plain)
        );
        let mut current = Downgrade::new(REVISION, false, false, false);
        assert_eq!(current.message(once.clone()), Some(once));
    }
}
