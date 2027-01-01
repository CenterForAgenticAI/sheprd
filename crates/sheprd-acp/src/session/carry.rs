//! The settings carried from the chat that asked for this one
//! ([`sheprd_chat_protocol::Settings`]), set once the agent's new session
//! opens.

use sheprd_chat_protocol::{ConfigOption, OptionKind, OptionValue, Rejection, Setting, Status};

use super::{Pending, Session, Update};

impl<R: FnMut(Update)> Session<R> {
    /// Sends the next carried setting: one at a time, each after the agent
    /// answered the one before, so it is checked against the settings that
    /// one left, as a model's thinking levels follow the model. A setting
    /// the agent does not offer, or already has, is skipped; auto-accepting
    /// and the mode come last. Session startup already filtered inherited settings.
    /// Once none is left, the prompts queued meanwhile go.
    pub(super) fn carry_next(&mut self) {
        if !self.ready || self.setting_pending() {
            return;
        }
        loop {
            self.carry_deferred();
            let Some(settings) = self.config.settings.as_mut() else {
                return;
            };
            if !settings.options.is_empty() {
                let Setting { id, value } = settings.options.remove(0);
                let has = self
                    .transcript
                    .options
                    .iter()
                    .any(|option| option.id == id && holds(option, &value));
                // A setting the agent does not take is refused here and
                // left as the new session has it.
                if has {
                    continue;
                }
                match self.set_option(id, &value) {
                    Ok(()) => return,
                    // Sending failed the session: nothing more is sent.
                    Err(Rejection::AgentUnavailable) => {
                        self.config.settings = None;
                        return;
                    }
                    Err(_) => continue,
                }
            }
            if std::mem::take(&mut settings.auto_accept) {
                self.set_auto_accept(true);
                continue;
            }
            let mode = settings.mode.take();
            if let Some(mode) = mode
                && self
                    .transcript
                    .modes
                    .as_ref()
                    .is_some_and(|modes| modes.current != mode)
            {
                match self.set_mode(mode) {
                    // Its answer comes back here, to end the carrying.
                    Ok(()) => return,
                    // Sending failed the session: nothing more is sent.
                    Err(Rejection::AgentUnavailable) => {
                        self.config.settings = None;
                        return;
                    }
                    // An unknown mode is refused and the session's stays.
                    Err(_) => {}
                }
            }
            self.config.settings = None;
            let lent = self.lent();
            let waking = self.idle.waking.take();
            if let Some(expected) = waking.or_else(|| self.once_expected()) {
                // A resumed agent may have lost a model or permission mode.
                // Never run the queued prompt under an unexpected setting.
                let mode = self.transcript.modes.as_ref().map(|m| &m.current);
                let mode_changed = expected.mode.as_ref().is_some_and(|id| Some(id) != mode);
                let missing = expected.options.iter().any(|setting| {
                    !self
                        .transcript
                        .options
                        .iter()
                        .any(|option| option.id == setting.id && holds(option, &setting.value))
                });
                if mode_changed || missing {
                    self.hold_queue();
                    let text = if lent {
                        "The prompt was held: the agent asked to answer it could not be set to the model and permission mode wanted."
                    } else {
                        "Some settings could not be restored. Check the model and permission mode before sending."
                    };
                    self.notice(sheprd_chat_protocol::NoticeLevel::Warning, text.into());
                }
            } else {
                self.remember_carried();
            }
            if self.transcript.status == Status::Starting {
                self.status(Status::Idle);
            }
            self.next_queued();
        }
    }

    pub(super) fn setting_pending(&self) -> bool {
        self.pending.values().any(|pending| {
            matches!(
                pending,
                Pending::SetMode(_) | Pending::SetOption | Pending::SetModel(_)
            )
        })
    }

    /// Whether carried settings are still being set: prompts wait for
    /// them, so the first one runs with the model and mode asked for.
    pub(super) fn carrying(&self) -> bool {
        self.config.settings.is_some()
    }
}

/// Whether `option` is set to `value` now.
fn holds(option: &ConfigOption, value: &OptionValue) -> bool {
    match (&option.kind, value) {
        (OptionKind::Select { current, .. }, OptionValue::Choice { id }) => current == id,
        (OptionKind::Toggle { current }, OptionValue::Toggle { value }) => current == value,
        _ => false,
    }
}
