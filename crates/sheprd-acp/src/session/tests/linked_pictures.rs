use super::*;
use sheprd_chat_protocol::ToolContent;

pub(super) const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

fn kinds(harness: &Harness) -> Vec<&'static str> {
    harness
        .transcript()
        .entries
        .iter()
        .map(|entry| match &entry.kind {
            EntryKind::User { .. } => "user",
            EntryKind::Agent { .. } => "agent",
            EntryKind::Image { .. } => "image",
            EntryKind::Tool(_) => "tool",
            EntryKind::Turn(_) => "turn",
            _ => "other",
        })
        .collect()
}

#[test]
fn a_message_s_linked_pictures_follow_it_once_it_closes() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("chart.png"), PNG).unwrap();
    let mut harness = ready();
    harness.session.config.cwd = dir.path().to_owned();
    let id = prompt(&mut harness, 0, "draw it");
    harness.agent_says("Here it is: ![Sales by month](chart.png \"Q3 dips\")");
    harness.agent_says(" and ![gone](missing.png)");
    assert_eq!(kinds(&harness), ["user", "agent"], "still streaming");
    harness.update(json!({"sessionUpdate": "tool_call", "toolCallId": "t",
        "title": "ls", "kind": "execute", "status": "pending"}));
    assert_eq!(kinds(&harness), ["user", "agent", "image", "tool"]);
    assert!(harness.transcript().entries.iter().any(|entry| matches!(
        &entry.kind,
        EntryKind::Image { caption: Some(caption), .. } if caption == "Sales by month\nQ3 dips"
    )));
    harness.respond(id, json!({"stopReason": "end_turn"}));
    assert_eq!(kinds(&harness), ["user", "agent", "image", "tool", "turn"]);
}

#[test]
fn a_finished_tool_call_shows_the_picture_it_wrote() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("plot.png"), PNG).unwrap();
    let mut harness = ready();
    harness.session.config.cwd = dir.path().to_owned();
    let _id = prompt(&mut harness, 0, "plot");
    harness.update(json!({"sessionUpdate": "tool_call", "toolCallId": "w",
        "title": "Write plot.png", "kind": "edit", "status": "in_progress",
        "locations": [{"path": dir.path().join("plot.png")}]}));
    let images = |harness: &Harness| {
        harness
            .transcript()
            .entries
            .iter()
            .filter_map(|entry| match &entry.kind {
                EntryKind::Tool(tool) => Some(
                    tool.content
                        .iter()
                        .filter(|content| matches!(content, ToolContent::Image { .. }))
                        .count(),
                ),
                _ => None,
            })
            .sum::<usize>()
    };
    assert_eq!(images(&harness), 0, "not finished");
    harness.update(
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "w",
        "status": "completed"}),
    );
    assert_eq!(images(&harness), 1);
    harness.update(
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "w",
        "status": "completed"}),
    );
    assert_eq!(images(&harness), 1, "read once");
}

#[test]
fn a_message_nobody_prompted_shows_its_pictures_once_quiet() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.png"), PNG).unwrap();
    let mut harness = ready();
    harness.session.config.cwd = dir.path().to_owned();
    let id = prompt(&mut harness, 0, "build it");
    harness.respond(id, json!({"stopReason": "end_turn"}));
    let quiet = pictures::QUIET;

    // A background task woke the agent: no turn entry follows its message.
    harness.agent_says("Drawing");
    harness.session.tick(std::time::Instant::now() + quiet);
    harness.agent_says(" done: ![A](a.png)");
    harness.session.tick(std::time::Instant::now());
    assert_eq!(
        kinds(&harness),
        ["user", "turn", "agent"],
        "still streaming"
    );
    assert!(harness.session.next_tick().is_some());

    harness.session.tick(std::time::Instant::now() + quiet);
    assert_eq!(kinds(&harness), ["user", "turn", "agent", "image"]);

    // Neither a later tick nor the next prompt shows it again.
    harness.session.tick(std::time::Instant::now() + quiet * 2);
    prompt(&mut harness, 1, "thanks");
    assert_eq!(kinds(&harness), ["user", "turn", "agent", "image", "user"]);
}

