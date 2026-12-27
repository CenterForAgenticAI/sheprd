//! What a card says of the chat over its agent: the chat that started it,
//! what its checks prove, and whether its pull request is already merged.
// i18n: migrated

use super::super::{Row, State};
use crate::{SheprdWindow, chat::view::team::proof_line, devices_overview::Look, i18n::fl};
use gpui::{prelude::*, *};

impl SheprdWindow {
    /// The chat that started `row`'s, by name.
    pub(super) fn overview_card_parent(&self, look: &Look, row: &Row, cx: &App) -> Option<Div> {
        let parent = self.chats.creator_of(self.overview_chat(row)?)?;
        let name = self.creator_title(parent, cx)?;
        Some(
            div()
                .min_w_0()
                .truncate()
                .text_color(rgb(look.theme.muted))
                .child(fl!("chat-board-from", chat = name)),
        )
    }

    /// What its checks prove, once the agent has stopped: until then it is
    /// still changing what they would prove.
    pub(super) fn overview_card_proof(&self, look: &Look, row: &Row) -> Option<Div> {
        if row.state != State::Done {
            return None;
        }
        proof_line(&self.overview_chat(row)?.proof(), look.theme)
    }

    /// Whether `row`'s agent stopped with its pull request merged.
    pub(in crate::overview) fn overview_merged(&self, row: &Row) -> bool {
        if !matches!(row.state, State::Done | State::Idle) {
            return false;
        }
        let Some(chat) = self.overview_chat(row) else {
            return false;
        };
        let transcript = chat.session.transcript();
        self.chat_own_pull_request(chat)
            .or_else(|| crate::chat::team::worked_on(transcript).cloned())
            .is_some_and(|pull| self.chat_pull_merged(chat, &pull))
    }
}
