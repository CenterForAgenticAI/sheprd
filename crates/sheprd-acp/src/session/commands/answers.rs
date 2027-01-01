//! The person's answers to what the agent asked.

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
}
