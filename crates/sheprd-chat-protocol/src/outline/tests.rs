use super::*;

fn user(id: u64, text: &str) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::User {
            files: 0,
            guest: None,
            note: None,
            text: text.into(),
        },
    }
}

fn agent(id: u64, text: &str) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Agent { text: text.into() },
    }
}

#[test]
fn each_prompt_keeps_one_bounded_line_and_the_start_of_its_reply() {
    let long = "word ".repeat(400);
    let turns = turns(&[
        agent(1, "Hello."),
        user(2, "first\n\tsecond\u{7} line"),
        agent(3, "The\nreply."),
        agent(4, "More."),
        user(5, &long),
    ]);
    assert_eq!(turns.len(), 2);
    assert_eq!(turns[0].id, EntryId(2));
    assert_eq!(turns[0].label, "first second line");
    assert_eq!(turns[0].summary, "The reply.");
    assert!(turns[1].label.chars().count() <= LABEL);
    assert!(turns[1].label.ends_with("word…"), "{}", turns[1].label);
    assert_eq!(turns[1].summary, "");
}

#[test]
fn a_line_says_when_it_leaves_text_out() {
    assert_eq!(line("12345\n", 5), "12345");
    assert_eq!(line("123456", 5), "1234…");
    assert_eq!(line("123 456", 5), "123…");
    // Past what is read, though what is left of it is short.
    let sparse = format!("a{}b", " ".repeat(READ));
    assert_eq!(line(&sparse, 5), "a…");
    // Whitespace at the end leaves nothing out, as far as it is read.
    assert_eq!(line(&format!("a{}", "\n".repeat(READ)), 5), "a");
    assert_eq!(line(&format!("a{}", "\n".repeat(3 * READ)), 5), "a…");
}

#[test]
fn the_oldest_summaries_go_first_past_the_budget() {
    let mut turns = turns(&[
        user(1, "a"),
        agent(2, "12345"),
        user(3, "b"),
        agent(4, "12345"),
    ]);
    bound_summaries(&mut turns, 7);
    assert_eq!(turns[0].summary, "");
    assert_eq!(turns[0].label, "a");
    assert_eq!(turns[1].summary, "12345");
}

#[test]
fn personal_prompts_are_identified_before_truncation() {
    let update = format!(
        "{}\n\nacme/app#7 (https://github.com/acme/app/pull/7):\n- A check passed.",
        Automatic::PullRequests.header()
    );
    let mut rows = turns(&[
        user(1, &update),
        user(2, &format!("{update}\nMy own question")),
        user(3, Relayed::Creator.header()),
    ]);
    assert!(!rows[0].is_personal());
    assert!(rows[1].is_personal());
    assert!(!rows[2].is_personal());
    for row in &mut rows {
        row.personal = None;
        // As an older program cut it.
        row.label.truncate(OLD_LABEL);
        assert!(!row.is_personal());
    }
}
