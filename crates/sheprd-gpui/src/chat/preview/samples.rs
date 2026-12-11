//! The made-up transcript entries the chat preview shows: finished
//! exchanges, and a turn of tool calls with their output.

use sheprd_chat_protocol::{Entry, EntryId, EntryKind};

/// Two finished exchanges before [`tool_entries`], for how a layout sets
/// what is no longer current.
pub(super) fn earlier_turns() -> Vec<Entry> {
    let user = |id, text: &str| Entry {
        id: EntryId(id),
        kind: EntryKind::User {
            guest: None,
            text: text.into(),
            files: 0,
            note: None,
        },
    };
    let agent = |id, text: &str| Entry {
        id: EntryId(id),
        kind: EntryKind::Agent { text: text.into() },
    };
    vec![
        user(
            1,
            "I can't drag and drop a screenshot on this field in agent mode, is it supposed to work?", // i18n: data
        ),
        agent(
            2,
            "Yes, it is supposed to work. The chat view is drawn over the terminal and blocks the mouse, so the terminal's drop handler never ran. The chat now takes the drop itself.", // i18n: data
        ),
        user(3, "Copy the screenshot and paste it does not work either."), // i18n: data
        agent(
            4,
            "The composer's paste only read text. A copied screenshot is now saved to a private file and attached, and copied Finder files attach instead of pasting their names.", // i18n: data
        ),
    ]
}

/// A turn that runs commands, reads and edits files, and fails a test
/// before it answers, for the way tool calls and their output read.
pub(super) fn tool_entries() -> Vec<Entry> {
    use sheprd_chat_protocol::{Tool, ToolContent, ToolKind, ToolStatus};
    let tool = |id, kind, status, title: &str, locations: &[&str], content| Entry {
        id: EntryId(id),
        kind: EntryKind::Tool(Tool {
            call_id: format!("call-{id}"),
            content,
            kind,
            locations: locations.iter().map(|path| (*path).to_owned()).collect(),
            parent: None,
            started_ms: None,
            status,
            title: title.into(),
        }),
    };
    let text = |text: &str| vec![ToolContent::Text { text: text.into() }];
    vec![
        Entry {
            id: EntryId(1),
            kind: EntryKind::User { guest: None,
                text: "Why does the send button stay pink when the box is empty?".into(), // i18n: data
                files: 0,
                note: None,
            },
        },
        Entry {
            id: EntryId(2),
            kind: EntryKind::Agent {
                text: "I'll check the composer's button state and run its tests.".into(), // i18n: data
            },
        },
        tool(
            3,
            ToolKind::Execute,
            ToolStatus::Completed,
            "`cargo test -p sheprd-gpui --bins chat::tests::stop`", // i18n: data
            &[],
            text("running 3 tests\ntest chat::tests::stop::the_send_button_stops_a_running_turn ... ok\ntest chat::tests::stop::a_written_prompt_turns_stop_back_into_send ... ok\ntest chat::tests::stop::send_stays_off_until_something_is_written ... FAILED\n\nfailures:\n    send button was Send, expected Off\n\ntest result: FAILED. 2 passed; 1 failed"), // i18n: data
        ),
        tool(
            4,
            ToolKind::Read,
            ToolStatus::Completed,
            "Read crates/sheprd-gpui/src/chat/view/composer.rs", // i18n: data
            &["crates/sheprd-gpui/src/chat/view/composer.rs:191"],
            text("let send = match chat.send {\n    SendButton::Stop => round(\"chat-stop\"),\n    SendButton::Send | SendButton::Off => round(\"chat-send\"),\n};"), // i18n: data
        ),
        tool(
            5,
            ToolKind::Edit,
            ToolStatus::Completed,
            "Edit crates/sheprd-gpui/src/chat/chats.rs", // i18n: data
            &["crates/sheprd-gpui/src/chat/chats.rs:172"],
            vec![ToolContent::Diff {
                new: "let drafted = !text.trim().is_empty();".into(), // i18n: data
                old: Some("let drafted = true;".into()), // i18n: data
                path: "crates/sheprd-gpui/src/chat/chats.rs".into(),
            }],
        ),
        tool(
            6,
            ToolKind::Execute,
            ToolStatus::Failed,
            "`just lint-linux`", // i18n: data
            &[],
            text("error: Docker is not running"), // i18n: data
        ),
        Entry {
            id: EntryId(7),
            kind: EntryKind::Agent {
                text: "Found it: the button counted the box as **written** even when it was empty, so `Send` stayed on. It now checks the text, and the stop test passes.\n\nThe Linux lint did not run because Docker is stopped; start it and run `just lint-linux` again.".into(), // i18n: data
            },
        },
    ]
}
