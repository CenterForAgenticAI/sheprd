//! When the chat's last message was posted, under it: a turn that ended, and
//! an update Sheprd sent, say so themselves, while anything else at the end
//! of the conversation would leave its age to guess.

use super::layout::{Side, layout_for, sender_of, side};
use crate::SheprdWindow;
use gpui::{prelude::*, *};
use sheprd_chat_protocol::EntryKind;

impl SheprdWindow {
    /// The time under row `index`, when it is the last and does not already
    /// tell its own.
    pub(super) fn render_chat_latest_time(&self, pane_id: &str, index: usize) -> Option<Div> {
        let chat = self.chats.pane(pane_id)?;
        let entries = &chat.session.transcript().entries;
        let entry = entries.get(index).filter(|_| index + 1 == entries.len())?;
        let layout = layout_for(self.config.chat.layout);
        let told = match &entry.kind {
            EntryKind::Turn(summary) => summary.ended_ms.is_some() && !chat.updates.quiet(entry.id),
            _ => {
                chat.updates
                    .line(entry.id)
                    .is_some_and(|line| line.time().is_some())
                    || (layout.dates_prompts()
                        && crate::chat::text::prompt_time(
                            chat.session.transcript(),
                            index,
                            &chat.session.seen,
                        )
                        .is_some())
            }
        };
        if told {
            return None;
        }
        let at = chat.session.latest_ms()?;
        let time = crate::chat::text::clock(at)?;
        let age = self.chats.age_clock.label(Some(at), crate::chat::now_ms());
        let right = layout.prompts_right()
            && side(&entry.kind) == Some(Side::User)
            && sender_of(&entry.kind).is_none();
        Some(
            self.chat_column(
                div()
                    .debug_selector(|| "chat-latest-time".into())
                    .px(px(layout.inset(&self.chat_look())))
                    .pt(px(2.))
                    .pb(px(4.))
                    .flex()
                    .when(right, |row| row.justify_end())
                    .gap(px(4.))
                    .text_size(self.chat_small_text())
                    .text_color(rgb(self.theme.subtext()))
                    .child(time)
                    .when_some(age, |row, age| row.child("\u{b7}").child(age)),
            ),
        )
    }
}
