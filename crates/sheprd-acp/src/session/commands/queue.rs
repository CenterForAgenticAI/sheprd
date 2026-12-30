//! Changes to prompts still waiting behind a turn.

use super::*;

impl<R: FnMut(Update)> Session<R> {
    // Validate and publish in one session event. Never dequeue or start a
    // new turn, even if the original ran while the editor was open.
    pub(super) fn edit_queued(
        &mut self,
        receipt: CommandId,
        id: CommandId,
        token: CommandId,
        text: String,
        keep: &[usize],
        added: Vec<Attachment>,
    ) -> Result<(), Rejection> {
        let mut queued = self.transcript.queued.clone();
        let total: usize = queued.iter().map(|q| q.text.len()).sum();
        let row = queued
            .iter_mut()
            .find(|q| q.id == id && q.edit_token == Some(token) && !q.steered && q.guest.is_none())
            .ok_or(Rejection::UnknownQueued)?;
        if text.trim_start().starts_with('/') {
            return Err(Rejection::Unsupported);
        }
        if text.trim().is_empty() && keep.is_empty() && added.is_empty() {
            return Err(Rejection::EmptyPrompt);
        }
        if text.len() > MAX_PROMPT_SIZE {
            return Err(Rejection::PromptTooLong);
        }
        if total - row.text.len() + text.len() > MAX_QUEUED_TEXT {
            return Err(Rejection::QueueFull);
        }
        if keep.len() + added.len() > MAX_ATTACHMENTS {
            return Err(Rejection::TooManyAttachments);
        }
        if !keep.windows(2).all(|w| w[0] < w[1]) {
            return Err(Rejection::UnknownFile);
        }
        let mut files = keep
            .iter()
            .map(|&index| {
                row.attachments
                    .get(index)
                    .cloned()
                    .ok_or(Rejection::UnknownFile)
            })
            .collect::<Result<Vec<_>, _>>()?;
        files.extend(added);
        if !files.iter().all(crate::files::readable) {
            return Err(Rejection::UnknownFile);
        }
        row.attachments = files;
        row.text = text;
        row.edit_token = Some(CommandId::random());
        // The person's words now, not the automation's that queued it.
        self.queued_origins
            .retain(|queued, origin| *queued != id || !origin.automated);
        self.publish_queue(queued, receipt)?;
        self.briefs.edited_prompt(id);
        Ok(())
    }

    pub(super) fn unqueue(&mut self, receipt: CommandId, id: CommandId) -> Result<(), Rejection> {
        let mut queued = self.transcript.queued.clone();
        // A steered prompt is already with the agent.
        let index = queued
            .iter()
            .position(|queued| queued.id == id && !queued.steered)
            .ok_or(Rejection::UnknownQueued)?;
        queued.remove(index);
        self.publish_queue(queued, receipt)
    }
}
