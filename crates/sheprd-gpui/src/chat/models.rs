//! The first prompt stays in its composer until the selected host has a model.
//! Never send a prompt, switch an active model, or create a chat from Settings.
use super::{Target, chats::ChatPane};
use crate::{SheprdWindow, i18n::fl};
use sheprd_chat_protocol::{
    Agent, ConfigOption, Cursor, OptionCategory, OptionKind, Permission, Transcript,
};

mod refresh;
pub(super) use refresh::{Update, refresh_option};

pub(super) fn is_moltis(transcript: &Transcript) -> bool {
    SheprdWindow::home_agent(transcript) == Some(Agent::Moltis)
}

/// A permission ID can be reused on restart. Keep the question and
/// destination shown when the button was drawn, across an asynchronous click.
pub(super) struct Review {
    target: Target,
    cursor: Option<Cursor>,
    generation: u64,
    choice: Option<String>,
    permission: Permission,
}

impl Review {
    pub(super) fn shown(chat: &ChatPane, permission: &Permission) -> Self {
        Self {
            target: chat.target.clone(),
            cursor: chat.session.since(),
            generation: chat.generation(),
            choice: chat
                .session
                .transcript()
                .current_choice(OptionCategory::Model)
                .map(str::to_owned),
            permission: permission.clone(),
        }
    }

    pub(super) fn current(&self, pane: &ChatPane) -> bool {
        let t = pane.session.transcript();
        pane.attached()
            && pane.session.catch_up.current()
            && pane.is_current(&self.target, self.cursor)
            && pane.generation() == self.generation
            && is_moltis(t)
            && t.current_choice(OptionCategory::Model) == self.choice.as_deref()
            && t.permissions.contains(&self.permission)
            && !pane.session.answering(self.permission.id)
    }
}

/// A worker may already append the endpoint to duplicate names for
/// clients with one-line pickers. This menu has a dedicated second line.
pub(super) fn choice_name(choice: &sheprd_chat_protocol::Choice) -> &str {
    choice
        .description
        .as_deref()
        .and_then(|endpoint| choice.name.strip_suffix(endpoint))
        .and_then(|name| name.strip_suffix(" · "))
        .unwrap_or(&choice.name)
}

pub(super) fn setting_label(t: &Transcript, option: &ConfigOption) -> (String, Option<String>) {
    if option.category == OptionCategory::Model
        && is_moltis(t)
        && let OptionKind::Select { choices, current } = &option.kind
    {
        let Some(choice) = choices.iter().find(|choice| choice.id == *current) else {
            let label = fl!("settings-models-chat-choose");
            return (label, None);
        };
        let hint = choice
            .description
            .as_ref()
            .filter(|s| !choice.name.ends_with(s.as_str()))
            .map(|endpoint| format!("{} · {endpoint}", choice.name));
        return (choice.name.clone(), hint);
    }
    (option.current_name(), None)
}

fn needs_setup(transcript: &Transcript, connected: bool) -> bool {
    if connected || !matches!(transcript.status, sheprd_chat_protocol::Status::Idle) {
        return false;
    }
    is_moltis(transcript) && !transcript.option(OptionCategory::Model).is_some_and(|option| {
        matches!(&option.kind, OptionKind::Select { choices, .. } if !choices.is_empty())
    })
}

impl ChatPane {
    pub(in crate::chat) fn needs_models(&self) -> bool {
        needs_setup(self.session.transcript(), self.legacy_ready())
    }
}

#[cfg(test)]
mod tests {
    use super::{Agent, OptionCategory, OptionKind, Transcript, needs_setup};
    use sheprd_chat_protocol::{Choice, ConfigOption};

    #[test]
    fn only_an_unconfigured_moltis_session_needs_setup() {
        assert!(!needs_setup(
            &Transcript::new(Agent::Codex.display_name()),
            false
        ));
        let mut transcript = Transcript::new(Agent::Moltis.display_name());
        assert!(!needs_setup(&transcript, false));
        transcript.status = sheprd_chat_protocol::Status::Idle;
        assert!(needs_setup(&transcript, false));
        assert!(!needs_setup(&transcript, true));
        transcript.options.push(ConfigOption {
            category: OptionCategory::Model,
            id: "model".into(),
            name: "fixture-model".into(),
            description: None,
            kind: OptionKind::Select {
                current: "opaque".into(),
                choices: vec![Choice {
                    id: "opaque".into(),
                    name: "demo".into(),
                    description: None,
                    group: None,
                }],
            },
        });
        assert!(!needs_setup(&transcript, false));
    }
}
