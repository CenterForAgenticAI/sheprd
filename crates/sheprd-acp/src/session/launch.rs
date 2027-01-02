//! Start a fresh chat with the draft and context from a continuation.

use sheprd_chat_protocol::{Change, Draft, EditorId, NoticeLevel, thread::continuation::Launch};

use super::{Session, Update};

impl<R: FnMut(Update)> Session<R> {
    pub(crate) fn continue_from(&mut self, launch: Launch) {
        if let Some(thread) = &mut self.transcript.thread {
            thread.parent = launch.parent;
        }
        if let Some(text) = launch.draft {
            let editor = EditorId::random();
            self.thread.launch_editor = Some(editor);
            self.emit(Change::Draft {
                draft: Draft { text, editor },
            });
        }
        if launch.quote.is_empty() {
            self.notice(
                NoticeLevel::Info,
                "No earlier messages. Edit your draft and send when ready.".into(),
            );
            return;
        }
        if launch.fork.is_some() {
            self.notice(
                NoticeLevel::Info,
                format!(
                    "Codex fork requested · Visible excerpt only · No prompt sent\n{}",
                    launch.quote
                ),
            );
            return;
        }
        self.notice(
            NoticeLevel::Info,
            format!(
                "Quoted context for your first message · No prompt sent\n{}",
                launch.quote
            ),
        );
        self.thread.restore_handoff(launch.quote);
    }
}
