//! Model choices belong to the chat worker. A settings snapshot is never a
//! replacement for that worker's pinned model or permission to send a draft.
use super::{ChatPane, SheprdWindow, is_moltis};
use crate::{chat::chats::Menu, i18n::fl};
use gpui::Context;
use sheprd_chat_protocol::{
    Command, CommandId, ConfigOption, OptionCategory, OptionKind, OptionValue, Status, Transcript,
    providers::{ModelStatus, Snapshot},
};
use std::time::{Duration, Instant};

pub(in crate::chat) enum Warning {
    Failed,
    Legacy,
    Reconnecting,
    Unavailable,
    Updating,
}

impl Warning {
    pub(in crate::chat) fn message(&self) -> String {
        match self {
            Self::Failed => fl!("settings-models-chat-failed"),
            Self::Legacy => fl!("settings-models-chat-legacy"),
            Self::Reconnecting => fl!("chat-reconnecting"),
            Self::Unavailable => fl!("settings-models-chat-unavailable"),
            Self::Updating => fl!("settings-models-chat-updating"),
        }
    }
}

const REFRESH: &str = "refresh_models";
const TIMEOUT: Duration = Duration::from_secs(20);

pub(in crate::chat) fn refresh_option(option: &ConfigOption) -> bool {
    option.id == REFRESH && matches!(option.kind, OptionKind::Toggle { .. })
}

#[derive(Debug)]
pub(in crate::chat) struct Update {
    epoch: uuid::Uuid,
    state: State,
}

#[derive(Debug)]
enum State {
    Queued,
    Waiting {
        command: CommandId,
        before: (u64, u64),
        selected: Option<String>,
        until: Instant,
        again: bool,
    },
    Failed,
    // Before refresh support, an empty worker looked up its first model
    // on the next explicit prompt. This grant lasts only for this session.
    Legacy {
        ready: bool,
        before: (u64, u64),
    },
}

fn current(transcript: &Transcript) -> Option<&str> {
    transcript.current_choice(OptionCategory::Model)
}

fn available(saved: &Snapshot, id: &str) -> bool {
    saved.providers.iter().any(|p| {
        p.ready
            && p.enabled
            && p.models
                .iter()
                .any(|m| m.choice == id && m.enabled && m.status != ModelStatus::Unsupported)
    })
}

impl SheprdWindow {
    pub(in crate::chat) fn pick_chat_model(
        &mut self,
        target: &crate::chat::Target,
        cursor: Option<sheprd_chat_protocol::Cursor>,
        command: &Command,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let Command::SetOption {
            id,
            value: OptionValue::Choice { id: choice },
        } = command
        else {
            return;
        };
        let Some(pane) = self.chats.pane_mut(&target.pane_id) else {
            return;
        };
        if !pane.is_current(target, cursor)
            || !matches!(&pane.menu, Some(Menu::Setting(key)) if key == id)
        {
            return;
        }
        if pane.choose_model(id, choice) {
            self.toggle_chat_menu(&target.pane_id, Menu::Setting(id.clone()), window, cx);
        }
    }
}

impl ChatPane {
    fn options_stamp(&self) -> (u64, u64) {
        (self.session.snapshots(), self.session.options_revision)
    }

    pub(in crate::chat) fn request_models(
        &mut self,
        saved: Option<&Snapshot>,
        now: Instant,
    ) -> bool {
        let Some(cursor) = self.session.since() else {
            return false;
        };
        let t = self.session.transcript();
        if !is_moltis(t) || t.read_only {
            return false;
        }
        if let Some(Update {
            epoch,
            state: State::Waiting { again, .. },
        }) = &mut self.sign_in.models
            && *epoch == cursor.epoch
        {
            *again = true;
            return false;
        }
        // Dismiss a menu rendered from stale choices, never the composer.
        if matches!(&self.menu, Some(Menu::Setting(id)) if t.option(OptionCategory::Model).is_some_and(|o| o.id == *id))
        {
            self.menu = None;
            self.menu_search = None;
        }
        let state = if t.options.iter().any(refresh_option) {
            State::Queued
        } else {
            let ready = saved.map_or_else(
                || current(t).is_none(),
                |s| {
                    current(t)
                        .or(s.default_choice.as_deref())
                        .is_some_and(|id| available(s, id))
                },
            );
            State::Legacy {
                ready,
                before: self.options_stamp(),
            }
        };
        self.sign_in.models = Some(Update {
            epoch: cursor.epoch,
            state,
        });
        self.follow_models(now);
        true
    }

