//! Taking a message from the chat that started this one, after its brief:
//! `sheprd chat message`. It goes in as a prompt marked as another agent's,
//! into the running turn when the agent takes prompts there, and that chat
//! hears how it went as it did for the brief.

use sheprd_chat_protocol::{CommandId, Rejection, Status, WorkerMessage, brief::label};

use super::{super::Session, super::Update, workers::Reporter};

impl<R: FnMut(Update)> Session<R> {
    /// Takes `message` as this chat's next prompt. One the person stopped,
    /// that ended, or that was filed away as settled takes none.
    pub(in crate::session) fn hear_creator(
        &mut self,
        id: CommandId,
        message: &WorkerMessage,
    ) -> Result<(), Rejection> {
        if !self.started_by(message) {
            return Err(Rejection::NotCreator);
        }
        let words = message.text.trim();
        if words.is_empty() {
            return Err(Rejection::EmptyPrompt);
        }
        if matches!(
            self.transcript.status,
            Status::Failed { .. } | Status::Exited { .. }
        ) || self.transcript.inbox.is_some_and(|inbox| inbox.settled)
        {
            return Err(Rejection::NotReady);
        }
        if self.stopped_by_person() {
            return Err(Rejection::StoppedByPerson);
        }
        let text = format!("{}\n\n{words}", WorkerMessage::HEADER);

        // Known before it is sent, which marks it as it shows.
        let sum = self.know_report(&text, message.agent);
        if let Err(rejection) = self.prompt(id, text, Vec::new(), None) {
            self.briefs.known.retain(|known| known.sum != sum);
            self.briefs.unsaved.retain(|unsaved| *unsaved != sum);
            return Err(rejection);
        }
        self.answer_creator(message);
        // One that cannot go into the turn stays queued behind it: another
        // agent's words never stop what the person may be waiting for.
        if self.steers_now()
            && !self.waits_for_plan()
            && !self.transcript.is_blocked()
            && self.transcript.queued.iter().any(|row| row.id == id)
        {
            let _ = self.send_now(CommandId::random(), id);
        }
        Ok(())
    }

    /// Whether the sender is the chat that started this one, by the endpoint
    /// it had then or the thread it still holds.
    fn started_by(&self, message: &WorkerMessage) -> bool {
        if self.transcript.creator.as_deref() == Some(message.from.chat_target().as_str()) {
            return true;
        }
        let creator = self.transcript.creator_thread.as_ref();
        creator.is_some_and(|creator| message.thread == Some(creator.id))
    }

    /// Has the sender hear how it went, under the name it knows this chat by.
    fn answer_creator(&mut self, message: &WorkerMessage) {
        if let Some(link) = &self.briefs.link {
            link.address(message.from.clone());
        }
        if let Some(reporter) = &mut self.briefs.reporter {
            return reporter.address(message.from.clone());
        }
        let task = self.briefs.task.clone();
        let task = task.unwrap_or_else(|| label(&message.text));
        self.briefs.reporter = Some(Reporter::new(message.from.clone(), task));
    }
}
