//! The role the person has the agent act in: kept with the transcript for
//! every client to show, told to the agent with the next prompt
//! ([`crate::context`]), and read back from those notes when a conversation
//! is continued.

use sheprd_chat_protocol::{
    Change, EntryId, OptionCategory, OptionKind, OptionValue, Rejection, Role, RoleBrief, Setting,
    Settings, Transcript,
};

use super::{Session, Update, known::Deferred};

/// A guest or command leaves the pending pick alone. An owner prompt
/// can explicitly carry no role, even if one is picked before delivery.
#[derive(Debug)]
pub(super) enum PromptRole {
    Skip,
    Owner(Option<Role>),
}

/// Recover the role from history only for chats that can take a role.
pub(super) fn seed(transcript: &mut Transcript, told: &mut crate::context::Told) {
    if !transcript.read_only {
        let (roles, block) = crate::context::roles(&transcript.entries, None);
        transcript.roles = Some(roles);
        if let Some(block) = block {
            told.role = Some(block.to_owned());
        }
    }
}

impl<R: FnMut(Update)> Session<R> {
    /// A saved edit can arrive after another device switched roles.
    pub(super) fn update_role(&mut self, role: RoleBrief) -> Result<(), Rejection> {
        if self
            .transcript
            .roles
            .as_ref()
            .and_then(|roles| roles.current())
            .is_some_and(|current| current.id == role.role.id)
        {
            self.set_role(Some(role))
        } else {
            Ok(())
        }
    }

    pub(super) fn set_role(&mut self, role: Option<RoleBrief>) -> Result<(), Rejection> {
        if self.transcript.read_only {
            return Err(Rejection::NotReady);
        }
        if role.as_ref().is_some_and(|role| !role.is_valid()) {
            return Err(Rejection::InvalidRole);
        }
        let mut roles = self.transcript.roles.clone().unwrap_or_default();
        // A second pick before the next owner prompt supersedes the first,
        // even if an intervening reply has advanced the entry id.
        if self.picks.role_pending {
            roles.stretches.pop();
        }
        let selected = role.as_ref().map(|brief| &brief.role);
        self.picks.role_pending = roles.current() != selected;
        roles.switch(selected.cloned(), self.transcript.last_entry_id());
        self.context.act_as(role.as_ref());
        if self.transcript.roles.as_ref() != Some(&roles) {
            self.emit(Change::Roles { roles });
        }
        // The settings a role asks for are its wish, not its condition: an
        // agent that does not offer one still takes the role.
        self.deferred
            .retain(|pick| !matches!(pick, Deferred::Role { .. }));
        if let Some(role) = role
            && (role.model.is_some() || !role.modes.is_empty())
        {
            if self.ready {
                self.apply_role_choices(role.model.as_deref(), &role.modes, None);
            } else {
                // Resolve names against the live session, not cached choices.
                self.deferred.push(Deferred::Role {
                    model: role.model,
                    modes: role.modes,
                });
            }
        }
        Ok(())
    }

    /// A continued conversation was read back: the roles its notes tell of
    /// show again, unless the person picked one meanwhile.
    pub(super) fn restore_roles(&mut self) {
        if self.context.role_picked() || self.transcript.roles.is_none() {
            return;
        }
        let before = self
            .checkpoint
            .as_ref()
            .and_then(|checkpoint| checkpoint.role_before());
        let (roles, block) = crate::context::roles(&self.transcript.entries, before);
        if let Some(block) = block {
            self.context.restore_role(block);
        }
        if !roles.stretches.is_empty() && self.transcript.roles.as_ref() != Some(&roles) {
            self.emit(Change::Roles { roles });
        }
    }

    pub(super) fn prompt_role(&self, skip: bool) -> PromptRole {
        if skip {
            PromptRole::Skip
        } else {
            PromptRole::Owner(
                self.transcript
                    .roles
                    .as_ref()
                    .and_then(|r| r.current())
                    .cloned(),
            )
        }
    }

    /// A steer can wait for a hook or fall back to the next turn. Record
    /// what went with it and keep any newer pick for the following prompt.
    pub(super) fn role_for_prompt(&mut self, prompt: EntryId, prepared: PromptRole) {
        let Some(roles) = &self.transcript.roles else {
            return;
        };
        let updated = match prepared {
            PromptRole::Skip => {
                if !self.picks.role_pending {
                    return;
                }
                let mut updated = roles.clone();
                if let Some(last) = updated.stretches.last_mut() {
                    last.after = Some(prompt);
                }
                updated
            }
            PromptRole::Owner(role) if role.as_ref() == roles.current() => {
                self.picks.role_pending = false;
                return;
            }
            PromptRole::Owner(role) => {
                let mut updated = roles.clone();
                if self.picks.role_pending {
                    updated.stretches.pop();
                }
                updated.switch(role, self.transcript.last_entry_id());
                updated.switch(roles.current().cloned(), Some(prompt));
                self.picks.role_pending = true;
                updated
            }
        };
        self.emit(Change::Roles { roles: updated });
    }

    /// At startup, merge these choices into the ordered settings queue,
    /// which waits for replies before dispatching the first prompt.
    pub(super) fn apply_role_choices(
        &mut self,
        model: Option<&str>,
        modes: &[String],
        mut carried: Option<&mut Settings>,
    ) {
        if let Some((id, choice, current)) =
            model.and_then(|name| self.offered(OptionCategory::Model, name))
            && (!current || carried.is_some())
        {
            let setting = Setting {
                id,
                value: OptionValue::Choice { id: choice },
            };
            self.picks.role_model = Some(setting.clone());
            if let Some(settings) = carried.as_deref_mut() {
                settings.options.retain(|other| other.id != setting.id);
                settings.options.insert(0, setting);
            } else {
                let _ = self.set_option(setting.id, &setting.value);
            }
        }
        for name in modes {
            if let Some(available) = &self.transcript.modes
                && let Some(mode) = available.available.iter().find(|mode| {
                    mode.id.eq_ignore_ascii_case(name) || mode.name.eq_ignore_ascii_case(name)
                })
            {
                if let Some(settings) = carried {
                    settings.mode = Some(mode.id.clone());
                } else if mode.id != available.current {
                    let _ = self.set_mode(mode.id.clone());
                }
                return;
            }
            if let Some((id, choice, current)) = self.offered(OptionCategory::Mode, name) {
                let value = OptionValue::Choice { id: choice };
                if let Some(settings) = carried {
                    settings.options.retain(|other| other.id != id);
                    settings.options.push(Setting { id, value });
                } else if !current {
                    let _ = self.set_option(id, &value);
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
