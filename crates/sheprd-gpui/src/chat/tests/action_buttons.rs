use super::*;
use crate::chat::{
    prepared::{Body, Part, Prepared},
    rich::{Block, Inline},
    selection::{Cell, Region},
};

fn user(id: u64, text: &str) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::User {
            guest: None,
            text: text.into(),
            files: 0,
            note: None,
        },
    }
}

fn shape(text: &str) -> Vec<String> {
    visual::message(text).1
}

/// The link destinations of the message's rich prose, in order.
fn prose_links(text: &str) -> Vec<String> {
    let (prepared, _) = visual::message(text);
    let Body::Message(parts) = &*prepared.body(EntryId(1)).unwrap() else {
        panic!("not a message");
    };
    parts
        .iter()
        .filter_map(|part| match part {
            Part::Rich(blocks) => Some(blocks),
            _ => None,
        })
        .flat_map(|blocks| blocks.iter())
        .filter_map(|block| match block {
            Block::Paragraph { content, .. } => Some(content),
            _ => None,
        })
        .flat_map(|content| content.iter())
        .filter_map(|inline| match inline {
            Inline::Text(_, style) => style.link.clone(),
            _ => None,
        })
        .collect()
}

#[test]
fn consecutive_button_lines_make_one_row_after_the_prose() {
    assert_eq!(
        shape(
            "The Android build is ready.\n\
             ::button[Install with OTA](https://example.com/ota/abc)\n\
             ::button[Open the PR](https://github.com/o/r/pull/1)\n"
        ),
        [
            "text:The Android build is ready.",
            "buttons:Install with OTA=https://example.com/ota/abc|Open the PR=https://github.com/o/r/pull/1",
        ]
    );
}

#[test]
fn blank_lines_keep_a_row_and_prose_starts_a_new_one() {
    assert_eq!(
        shape("::button[A](https://a.example/)\n\n\n::button[B](https://b.example/)"),
        ["buttons:A=https://a.example/|B=https://b.example/"]
    );
    assert_eq!(
        shape("::button[A](https://a.example/)\nOr else\n::button[B](https://b.example/)"),
        [
            "buttons:A=https://a.example/",
            "text:Or else",
            "buttons:B=https://b.example/",
        ]
    );
}

#[test]
fn button_lines_in_code_fences_stay_code() {
    assert_eq!(
        shape("```\n::button[A](https://a.example/)\n```"),
        ["text:::button[A](https://a.example/)"]
    );
}

#[test]
fn a_bubble_shows_its_button_lines_as_links() {
    assert_eq!(
        shape(":::slam\n::button[Open](https://a.example/)\n:::"),
        ["bubble:slam"]
    );
}

#[test]
fn buttons_past_the_cap_read_as_markdown_links() {
    use sheprd_chat_protocol::action_button::MAX_BUTTONS;
    let text: String = (0..MAX_BUTTONS + 2)
        .map(|index| format!("::button[B{index}](https://b.example/{index})\n"))
        .collect();
    let parts = shape(&text);
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].matches('=').count(), MAX_BUTTONS);
    assert_eq!(
        parts[1],
        format!("text:B{MAX_BUTTONS} B{}", MAX_BUTTONS + 1)
    );
    assert_eq!(
        prose_links(&text),
        [
            format!("https://b.example/{MAX_BUTTONS}"),
            format!("https://b.example/{}", MAX_BUTTONS + 1),
        ]
    );
}

#[test]
fn a_destination_prose_would_not_open_is_no_button() {
    // Prose writes an unopenable link out literally; the button does too.
    let text = "::button[Run](javascript:alert(1))\n::button[Mail](mailto:a@b.example)\n";
    let parts = shape(text);
    assert!(parts.iter().all(|part| !part.starts_with("buttons:")));
    assert!(prose_links(text).is_empty());
    // A Sheprd screen link opens as it does in prose.
    assert_eq!(
        shape("::button[Show](sheprd://workspace/w1)"),
        ["buttons:Show=sheprd://workspace/w1"]
    );
}

#[test]
fn a_users_button_line_stays_text() {
    let mut transcript = Transcript::new("Claude");
    transcript.entries = vec![user(1, "::button[A](https://a.example/)")];
    let mut prepared = Prepared::default();
    prepared.update(&transcript, &[(EntryId(1), 1)]);
    let Body::Message(parts) = &*prepared.body(EntryId(1)).unwrap() else {
        panic!("not a message");
    };
    assert!(!parts.iter().any(|part| matches!(part, Part::Buttons(_))));
}

#[test]
fn a_row_copies_as_its_links() {
    let (prepared, _) = visual::message(
        "Ready.\n::button[Install](https://a.example/)\n::button[PR](https://b.example/)",
    );
    let document = prepared.text();
    let key = document
        .key(EntryId(1), Region::Body(1), Cell::default())
        .unwrap();
    assert_eq!(
        document.segment(key).unwrap().text(),
        "[Install](https://a.example/)\n[PR](https://b.example/)"
    );
}

