//! What a streamed chunk costs in a long chat.

use super::*;
use std::time::Instant;

/// `cargo test --release -p sheprd-acp chunk_cost -- --ignored --nocapture`
#[test]
#[ignore = "a timing, run by hand"]
fn chunk_cost() {
    const CHUNKS: usize = 4000;
    for calls in [100, 1990] {
        let mut harness = ready();
        for index in 0..calls {
            harness.update(json!({"sessionUpdate": "tool_call",
                "toolCallId": format!("t{index}"), "title": "cargo build", "kind": "execute",
                "status": "completed",
                "content": [{"type": "content", "content": {"type": "text", "text": "x".repeat(900)}}]}));
        }
        prompt(&mut harness, 0, "go on");
        harness.agent_says("Yes.");
        assert_eq!(harness.transcript().entries.len(), calls + 2);
        let mut took: Vec<_> = (0..CHUNKS)
            .map(|_| {
                let started = Instant::now();
                harness.agent_says(" word");
                started.elapsed()
            })
            .collect();
        took.sort();
        println!("{calls} calls: p50 {:?} a chunk", took[CHUNKS / 2]);
    }
}

/// Telling whether a chat fits its bounds, by counting it and by its
/// totals, past the length one keeps today.
#[test]
#[ignore = "a timing, run by hand: chunk_cost runs it too"]
fn chunk_cost_of_bounds() {
    use crate::session::totals::Totals;
    use sheprd_chat_protocol::{Change, Entry, EntryId, Transcript};
    const ROUNDS: u32 = 2000;
    for count in [2_000, 20_000] {
        let entries = (1..=count).map(|id| Entry {
            id: EntryId(id),
            kind: EntryKind::Agent {
                text: "word ".repeat(20),
            },
        });
        let transcript = Transcript {
            entries: entries.collect(),
            ..Transcript::default()
        };
        let started = Instant::now();
        for _ in 0..ROUNDS {
            std::hint::black_box(Totals::of(std::hint::black_box(&transcript.entries)));
        }
        let counted = started.elapsed() / ROUNDS;
        let mut totals = Totals::of(&transcript.entries);
        let chunk = Change::Append {
            id: EntryId(count),
            text: " word".to_owned(),
        };
        let started = Instant::now();
        for _ in 0..ROUNDS {
            totals = std::hint::black_box(totals).after(&transcript, &chunk);
        }
        let kept = started.elapsed() / ROUNDS;
        println!("{count} entries: counted in {counted:?}, kept in {kept:?}");
    }
}
