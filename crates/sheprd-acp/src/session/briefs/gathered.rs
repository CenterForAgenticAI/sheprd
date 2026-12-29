//! What the queued prompts that wake a chat were gathered from, so news
//! about work the person stopped can be taken back out of them.

use sheprd_chat_protocol::{Agent, CommandId};

use super::super::{Session, Update};
use crate::{briefs::checksum, watch};

/// One report or update in the queued prompt `row`.
#[derive(Debug)]
pub(super) struct Part {
    pub row: CommandId,
    pub header: String,
    pub words: String,
    pub from: Option<Agent>,
}

/// The prompt `parts` make: the first one's header, then the words of each.
fn prompt(parts: &[&Part]) -> String {
    let mut text = String::new();
    if let Some(first) = parts.first() {
        text.push_str(&first.header);
    }
    for part in parts {
        text.push_str("\n\n");
        text.push_str(&part.words);
    }
    text
}

impl<R: FnMut(Update)> Session<R> {
    /// Remembers `part`, and forgets those whose prompt was sent or dropped.
    pub(super) fn gathered(&mut self, part: Part) {
        self.briefs.gathered.push(part);
        self.forget_sent();
    }

    fn forget_sent(&mut self) {
        let queued = &self.transcript.queued;
        self.briefs
            .gathered
            .retain(|part| queued.iter().any(|row| row.id == part.row));
    }

    /// Takes the news of watched pull requests out of the queue, and leaves
    /// what else a prompt gathered. One the person edited is theirs, and one
    /// steered is already with the agent: both stay.
    pub(in crate::session) fn withdraw_updates(&mut self) {
        let mut queued = self.transcript.queued.clone();
        let mut touched = Vec::new();
        let mut rewritten = Vec::new();
        queued.retain_mut(|row| {
            let parts = self.briefs.gathered.iter();
            let parts: Vec<_> = parts.filter(|part| part.row == row.id).collect();
            if row.steered || self.steering.contains_key(&row.id) || prompt(&parts) != row.text {
                return true;
            }
            let of_others = |part: &&Part| part.header != watch::HEADER;
            let left: Vec<_> = parts.iter().copied().filter(of_others).collect();
            if left.len() == parts.len() {
                return true;
            }
            touched.push((row.id, checksum(&row.text)));
            let Some(last) = left.last() else {
                return false;
            };
            row.text = prompt(&left);
            // An edit of the older text must not bring the news back.
            row.edit_token = Some(CommandId::random());
            rewritten.push((row.text.clone(), last.from));
            true
        });
        if touched.is_empty() || self.publish_queue(queued, CommandId::random()).is_err() {
            return;
        }
        for (id, before) in touched {
            self.briefs
                .gathered
                .retain(|part| part.row != id || part.header != watch::HEADER);
            self.briefs.known.retain(|known| known.sum != before);
            self.briefs.unsaved.retain(|sum| *sum != before);
        }
        for (text, from) in rewritten {
            self.know_report(&text, from);
        }
        self.forget_sent();
    }
}
