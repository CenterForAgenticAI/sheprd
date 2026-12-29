//! The role the person has the agent act in: kept with the transcript for
//! every client to show, told to the agent with the next prompt
//! ([`crate::context`]), and read back from those notes when a conversation
//! is continued.

use sheprd_chat_protocol::{
    Change, OptionCategory, OptionKind, OptionValue, Rejection, RoleBrief, Setting, Transcript,
};

use super::{Session, Update};

/// Recover the role from history only for chats that can take a role.
pub(super) fn seed(transcript: &mut Transcript) {
    transcript.roles = (!transcript.read_only).then(|| crate::context::roles(&transcript.entries));
}

impl<R: FnMut(Update)> Session<R> {
    pub(super) fn set_role(&mut self, role: Option<RoleBrief>) -> Result<(), Rejection> {
        if self.transcript.read_only {
            return Err(Rejection::NotReady);
        }
        if role.as_ref().is_some_and(|role| !role.is_valid()) {
            return Err(Rejection::InvalidRole);
        }
        let mut roles = self.transcript.roles.clone().unwrap_or_default();
        roles.switch(
            role.as_ref().map(|role| role.role.clone()),
            self.transcript.last_entry_id(),
        );
        self.context.act_as(role.as_ref());
        if self.transcript.roles.as_ref() != Some(&roles) {
            self.emit(Change::Roles { roles });
        }
        // The settings a role asks for are its wish, not its condition: an
        // agent that does not offer one still takes the role.
        if let Some(role) = role {
            if let Some(model) = &role.model {
                self.set_role_model(model);
            }
            self.set_role_mode(&role.modes);
        }
        Ok(())
    }

    /// A continued conversation was read back: the roles its notes tell of
    /// show again, unless the person picked one meanwhile.
    pub(super) fn restore_roles(&mut self) {
        if self.context.role_picked() || self.transcript.roles.is_none() {
            return;
        }
        let roles = crate::context::roles(&self.transcript.entries);
        if !roles.stretches.is_empty() && self.transcript.roles.as_ref() != Some(&roles) {
            self.emit(Change::Roles { roles });
        }
    }

    fn set_role_model(&mut self, wanted: &str) {
        let Some((id, choice, current)) = self.offered(OptionCategory::Model, wanted) else {
            return;
        };
        let value = OptionValue::Choice { id: choice };
        if current {
            return;
        }
        self.picks.role_model = Some(Setting {
            id: id.clone(),
            value: value.clone(),
        });
        // Refused only when the session failed, which shows by itself.
        let _ = self.set_option(id, &value);
    }

    /// Switches to the first of `wanted` the agent offers.
    fn set_role_mode(&mut self, wanted: &[String]) {
        for name in wanted {
            if let Some(modes) = &self.transcript.modes {
                let offered = modes.available.iter().find(|mode| {
                    mode.id.eq_ignore_ascii_case(name) || mode.name.eq_ignore_ascii_case(name)
                });
                if let Some(mode) = offered {
                    if mode.id != modes.current {
                        let id = mode.id.clone();
                        let _ = self.set_mode(id);
                    }
                    return;
                }
            }
            if let Some((id, choice, current)) = self.offered(OptionCategory::Mode, name) {
                if !current {
                    let _ = self.set_option(id, &OptionValue::Choice { id: choice });
                }
                return;
            }
        }
    }

    /// The setting of `category` and its choice called `wanted`, by id or
    /// name, or else the first whose name holds it, as `fable` names
    /// `Fable 5.2`; and whether it is set already.
    fn offered(&self, category: OptionCategory, wanted: &str) -> Option<(String, String, bool)> {
        let option = self.transcript.option(category)?;
        let OptionKind::Select { choices, current } = &option.kind else {
            return None;
        };
        let wanted = wanted.trim().to_lowercase();
        let choice = choices
            .iter()
            .find(|choice| {
                choice.id.to_lowercase() == wanted || choice.name.to_lowercase() == wanted
            })
            .or_else(|| {
                choices
                    .iter()
                    .filter(|_| !wanted.is_empty() && category == OptionCategory::Model)
                    .find(|choice| choice.name.to_lowercase().contains(&wanted))
            })?;
        Some((option.id.clone(), choice.id.clone(), choice.id == *current))
    }
}
