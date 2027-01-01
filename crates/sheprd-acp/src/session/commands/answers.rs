//! Answers to what the agent asked.

use super::*;

impl<R: FnMut(Update)> Session<R> {
    pub(super) fn answer(
        &mut self,
        permission: PermissionId,
        option: &str,
    ) -> Result<(), Rejection> {
        if let Some(answered) = self.answer_failover(permission, option) {
            return answered;
        }
        if let Some(answered) = self.answer_guest(permission, option) {
            return answered;
        }
        let asked = self
            .asked
            .get(&permission)
            .ok_or(Rejection::UnknownPermission)?;
        if !asked.options.iter().any(|known| known == option) {
            return Err(Rejection::UnknownOption);
        }
        self.resolve(permission, Some(option));
        self.person_answered();
        Ok(())
    }

    pub(super) fn answer_question(
        &mut self,
        permission: PermissionId,
        answers: Vec<String>,
    ) -> Result<(), Rejection> {
        if !self.asked.contains_key(&permission) {
            return Err(Rejection::UnknownPermission);
        }
        self.transcript
            .permissions
            .iter()
            .find(|asked| asked.id == permission)
            .and_then(|asked| asked.question.as_ref())
            .ok_or(Rejection::UnknownOption)?
            .check(&answers)?;
        self.resolve_answers(permission, answers);
        self.person_answered();
        Ok(())
    }

    /// The person waits for the running turn now, whoever started it.
    fn person_answered(&mut self) {
        if let Some(turn) = self.transcript.turn.filter(|turn| !turn.answered) {
            self.emit(Change::Turn {
                turn: Some(Turn {
                    answered: true,
                    ..turn
                }),
            });
        }
    }

    pub(super) fn answer_with_file(
        &mut self,
        permission: PermissionId,
        token: CommandId,
        text: &str,
        attachment: &Attachment,
    ) -> Result<(), Rejection> {
        let question = self
            .transcript
            .permissions
            .iter()
            .find(|p| p.id == permission)
            .and_then(|p| p.question.as_ref())
            .filter(|q| q.file_token == Some(token))
            .ok_or(Rejection::UnknownPermission)?;
        if question.options.iter().any(|o| o.label == text.trim()) {
            return Err(Rejection::InvalidAnswer);
        }
        if !crate::files::readable(attachment) {
            return Err(Rejection::UnknownFile);
        }
        let answer = format!("{}\nAttached file: {}", text.trim(), attachment.path);
        self.answer_question(permission, vec![answer.trim().to_owned()])
    }
}
