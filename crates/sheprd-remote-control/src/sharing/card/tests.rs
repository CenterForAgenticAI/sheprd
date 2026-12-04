use super::*;
use sheprd_chat_protocol::{Entry, EntryId, Tool};

fn tool(title: &str, kind: ToolKind, output: &str, status: ToolStatus) -> EntryKind {
    EntryKind::Tool(Tool {
        call_id: "shared-1".into(),
        content: vec![ToolContent::Text {
            text: output.into(),
        }],
        kind,
        locations: Vec::new(),
        parent: None,
        started_ms: None,
        status,
        title: title.into(),
    })
}

pub(super) fn sample() -> Transcript {
    let kinds = [
        EntryKind::User {
            guest: None,
            text: "Can you wire the **mailbox** into the provider and add a test?".into(),
            files: 0,
            note: None,
        },
        EntryKind::Agent {
            text: "Now wiring the mailbox into the provider: it writes the current edit there and answers the inbox on each tick.".into(),
        },
        tool("Edit crates/moonframe/src/provider.rs", ToolKind::Edit, "", ToolStatus::Completed),
        tool(
            "Run cargo test -p moonframe-edits",
            ToolKind::Execute,
            "\ntest result: ok. 7 passed; 0 failed",
            ToolStatus::Completed,
        ),
        EntryKind::Agent {
            text: "Wiring `moonframe mcp edit` into the binary and offering it to the agents the app starts.".into(),
        },
    ];
    Transcript {
        agent: "Claude".into(),
        status: Status::Working,
        entries: kinds
            .into_iter()
            .enumerate()
            .map(|(index, kind)| Entry {
                id: EntryId(index as u64 + 1),
                kind,
            })
            .collect(),
        ..Transcript::default()
    }
}

#[test]
fn data_counts_the_shared_work_and_takes_the_first_prompt_plain() {
    let data = Data::of(&sample(), None);
    assert_eq!(data.agent, "Claude");
    assert!(data.live);
    assert_eq!(
        (data.messages, data.edits, data.commands, data.failed),
        (3, 1, 1, 0)
    );
    assert_eq!(
        data.prompt.as_deref(),
        Some("Can you wire the mailbox into the provider and add a test?")
    );
    assert_eq!(data.items[3].body, "test result: ok. 7 passed; 0 failed");
}

#[test]
fn transcript_text_is_escaped_and_no_card_is_drawn_for_none() {
    let mut hostile = sample();
    hostile.entries[1].kind = EntryKind::Agent {
        text: "</text><script>alert(1)</script> & \"quotes\"".into(),
    };
    for style in [ShareCard::Activity, ShareCard::Transcript] {
        let svg = svg(&hostile, style, None).unwrap();
        assert!(!svg.contains("<script>"), "{style:?}");
        assert!(usvg::Tree::from_str(&svg, &usvg::Options::default()).is_ok());
    }
    assert!(svg(&hostile, ShareCard::None, None).is_none());
}

#[test]
fn an_empty_share_still_has_a_card() {
    let empty = Transcript {
        agent: "Codex".into(),
        ..Transcript::default()
    };
    assert!(
        svg(&empty, ShareCard::Transcript, None)
            .unwrap()
            .contains("Shared from now")
    );
    assert!(
        svg(&empty, ShareCard::Activity, None)
            .unwrap()
            .contains("A live session with Codex")
    );
}

#[test]
fn wrapping_fits_the_width_and_marks_what_it_cuts() {
    let face = text::Face::sans(25.0);
    let lines = text::wrap(&"word ".repeat(200), face, 300.0, 3);
    assert_eq!(lines.len(), 3);
    assert!(lines.iter().all(|line| face.width(line) <= 300.0));
    assert!(lines[2].ends_with('…'));
    let long = text::wrap(&"x".repeat(500), face, 200.0, 2);
    assert!(long.iter().all(|line| face.width(line) <= 200.0));
    assert_eq!(text::wrap("short", face, 300.0, 3), ["short"]);
}

/// Draws both cards with this computer's fonts. With `SHEPRD_CARD_DIR` set,
/// writes them there to look at.
#[test]
fn cards_draw_as_bounded_pngs() {
    let Ok(_) = fonts() else {
        return;
    };
    for (style, name) in [
        (ShareCard::Activity, "activity"),
        (ShareCard::Transcript, "transcript"),
    ] {
        let png = png(&sample(), style, Some(1_796_359_668_549))
            .unwrap()
            .unwrap();
        assert!(png.starts_with(b"\x89PNG"));
        assert!(png.len() <= MAX_PNG, "{name}: {}", png.len());
        if let Some(dir) = std::env::var_os("SHEPRD_CARD_DIR") {
            std::fs::write(std::path::Path::new(&dir).join(format!("{name}.png")), &png).unwrap();
        }
    }
}

#[test]
fn a_live_card_says_until_when_its_link_works_in_utc() {
    // 2026-12-04 05:27:48.549 UTC, a Friday.
    assert_eq!(
        until(1_796_362_068_549).as_deref(),
        Some("Fri 4 Dec, 05:27 UTC")
    );
    for style in [ShareCard::Activity, ShareCard::Transcript] {
        let svg = svg(&sample(), style, Some(1_796_362_068_549)).unwrap();
        assert!(svg.contains("Fri 4 Dec, 05:27 UTC"), "{style:?}");
    }
    let mut ended = sample();
    ended.status = Status::Exited {
        message: String::new(),
        restarts: false,
    };
    let svg = svg(&ended, ShareCard::Activity, Some(1_796_362_068_549)).unwrap();
    assert!(!svg.contains("UTC"));
}

#[test]
fn only_finished_tools_are_marked_done() {
    let mut running = sample();
    running.entries[3].kind = tool(
        "Run cargo test",
        ToolKind::Execute,
        "",
        ToolStatus::InProgress,
    );
    running.entries[2].kind = tool("Edit src/a.rs", ToolKind::Edit, "", ToolStatus::Pending);
    let svg = svg(&running, ShareCard::Transcript, None).unwrap();
    assert!(!svg.contains("✓"), "{svg}");
    assert!(svg.contains("…") && svg.contains("·"));
}
