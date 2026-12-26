use super::*;
use sheprd_chat_protocol::{Entry, EntryId, Tool, ToolContent, ToolKind, ToolStatus};

use crate::session::{compact, totals::Totals};

fn diff(index: u64, size: usize) -> Entry {
    Entry {
        id: EntryId(index),
        kind: EntryKind::Tool(Tool {
            call_id: format!("t{index}"),
            content: vec![ToolContent::Diff {
                new: "+".repeat(size),
                old: Some("-".repeat(size)),
                path: "/work/file".into(),
            }],
            kind: ToolKind::Edit,
            locations: vec!["/work/file".into()],
            parent: None,
            started_ms: None,
            status: ToolStatus::Completed,
            title: "Edit".into(),
        }),
    }
}

#[test]
fn diffs_count_toward_the_text_budget() {
    let entries: Vec<_> = (0..20).map(|index| diff(index, 128 * 1024)).collect();
    let keep = keep_from(&entries);
    assert!(keep > 0);
    let kept: usize = entries[keep..].iter().map(entry_size).sum();
    assert!(kept <= MAX_TRANSCRIPT_TEXT, "{kept}");
    assert!(kept + entry_size(&entries[keep - 1]) > MAX_TRANSCRIPT_TEXT);
}

#[test]
fn the_newest_entry_is_kept_even_over_budget() {
    let entries = vec![diff(0, 1), diff(1, MAX_TRANSCRIPT_TEXT)];
    assert_eq!(keep_from(&entries), 1);
    assert_eq!(keep_from(&entries[1..]), 0);
}

fn output(index: u64, size: usize, status: ToolStatus) -> Entry {
    Entry {
        id: EntryId(index),
        kind: EntryKind::Tool(Tool {
            call_id: format!("t{index}"),
            content: vec![ToolContent::Text {
                text: "é".repeat(size / 2),
            }],
            kind: ToolKind::Execute,
            locations: Vec::new(),
            parent: None,
            started_ms: None,
            status,
            title: "cargo test".into(),
        }),
    }
}

#[test]
fn old_finished_output_is_clipped_before_entries_are_dropped() {
    let entries: Vec<_> = (0..40)
        .map(|index| match index {
            0 => diff(index, 64 * 1024),
            1 => output(index, 64 * 1024, ToolStatus::InProgress),
            _ => output(index, 64 * 1024, ToolStatus::Completed),
        })
        .collect();
    let clipped = compact::compacted(&entries, Totals::of(&entries));
    assert!(!clipped.is_empty());
    for entry in &clipped {
        let EntryKind::Tool(tool) = &entry.kind else {
            panic!("only tools are clipped");
        };
        assert_eq!(tool.status, ToolStatus::Completed, "{:?}", entry.id);
        assert!(entry_size(entry) <= compact::COMPACT_TOOL_TEXT + tool.title.len());
        // Clipping again finds nothing left to clip.
        let entry = std::slice::from_ref(entry);
        assert!(compact::compacted(entry, Totals::of(entry)).is_empty());
    }
    let mut fitted = entries.clone();
    for entry in clipped {
        let index = fitted.iter().position(|kept| kept.id == entry.id).unwrap();
        fitted[index] = entry;
    }
    assert_eq!(keep_from(&fitted), 0);
    // The diff, the running tool, and the newest entry are left whole.
    assert_eq!(fitted[0], entries[0]);
    assert_eq!(fitted[1], entries[1]);
    assert_eq!(fitted.last(), entries.last());
}

#[test]
fn a_prompt_outlasts_a_turn_of_bulky_command_output() {
    let mut harness = ready();
    let id = prompt(&mut harness, 0, "fix the build");
    for index in 0..200 {
        let call = format!("t{index}");
        harness.update(json!({"sessionUpdate": "tool_call", "toolCallId": call,
            "title": "cargo build", "kind": "execute", "status": "in_progress"}));
        harness.update(json!({"sessionUpdate": "tool_call_update", "toolCallId": call,
            "status": "completed",
            "content": [{"type": "content", "content": {"type": "text", "text": "x".repeat(32 * 1024)}}]}));
    }
    harness.respond(id, json!({"stopReason": "end_turn"}));
    let transcript = harness.transcript();
    assert!(!transcript.truncated);
    assert!(matches!(
        &transcript.entries[0].kind,
        EntryKind::User { text, .. } if text == "fix the build"
    ));
    let text: usize = transcript.entries.iter().map(entry_size).sum();
    assert!(text <= MAX_TRANSCRIPT_TEXT, "{text}");
}

#[test]
fn totals_follow_every_change() {
    let mut transcript = Transcript::default();
    let mut totals = Totals::default();
    let entry = |id: u64, kind: EntryKind| Entry {
        id: EntryId(id),
        kind,
    };
    let image = sheprd_chat_protocol::Image {
        byte_len: None,
        data: "aGVsbG8=".to_owned(),
        id: None,
        kind: sheprd_chat_protocol::ImageType::Png,
    };
    let picture = EntryKind::Image {
        author: sheprd_chat_protocol::Author::Agent,
        caption: None,
        image,
    };
    let said = EntryKind::Agent {
        text: "Hello".to_owned(),
    };
    let changes = [
        Change::Push {
            entry: diff(1, 100),
        },
        Change::Push {
            entry: entry(2, said),
        },
        Change::Append {
            id: EntryId(2),
            text: ", été".to_owned(),
        },
        Change::Push {
            entry: entry(3, picture),
        },
        Change::Push {
            entry: output(4, 100, ToolStatus::InProgress),
        },
        Change::Replace {
            entry: output(4, 40, ToolStatus::Completed),
        },
        Change::Status {
            status: Status::Working,
        },
        Change::Truncate { before: EntryId(3) },
        Change::Truncate { before: EntryId(9) },
    ];
    for change in changes {
        totals = totals.after(&transcript, &change);
        transcript.apply(&change).unwrap();
        assert_eq!(totals, Totals::of(&transcript.entries), "{change:?}");
    }
    assert_eq!(totals, Totals::default());
}