    fn send_model_option(
        &mut self,
        id: String,
        value: OptionValue,
        selected: Option<String>,
        now: Instant,
    ) -> State {
        let Ok(command) = self.send(Command::SetOption { id, value }) else {
            return State::Failed;
        };
        State::Waiting {
            command,
            before: self.options_stamp(),
            selected,
            until: now + TIMEOUT,
            again: false,
        }
    }

    /// The outer command Ack means queued. Only fresh worker options confirm
    /// the actual choice. Do not release a draft on an unrelated Ack.
    pub(in crate::chat) fn follow_models(&mut self, now: Instant) -> bool {
        let Some(mut update) = self.sign_in.models.take() else {
            return false;
        };
        if self.session.since().is_none_or(|c| c.epoch != update.epoch)
            || !is_moltis(self.session.transcript())
            || self.session.transcript().read_only
        {
            return true;
        }
        let mut changed = false;
        match &update.state {
            State::Legacy { before, .. } if *before != self.options_stamp() => return true,
            State::Waiting {
                command,
                before,
                selected,
                until,
                again,
            } => {
                // A background pane may first observe the worker response
                // after the deadline. Prefer a received result over a timeout.
                if self.session.refused(*command)
                    || (now >= *until && *before == self.options_stamp())
                {
                    update.state = State::Failed;
                    changed = true;
                } else if *before != self.options_stamp() {
                    if *again {
                        update.state = State::Queued;
                    } else if selected
                        .as_deref()
                        .is_some_and(|id| current(self.session.transcript()) != Some(id))
                    {
                        update.state = State::Failed;
                    } else {
                        return true;
                    }
                    changed = true;
                }
            }
            _ => {}
        }
        if matches!(update.state, State::Queued)
            && self.attached()
            && self.session.catch_up.current()
            && self.session.transcript().status == Status::Idle
        {
            if !self.session.transcript().options.iter().any(refresh_option) {
                return true;
            }
            update.state = self.send_model_option(
                REFRESH.into(),
                OptionValue::Toggle { value: true },
                None,
                now,
            );
            changed = true;
        }
        self.sign_in.models = Some(update);
        changed
    }

    pub(in crate::chat) fn choose_model(&mut self, option: &str, choice: &str) -> bool {
        let Some(cursor) = self.session.since() else {
            return false;
        };
        let t = self.session.transcript();
        if !self.attached() || !self.session.catch_up.current() || t.read_only || !is_moltis(t)
            || t.status != Status::Idle || self.updating_models()
            || !t.option(OptionCategory::Model).is_some_and(|o| o.id == option
                && matches!(&o.kind, OptionKind::Select { choices, .. } if choices.iter().any(|c| c.id == choice))) {
            return false;
        }
        let state = self.send_model_option(
            option.to_owned(),
            OptionValue::Choice {
                id: choice.to_owned(),
            },
            Some(choice.to_owned()),
            Instant::now(),
        );
        self.sign_in.models = Some(Update {
            epoch: cursor.epoch,
            state,
        });
        true
    }

    pub(super) fn legacy_ready(&self) -> bool {
        matches!(
            self.sign_in.models.as_ref().map(|u| &u.state),
            Some(State::Legacy { ready: true, .. })
        )
    }

    pub(in crate::chat) fn updating_models(&self) -> bool {
        matches!(
            self.sign_in.models.as_ref().map(|u| &u.state),
            Some(State::Queued | State::Waiting { .. })
        )
    }

    pub(in crate::chat) fn model_warning(&self) -> Option<Warning> {
        let t = self.session.transcript();
        if !is_moltis(t) || t.read_only {
            return None;
        }
        if !self.attached() || !self.session.catch_up.current() || !self.draft_matches_thread() {
            return Some(Warning::Reconnecting);
        }
        if self.updating_models() {
            return Some(Warning::Updating);
        }
        match self.sign_in.models.as_ref().map(|u| &u.state) {
            Some(State::Failed) => return Some(Warning::Failed),
            Some(State::Legacy { ready: false, .. }) if current(t).is_some() => {
                return Some(Warning::Legacy);
            }
            _ => {}
        }
        let option = t.option(OptionCategory::Model)?;
        let OptionKind::Select { current, choices } = &option.kind else {
            return None;
        };
        (current.is_empty() || !choices.iter().any(|choice| &choice.id == current))
            .then_some(Warning::Unavailable)
    }
}