#[test]
fn a_quiet_message_in_a_turn_stays_open() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.png"), PNG).unwrap();
    let mut harness = ready();
    harness.session.config.cwd = dir.path().to_owned();
    let id = prompt(&mut harness, 0, "draw it");
    harness.agent_says("See ![A](a.png)");
    harness
        .session
        .tick(std::time::Instant::now() + pictures::QUIET);
    harness.agent_says(" and more");
    assert_eq!(kinds(&harness), ["user", "agent"]);
    harness.respond(id, json!({"stopReason": "end_turn"}));
    assert_eq!(kinds(&harness), ["user", "agent", "image", "turn"]);
}

/// Every entry since the prompt: an agent's text, or a picture's caption.
fn shown(harness: &Harness) -> Vec<String> {
    harness
        .transcript()
        .entries
        .iter()
        .filter_map(|entry| match &entry.kind {
            EntryKind::Agent { text } => Some(text.trim().to_owned()),
            EntryKind::Image { caption, .. } => {
                Some(format!("<{}>", caption.as_deref().unwrap_or_default()))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_picture_shows_at_its_line_while_the_agent_still_writes() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["a.png", "b.png"] {
        std::fs::write(dir.path().join(name), PNG).unwrap();
    }
    let mut harness = ready();
    harness.session.config.cwd = dir.path().to_owned();
    let id = prompt(&mut harness, 0, "draw two");
    harness.agent_says("Two:\n\n![A](a.p");
    assert_eq!(shown(&harness), ["Two:"], "half a line is not shown raw");
    harness.agent_says("ng)\n");
    assert_eq!(shown(&harness), ["Two:", "<A>"], "the turn still runs");
    harness.agent_says("\n![B](b.png)\n\nI'd pick B");
    harness.agent_says(".\n\n![A again](a.png)\n![Gone](gone.png)");
    harness.respond(id, json!({"stopReason": "end_turn"}));
    assert_eq!(
        shown(&harness),
        [
            "Two:",
            "<A>",
            "<B>",
            "I'd pick B.\n\n![A again](a.png)\n![Gone](gone.png)"
        ]
    );
    assert_eq!(kinds(&harness).last(), Some(&"turn"));
}

#[test]
fn a_message_shows_at_most_four_pictures_however_they_are_linked() {
    let dir = tempfile::tempdir().unwrap();
    let mut text = String::new();
    for index in 0..6 {
        std::fs::write(dir.path().join(format!("{index}.png")), PNG).unwrap();
        text.push_str(&format!("![{index}]({index}.png)\n"));
    }
    let mut harness = ready();
    harness.session.config.cwd = dir.path().to_owned();
    let id = prompt(&mut harness, 0, "draw six");
    harness.agent_says(&text);
    harness.respond(id, json!({"stopReason": "end_turn"}));
    assert_eq!(
        shown(&harness),
        ["<0>", "<1>", "<2>", "<3>", "![4](4.png)\n![5](5.png)"]
    );
}

#[test]
fn a_picture_that_ends_an_unprompted_message_shows_once_quiet() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.png"), PNG).unwrap();
    let mut harness = ready();
    harness.session.config.cwd = dir.path().to_owned();
    harness.agent_says("![A](a.png)");
    assert!(shown(&harness).is_empty());
    harness
        .session
        .tick(std::time::Instant::now() + pictures::QUIET);
    assert_eq!(shown(&harness), ["<A>"]);
}

#[test]
fn a_held_line_comes_before_the_tool_call_that_follows_it() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.png"), PNG).unwrap();
    let mut harness = ready();
    harness.session.config.cwd = dir.path().to_owned();
    prompt(&mut harness, 0, "draw it");
    harness.agent_says("Here:\n![A](a.png)");
    harness.update(json!({"sessionUpdate": "tool_call", "toolCallId": "t",
        "title": "ls", "kind": "execute", "status": "pending"}));
    assert_eq!(kinds(&harness), ["user", "agent", "image", "tool"]);
}
