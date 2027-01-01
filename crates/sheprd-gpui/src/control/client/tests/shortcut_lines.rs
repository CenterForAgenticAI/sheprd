use super::*;
use crate::control::protocol::chat::ShortcutInfo;

#[test]
fn shortcuts_read_as_labels_with_their_text_beneath() {
    let shortcuts = [
        ShortcutInfo {
            id: "a".into(),
            label: "Carry on".into(),
            title: "Carry on".into(),
            text: "Please continue".into(),
            uses: 0,
            pinned: false,
        },
        ShortcutInfo {
            id: "b".into(),
            label: "Review the diff".into(),
            title: String::new(),
            text: "Review the diff\nthen stop".into(),
            uses: 0,
            pinned: false,
        },
    ];
    assert_eq!(
        chat::describe_shortcuts(&shortcuts, true),
        "Carry on\n    Please continue\nReview the diff\n    Review the diff\n    then stop"
    );
    assert!(chat::describe_shortcuts(&shortcuts, false).ends_with("one answer holds)"));
}

#[test]
fn a_resumable_session_reads_as_one_line() {
    use crate::control::protocol::chat::ResumableInfo;
    let now = 1_794_916_800;
    let mut row = ResumableInfo {
        session_id: "abc-1".into(),
        agent: "claude".into(),
        cwd: "/code/app".into(),
        branch: Some("main".into()),
        title: Some("Fix the\nlogin page".into()),
        messages: 12,
        updated_ms: Some((now - 2 * 3600) * 1000),
        open_in: None,
        closed_ms: None,
    };
    let line = chat::describe_resumable(&row, now);
    assert!(
        line.starts_with("abc-1  claude  main  12 messages  2 h ago  Fix the"),
        "{line}"
    );
    assert!(!line.contains('\n'), "{line}");
    row.closed_ms = Some((now - 3600) * 1000);
    assert!(chat::describe_resumable(&row, now).contains("closed 1 h ago"));
    row.closed_ms = None;
    row.open_in = Some("w1:p2".into());
    row.branch = None;
    row.title = None;
    row.updated_ms = None;
    assert_eq!(
        chat::describe_resumable(&row, now),
        "abc-1  claude  12 messages  (open in w1:p2)"
    );
}
