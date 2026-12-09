use super::*;
use crate::text_shortcuts::Store;
use sheprd_remote_control::control::shortcuts::{TextShortcut, TextShortcuts};

#[gpui::test]
fn shortcuts_need_a_window(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        assert_eq!(
            code(&serve(call(ChatOp::Shortcuts), cx)),
            Some(ErrorCode::NoWindow)
        );
    });
}

#[gpui::test]
fn shortcuts_list_in_order_with_their_labels(cx: &mut gpui::TestAppContext) {
    let (_view, cx) = cx.add_window_view(fixture_window);
    cx.cx.update(|cx| {
        Store::hold(
            cx,
            TextShortcuts::new(
                [
                    TextShortcut {
                        id: "a".into(),
                        title: "Carry on".into(),
                        text: "Please continue".into(),
                        uses: 2,
                        pinned: true,
                    },
                    TextShortcut {
                        id: "b".into(),
                        title: String::new(),
                        text: "Review the diff\nthen stop".into(),
                        uses: 0,
                        pinned: false,
                    },
                ],
                42,
            ),
        );
        let Response::Chat {
            reply:
                Reply::Shortcuts {
                    shortcuts,
                    sort,
                    updated_ms,
                    complete,
                },
        } = serve(call(ChatOp::Shortcuts), cx)
        else {
            panic!("not a list of shortcuts");
        };
        assert_eq!(
            sort,
            sheprd_remote_control::control::shortcuts::ShortcutSort::MostUsed
        );
        assert_eq!(updated_ms, 42);
        assert!(complete);
        let labels: Vec<_> = shortcuts.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels, ["Carry on", "Review the diff"]);
        assert_eq!(shortcuts[0].uses, 2);
        assert!(shortcuts[0].pinned);
        assert_eq!(shortcuts[1].text, "Review the diff\nthen stop");
        assert_eq!(shortcuts[1].uses, 0);
        assert!(!shortcuts[1].pinned);
    });
}

#[gpui::test]
fn shortcuts_leave_out_the_reserved_issue_prompt(cx: &mut gpui::TestAppContext) {
    use sheprd_remote_control::control::shortcuts::ISSUE_PROMPT_ID;
    let (_view, cx) = cx.add_window_view(fixture_window);
    cx.cx.update(|cx| {
        let shortcut = |id: &str, title: &str| TextShortcut {
            id: id.into(),
            title: title.into(),
            text: "Work on #{number}".into(),
            uses: 0,
            pinned: false,
        };
        Store::hold(
            cx,
            TextShortcuts::new(
                [
                    shortcut(ISSUE_PROMPT_ID, "Issue worktree prompt"),
                    shortcut("a", "Carry on"),
                ],
                1,
            ),
        );
        let Response::Chat {
            reply: Reply::Shortcuts { shortcuts, .. },
        } = serve(call(ChatOp::Shortcuts), cx)
        else {
            panic!("not a list of shortcuts");
        };
        let ids: Vec<_> = shortcuts.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["a"]);
    });
}
