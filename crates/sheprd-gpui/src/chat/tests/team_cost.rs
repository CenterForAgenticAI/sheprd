//! What the chats a chat started add to a frame, as one of them streams.
//! Run by hand, in release: `cargo test --release -p sheprd-gpui --lib
//! team_cost -- --ignored --nocapture`.

use super::{overlay::open, team::target};
use crate::chat::{Error, rail_tabs::Front};
use gpui::{TestAppContext, px, size};
use sheprd_chat_protocol::{
    Change, Cursor, Entry, EntryId, EntryKind, ServerMessage, Status, Tool, ToolKind, ToolStatus,
    Transcript,
};
use sheprd_client::ConnectTarget;
use std::time::{Duration, Instant};

const PARENT: &str = "w1:p1";
const FRAMES: usize = 200;
/// As long as the longest chats people keep.
const ENTRIES: u64 = 700;

fn call(id: u64, kind: ToolKind, title: String) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Tool(Tool {
            call_id: format!("call-{id}"),
            content: Vec::new(),
            kind,
            locations: Vec::new(),
            parent: None,
            started_ms: Some(id),
            status: ToolStatus::Completed,
            title,
        }),
    }
}

/// A long chat that edits code first, so its checks are read to the start.
fn long(creator: Option<String>, status: Status) -> Transcript {
    let mut entries = vec![call(1, ToolKind::Edit, "Edit a.rs".into())];
    entries.extend((2..=ENTRIES).map(|id| {
        let script = format!(
            "`cd crates/part-{id} && grep -rn 'fn part' src | head -40; sed -n 1,80p src/lib.rs; git status --short; for file in $(git ls-files | head -5); do wc -l \"$file\"; done; cargo test -p part-{id}`"
        );
        call(id, ToolKind::Execute, script)
    }));
    let mut transcript = Transcript::new("Claude");
    transcript.status = status;
    transcript.creator = creator;
    transcript.entries = entries;
    transcript
}

fn percentile(sorted: &[Duration], at: usize) -> Duration {
    sorted[(sorted.len() - 1) * at / 100]
}

#[gpui::test]
#[ignore = "a measurement, run by hand"]
fn team_cost_by_place(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    cx.simulate_resize(size(px(1400.), px(800.)));
    for (children, place) in [
        (0, "none"),
        (4, "folded strip"),
        (4, "open strip"),
        (4, "board"),
        (12, "folded strip"),
        (12, "open strip"),
        (12, "board"),
    ] {
        let epoch = Cursor::new_epoch();
        view.update(cx, |view, _| {
            let parent = target(PARENT);
            let creator = parent.endpoint.chat_target();
            let names: Vec<String> = (0..12).map(|n| format!("child-{n}")).collect();
            let targets = std::iter::once(parent).chain(names.iter().map(|name| target(name)));
            view.chats
                .reconcile(targets.collect(), Instant::now(), &mut |_, _, _| {
                    Err(Error::Closed)
                });
            let mut hold = |pane: &str, transcript: Transcript| {
                let chat = view.chats.pane_mut(pane).unwrap();
                chat.session.receive(super::welcome()).unwrap();
                let transcript = Box::new(transcript);
                let snapshot = ServerMessage::Snapshot {
                    cursor: epoch,
                    transcript,
                };
                chat.session.receive(snapshot).unwrap();
            };
            hold(PARENT, Transcript::new("Claude"));
            for (index, name) in names.iter().enumerate() {
                let creator = (index < children).then(|| creator.clone());
                let status = if index == 0 {
                    Status::Working
                } else {
                    Status::Idle
                };
                hold(name, long(creator, status));
            }
            let chat = view.chats.pane_mut(PARENT).unwrap();
            chat.team
                .strip
                .set(place == "open strip", crate::motion::now(), true);
            chat.rail = true;
            chat.rail_state.pinned_open = true;
            chat.rail_state.tabs.front = if place == "board" {
                Front::Board
            } else {
                Front::Context
            };
        });
        let mut cursor = epoch;
        let mut frame = || {
            cx.update(|window, cx| {
                let started = Instant::now();
                view.update(cx, |view, cx| {
                    cursor.seq += 1;
                    let entry = call(ENTRIES, ToolKind::Execute, format!("`ls {}`", cursor.seq));
                    let change = Change::Replace { entry };
                    let chat = view.chats.pane_mut("child-0").unwrap();
                    let message = ServerMessage::Change { change, cursor };
                    chat.session.receive(message).unwrap();
                    cx.notify();
                });
                crate::sidebar::layout_tests::full_draw(window, cx).clear(cx);
                started.elapsed()
            })
        };
        for _ in 0..10 {
            frame();
        }
        let mut frames: Vec<Duration> = (0..FRAMES).map(|_| frame()).collect();
        frames.sort();
        let team = cx.update(|_, cx| {
            let view = view.read(cx);
            view.chat_team(view.chats.pane(PARENT).unwrap(), cx).len()
        });
        assert_eq!(team, children);
        eprintln!(
            "{children:>2} chats, {place:<12}: median {:>9.1?}  95th {:>9.1?}  worst {:>9.1?}",
            percentile(&frames, 50),
            percentile(&frames, 95),
            percentile(&frames, 100),
        );
    }
}
