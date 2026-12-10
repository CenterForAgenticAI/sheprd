use sheprd_chat_protocol::{Cursor, DeltaSnapshot, REVISION, ServerMessage, Transcript};

use super::*;

#[test]
fn delta_snapshot_reaches_only_revision_thirteen_or_later() {
    let transcript = Transcript::new("Claude");
    let delta = ServerMessage::DeltaSnapshot(Box::new(DeltaSnapshot {
        cursor: Cursor {
            epoch: Cursor::new_epoch().epoch,
            seq: 500,
        },
        base_seq: 10,
        truncated_before: None,
        entries: Vec::new(),
        meta: transcript.meta(),
    }));

    let mut older = Downgrade::new(12, false, false, false);
    assert!(!older.supports_delta());
    assert_eq!(older.message(delta.clone()), None);

    let mut current = Downgrade::new(REVISION, false, false, false);
    assert!(current.supports_delta());
    assert_eq!(current.message(delta.clone()), Some(delta));
}
