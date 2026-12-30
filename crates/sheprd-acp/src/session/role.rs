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
            self.select_role(Some(&role))
        } else {
            Ok(())
        }
    }

    /// Refreshing a saved role changes its badge and instructions only.
    fn select_role(&mut self, role: Option<&RoleBrief>) -> Result<(), Rejection> {
        if self.transcript.read_only {
            return Err(Rejection::NotReady);
        }
        if role.is_some_and(|role| !role.is_valid()) {
            return Err(Rejection::InvalidRole);
        }
        let mut roles = self.transcript.roles.clone().unwrap_or_default();
        // A second pick before the next owner prompt supersedes the first,
        // even if an intervening reply has advanced the entry id.
        if self.picks.role_pending {
            roles.stretches.pop();
        }
        let selected = role.map(|brief| &brief.role);
        self.picks.role_pending = roles.current() != selected;
        roles.switch(selected.cloned(), self.transcript.last_entry_id());
        self.context.act_as(role);
        if self.transcript.roles.as_ref() != Some(&roles) {
            self.emit(Change::Roles { roles });
        }
        Ok(())
    }

    pub(super) fn set_role(&mut self, role: Option<RoleBrief>) -> Result<(), Rejection> {
        self.select_role(role.as_ref())?;
        // The settings a role asks for are its wish, not its condition: an
        // agent that does not offer one still takes the role.
        self.deferred
            .retain(|pick| !matches!(pick, Deferred::Role { .. }));
        if let Some(role) = role
            && (role.model.is_some() || !role.modes.is_empty())
        {
            self.deferred.push(Deferred::Role {
                model: role.model,
                modes: role.modes,
            });
            if self.ready {
                // Wait for any earlier setting to settle before comparing
                // this choice to the current value or releasing a prompt.
                self.config.settings.get_or_insert_default();
                self.carry_next();
            }
        }
        Ok(())
    }

    /// Rebuild historical boundaries first. A choice made during loading
    /// applies only after the last restored entry.
    pub(super) fn restore_roles(&mut self) {
        if self.transcript.roles.is_none() {
            return;
        }
        let before = self
            .checkpoint
            .as_ref()
            .and_then(|checkpoint| checkpoint.role_before());
        let (mut roles, block) = crate::context::roles(&self.transcript.entries, before);
        if let Some(block) = block {
            self.context.restore_role(block);
        }
        if self.context.role_picked() {
            let selected = self
                .transcript
                .roles
                .as_ref()
                .and_then(|roles| roles.current());
            self.picks.role_pending = roles.current() != selected;
            roles.switch(selected.cloned(), self.transcript.last_entry_id());
        }
        if self.transcript.roles.as_ref() != Some(&roles) {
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

    /// Merge these choices into the same ordered queue as startup settings.
    pub(super) fn apply_role_choices(
        &mut self,
        model: Option<&str>,
        modes: &[String],
        settings: &mut Settings,
    ) {
        if let Some((id, choice)) = model.and_then(|name| self.offered(OptionCategory::Model, name))
        {
            let setting = Setting {
                id,
                value: OptionValue::Choice { id: choice },
            };
            self.picks.role_model = Some(setting.clone());
            settings.options.retain(|other| other.id != setting.id);
            settings.options.insert(0, setting);
        }
        for name in modes {
            if let Some(available) = &self.transcript.modes
                && let Some(mode) = available.available.iter().find(|mode| {
                    mode.id.eq_ignore_ascii_case(name) || mode.name.eq_ignore_ascii_case(name)
                })
            {
                settings.mode = Some(mode.id.clone());
                return;
            }
            if let Some((id, choice)) = self.offered(OptionCategory::Mode, name) {
                let value = OptionValue::Choice { id: choice };
                settings.options.retain(|other| other.id != id);
                settings.options.push(Setting { id, value });
                return;
            }
        }
    }

    /// The setting of `category` and its choice called `wanted`, by id or
    /// name, or else the first whose name holds it, as `fable` names
    /// `Fable 5.2`.
    fn offered(&self, category: OptionCategory, wanted: &str) -> Option<(String, String)> {
        let option = self.transcript.option(category)?;
        let OptionKind::Select { choices, .. } = &option.kind else {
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
        Some((option.id.clone(), choice.id.clone()))
    }
}