#[gpui::test]
fn an_ssh_chats_file_button_reads_as_inert_text(cx: &mut gpui::TestAppContext) {
    let (view, _peer, cx) = overlay::open(
        cx,
        sheprd_client::ConnectTarget::Ssh {
            target: "synthetic-host".into(),
            session: "default".into(),
        },
    );
    let program = Program::new();
    let _stream = overlay::attach_with(
        &view,
        &program,
        snapshot(
            cursor(1, 0),
            vec![agent(
                1,
                "Ready.\n::button[Open log](/tmp/build.log)\n::button[Site](https://example.com)",
            )],
        ),
        cx,
    );
    assert!(cx.debug_bounds("chat-button-inert-0").is_some());
    assert!(cx.debug_bounds("chat-button-0").is_none());
    let site = cx.debug_bounds("chat-button-1").unwrap();
    cx.simulate_click(site.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(cx.opened_url().as_deref(), Some("https://example.com/"));
}

#[test]
fn a_button_keeps_when_its_link_expires() {
    let (prepared, _) = visual::message(
        "::button[Install](https://x.test/ota){expires=2026-12-11T18:42:05Z}\n::button[Open](https://y.test)",
    );
    let Body::Message(parts) = &*prepared.body(EntryId(1)).unwrap() else {
        panic!("not a message");
    };
    let Some(Part::Buttons(row)) = parts.first() else {
        panic!("no button row: {parts:?}");
    };
    let expiries: Vec<_> = row.iter().map(|button| button.expires).collect();
    assert_eq!(expiries, [Some(1_797_014_525), None]);
    // A copy of the message holds the plain link, without the expiry.
    assert_eq!(row[0].markdown(), "[Install](https://x.test/ota)");
}

#[test]
fn screen_buttons_hide_ids_and_keep_their_destinations() {
    use crate::i18n::fl;
    let tab = fl!("chat-vm-open-tab");
    let space = fl!("open-checkout-operation");
    let source = "Review (`core:t6kxx`, Antigravity) in space-0123456789abcdef. \
                  [Dashboard](sheprd://workspace/w1?on=studio) or (core:t7).";
    assert_eq!(
        shape(source),
        [format!(
            "text:Review ({tab}, Antigravity) in {space}. Dashboard or ({tab})."
        )]
    );
    assert_eq!(
        prose_links(source),
        [
            "sheprd://term/core:t6kxx",
            "sheprd://workspace/space-0123456789abcdef",
            "sheprd://workspace/w1?on=studio",
            "sheprd://term/core:t7",
        ]
    );
    assert_eq!(
        shape("[`core:t7`](sheprd://chat/core:t7) sheprd://workspace/w1."),
        [format!("text:{tab} {space}.")]
    );
    assert_eq!(
        shape("::button[core:t7](sheprd://chat/core:t7)"),
        [format!("buttons:{tab}=sheprd://chat/core:t7")]
    );
}

#[test]
fn screen_buttons_leave_commands_code_and_other_links_alone() {
    let source = "`sheprd chat message --pane core:t7` core:t7/path xcore:t2 space-name t7 core:t";
    assert!(prose_links(source).is_empty());
    assert_eq!(shape("```\ncore:t7\n```"), ["text:core:t7"]);
    assert_eq!(
        prose_links("[`core:t7`](https://example.org/)"),
        ["https://example.org/"]
    );
    let blocks = rich::parse_with(
        "core:t7 `core:t8`",
        rich::Markdown::Lines,
        &mut crate::chat::visual::Visuals::default(),
    )
    .unwrap();
    let Block::Paragraph { content, .. } = &blocks[0] else {
        panic!("paragraph")
    };
    assert!(
        content
            .iter()
            .all(|part| matches!(part, Inline::Text(_, style) if style.link.is_none()))
    );
}

#[test]
fn screen_buttons_reject_direction_controls_in_destinations() {
    for source in [
        "[ ](sheprd://chat/a\u{202e}b)",
        "[Review](sheprd://chat/a\u{2066}b?on=studio)",
        "::button[Review](sheprd://chat/a\u{202e}b)",
    ] {
        assert!(prose_links(source).is_empty());
        let parts = shape(source);
        assert!(parts.iter().all(|part| part.starts_with("text:")));
        assert!(
            parts
                .iter()
                .all(|part| !part.contains(crate::notifications::unsafe_char))
        );
    }
    assert_eq!(
        shape("::button[Re\u{202e}view](sheprd://chat/core:t7)"),
        ["text:Review"]
    );
}

#[test]
fn screen_buttons_in_remote_replies_need_an_explicit_host() {
    let blocks = rich::parse(
        "`core:t7` [Review](sheprd://chat/core:t8?on=studio)",
        &mut crate::chat::visual::Visuals::default(),
    )
    .unwrap();
    let Block::Paragraph { content, .. } = &blocks[0] else {
        panic!("paragraph")
    };
    assert!(matches!(&content[0], Inline::Text(_, style) if style.screen.is_some() && !style.code));
    let remote = rich::remote_content(content);
    assert!(
        matches!(&remote[0], Inline::Text(text, style) if text == "core:t7" && style.screen.is_none() && style.link.is_none())
    );
    assert!(
        matches!(remote.last(), Some(Inline::Text(text, style)) if text == "Review" && style.screen.is_some() && style.link.as_deref() == Some("sheprd://chat/core:t8?on=studio"))
    );
}
