use super::{Attachment, Change, Rejection, Session, Update};
use sheprd_chat_protocol::{ATTACHED, Draft, EditorId};

/// Keep every byte of typed text. If the labels exceed the display budget,
/// omit them as a group so the saved file count stays exact.
pub(super) fn shown_prompt(text: &str, attachments: &[Attachment]) -> (String, usize) {
    let mut shown = text.to_owned();
    // Do not make a typed label indistinguishable from a legacy
    // multi-line filename. The attachment itself still goes to the agent.
    if !attachments.is_empty() && text.lines().any(|line| line.starts_with(ATTACHED)) {
        return (shown, 0);
    }
    for attachment in attachments {
        if !shown.is_empty() {
            shown.push('\n');
        }
        shown.push_str(ATTACHED);
        shown.extend(attachment.name().chars().filter_map(|c| match c {
            '\r' | '\n' | '\u{2028}' | '\u{2029}' => Some(' '),
            c if c.is_control() => None,
            c => Some(c),
        }));
        if shown.len() > crate::project::MAX_ENTRY_TEXT {
            shown.truncate(text.len());
            return (shown, 0);
        }
    }
    (shown, attachments.len())
}

impl<R: FnMut(Update)> Session<R> {
    pub(super) fn retire_launch_draft(&mut self) {
        if let Some(editor) = self.thread.launch_editor.take()
            && self
                .transcript
                .draft
                .as_ref()
                .is_some_and(|d| d.editor == editor)
        {
            self.emit(Change::Draft {
                draft: Draft {
                    text: String::new(),
                    editor,
                },
            });
        }
    }

    /// Keeps a composer's unsent text for every client to show.
    pub(super) fn set_draft(&mut self, text: String, editor: EditorId) -> Result<(), Rejection> {
        if !Draft::fits(&text) {
            return Err(Rejection::PromptTooLong);
        }
        // Typing announces a prompt: the agent starts while it is written.
        if !text.trim().is_empty() {
            self.wake();
        }
        self.thread.launch_editor = None;
        let draft = Draft { text, editor };
        if self.transcript.draft.as_ref() != Some(&draft) {
            self.emit(Change::Draft { draft });
        }
        Ok(())
    }
}

#[test]
fn rewind_separates_multiline_names_even_without_a_caption() {
    use sheprd_chat_protocol::thread::continuation::prompt_body;
    let files = [
        Attachment {
            path: "one\u{1b}\nprivate\u{7}".into(),
        },
        Attachment { path: "two".into() },
    ];
    for typed in ["", "typed\n", "📎 part of my prompt"] {
        let (shown, count) = shown_prompt(typed, &files);
        if typed.starts_with(ATTACHED) {
            assert_eq!(count, 0);
        } else {
            assert!(shown.ends_with("📎 one private\n📎 two"));
        }
        assert_eq!(prompt_body(&shown, count), Some(typed));
    }
}
