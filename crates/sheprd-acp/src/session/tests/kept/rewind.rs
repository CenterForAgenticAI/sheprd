use super::*;
use sheprd_chat_protocol::{
    Attachment, DeliveryTarget, Device, EditorId, Via, thread::continuation::Launch,
};

fn launch(dir: &std::path::Path) -> Harness {
    let mut h = kept(dir, ThreadId::random(), None);
    h.session.continue_from(Launch {
        fork: None,
        parent: None,
        agent: Agent::Claude,
        cwd: work(),
        quote: String::new(),
        draft: Some("original".into()),
    });
    h
}

#[test]
fn accepted_terminal_and_immediate_phone_edits_retire_only_the_launch_draft() {
    let dir = tempfile::tempdir().unwrap();
    for phone in [false, true] {
        for replace in [false, true] {
            for words in ["", "original", "edited"] {
                let mut h = launch(dir.path());
                let editor = EditorId::random();
                if replace {
                    h.command(
                        1,
                        Command::SetDraft {
                            editor,
                            text: "newer".into(),
                        },
                    );
                }
                let command = if phone {
                    let t = h.transcript();
                    Command::DeliverPrompt {
                        target: Box::new(DeliveryTarget {
                            epoch: h.session.cursor().epoch,
                            agent: t.agent.clone(),
                            model: t
                                .current_choice(sheprd_chat_protocol::OptionCategory::Model)
                                .map(str::to_owned),
                            auto_accept: t.auto_accept,
                            seq: None,
                        }),
                        draft_editor: Some(EditorId::random()),
                        text: words.into(),
                        attachments: vec![],
                        origin: Origin::new(Device::PhoneApp, Via::Lan),
                    }
                } else {
                    Command::Prompt {
                        text: words.into(),
                        attachments: vec![],
                        origin: Some(Origin::new(Device::Terminal, Via::Local)),
                    }
                };
                h.command(2, command);
                let expected = if replace {
                    "newer"
                } else if words.is_empty() {
                    "original"
                } else {
                    ""
                };
                assert_eq!(h.transcript().draft.as_ref().unwrap().text, expected);
                assert_eq!(h.transcript().turn.is_some(), !words.is_empty());
            }
        }
    }
}

#[test]
fn rewind_keeps_typed_text_even_when_attachment_labels_overflow() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("private.txt");
    std::fs::write(&file, "private").unwrap();
    let mut h = launch(dir.path());
    let text = "x".repeat(sheprd_chat_protocol::MAX_PROMPT_SIZE);
    h.command(
        1,
        Command::Prompt {
            origin: None,
            text: text.clone(),
            attachments: vec![Attachment {
                path: file.to_str().unwrap().into(),
            }],
        },
    );
    let user = h
        .transcript()
        .entries
        .iter()
        .find(|e| matches!(e.kind, EntryKind::User { .. }))
        .unwrap();
    assert_eq!(user.kind.editable_prompt(), Some(text.as_str()));
}

#[test]
fn terminal_discard_only_clears_the_untouched_launch_draft() {
    let dir = tempfile::tempdir().unwrap();
    for replaced in [false, true] {
        let mut h = launch(dir.path());
        let editor = h.transcript().draft.as_ref().unwrap().editor;
        h.command(
            2,
            Command::DiscardLaunchDraft {
                editor: EditorId::random(),
            },
        );
        assert_eq!(h.transcript().draft.as_ref().unwrap().text, "original");
        if replaced {
            h.command(
                1,
                Command::SetDraft {
                    editor,
                    text: "newer".into(),
                },
            );
        }
        h.command(2, Command::DiscardLaunchDraft { editor });
        let expected = if replaced { "newer" } else { "" };
        assert_eq!(h.transcript().draft.as_ref().unwrap().text, expected);
    }
}
