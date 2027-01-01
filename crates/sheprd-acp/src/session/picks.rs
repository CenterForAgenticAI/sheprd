//! The model and thinking the person last picked for each built-in agent,
//! on this host ([`crate::known::picked`]): a chat that starts or switches
//! to an agent without settings of its own shows them at once and sets
//! them once the agent's session opens, so switching from Claude to Codex
//! brings back the Codex settings used last rather than Codex's defaults.
//!
//! Only model and thinking settings are kept. The mode and auto-accepting
//! decide what an agent may do unasked, so they follow a chat only when
//! `sheprd chat new` copies them, never from another chat's choice. A model
//! named for one chat (`sheprd chat new --model`) is not a pick: while the
//! chat runs it, nothing is kept.

use std::path::PathBuf;

use sheprd_chat_protocol::{
    Change, ConfigOption, OptionCategory, OptionKind, OptionValue, Rejection, Setting, Settings,
    Transcript,
};

use super::{Session, Update};

/// The kinds of setting remembered across chats.
const REMEMBERED: [OptionCategory; 3] = [
    OptionCategory::Model,
    OptionCategory::ModelConfig,
    OptionCategory::ThoughtLevel,
];

#[derive(Debug, Default)]
pub(super) struct Picks {
    /// The settings being carried into the session pick a model or
    /// thinking, so they are remembered once all are set.
    carries_choice: bool,
    /// Where the picks are kept; `None` keeps none.
    dir: Option<PathBuf>,
    /// The model setting a role chose, which is not the person's pick for
    /// their next chat.
    pub(super) role_model: Option<Setting>,
    /// The latest role boundary still awaits an owner prompt. A delivered
    /// prompt may fall out of the bounded transcript while its replies remain.
    pub(super) role_pending: bool,
    /// The picks applied once the agent starting now opens its session.
    pending: Option<Settings>,
}

/// The model named for the chat `config` starts, taken out of its settings
/// to be resolved once the agent's session says which models it offers.
pub(super) fn take_named(config: &mut super::Config) -> Option<String> {
    let agent = config.harness?;
    let settings = config
        .settings
        .as_mut()
        .filter(|settings| settings.is_for(agent))?;
    let named = settings.model.take()?;
    // Settings that only name a model leave the rest to the person's picks.
    if settings.options.is_empty() && settings.mode.is_none() && !settings.auto_accept {
        config.settings = None;
    }
    Some(named)
}

/// Shows the model named for the chat while its agent starts, when it is
/// among those the agent offered last.
pub(super) fn show_named(transcript: &mut Transcript) {
    let Some(named) = transcript.named_model.clone() else {
        return;
    };
    show_model(&mut transcript.options, &named);
}

/// Shows `requested`, an id or display name, as the model `options` runs.
pub(super) fn show_model(options: &mut [ConfigOption], requested: &str) {
    if let Some(option) = options
        .iter_mut()
        .find(|option| option.category == OptionCategory::Model)
        && let Some(id) = option
            .find_choice(requested)
            .map(|choice| choice.id.clone())
        && let OptionKind::Select { current, .. } = &mut option.kind
    {
        *current = id;
    }
}

impl<R: FnMut(Update)> Session<R> {
    /// An explicit choice replaces a temporary role choice, even when the
    /// person returns to the same model later.
    pub(super) fn pick_option(&mut self, id: String, value: &OptionValue) -> Result<(), Rejection> {
        if self.ready && self.carrying() {
            return self.defer_option(id, value.clone());
        }
        let explicit_model = self
            .picks
            .role_model
            .as_ref()
            .is_some_and(|model| model.id == id);
        self.set_option(id, value)?;
        if explicit_model {
            self.picks.role_model = None;
        }
        Ok(())
    }

    /// Keeps the person's picks in `dir`, and applies those of the agent
    /// the chat starts with, unless the chat continues a session or was
    /// given settings of its own.
    pub(crate) fn keep_picks(&mut self, dir: PathBuf) {
        self.picks.dir = Some(dir);
        if self.config.load.is_none() && self.config.settings.is_none() {
            self.recall_picks();
        }
    }

    /// Reads the picks of the agent starting now, read again on every
    /// switch so a pick made in another chat since counts, and shows them
    /// while it starts.
    pub(super) fn recall_picks(&mut self) {
        self.picks.pending = None;
        let (Some(dir), Some(agent)) = (&self.picks.dir, self.config.harness) else {
            return;
        };
        let Some(picked) = crate::known::picked(dir, agent) else {
            return;
        };
        // A continued session shows what it ran with; the picks wait in
        // case it cannot continue and a new one opens instead.
        if self.config.load.is_some() {
            self.picks.pending = Some(picked);
            return;
        }
        let mut options = self.transcript.options.clone();
        for Setting { id, value } in &picked.options {
            let Some(option) = options
                .iter_mut()
                .find(|option| option.id == *id && option.accepts(value))
            else {
                continue;
            };
            match (&mut option.kind, value) {
                (OptionKind::Select { current, .. }, OptionValue::Choice { id }) => {
                    current.clone_from(id);
                }
                (OptionKind::Toggle { current }, OptionValue::Toggle { value }) => {
                    *current = *value;
                }
                _ => {}
            }
        }
        if let Some(named) = &self.transcript.named_model {
            show_model(&mut options, named);
        }
        if options != self.transcript.options {
            self.emit(Change::Options { options });
        }
        self.picks.pending = Some(picked);
    }

    /// The session opened: the picks are carried into a new one unless
    /// the chat already carries settings, which are newer. A continued
    /// session, such as the one a switch back to an agent resumes, keeps
    /// its own: picks from another chat would replace what it ran with.
    pub(super) fn carry_picks(&mut self, loaded: bool) {
        let picked = self.picks.pending.take();
        if !loaded && self.config.settings.is_none() {
            self.config.settings = picked;
        }
    }

    /// Notes whether the settings about to be carried into the session
    /// pick a model or thinking; a mode alone leaves the picks as they are.
    pub(super) fn note_carried(&mut self) {
        let agent = self.config.harness;
        let carried = self
            .config
            .settings
            .as_ref()
            .filter(|settings| agent.is_some_and(|agent| settings.is_for(agent)));
        self.picks.carries_choice = carried.is_some_and(|settings| {
            settings.options.iter().any(|setting| {
                self.transcript
                    .options
                    .iter()
                    .any(|option| option.id == setting.id && REMEMBERED.contains(&option.category))
            })
        });
    }

    /// The carried settings are all set: when they picked a model or
    /// thinking, what the agent runs with now is its picks, set here or
    /// already the session's own.
    pub(super) fn remember_carried(&mut self) {
        if std::mem::take(&mut self.picks.carries_choice) {
            self.remember_picks();
        }
    }

    /// The agent took a setting: what it runs with now is the agent's
    /// picks for the next chat, kept when they changed.
    pub(super) fn remember_picks(&mut self) {
        // What answers one prompt, or is put back after it, is no pick.
        if self.once.is_some() || self.transcript.runs_named_model().is_some() {
            return;
        }
        let (Some(dir), Some(agent)) = (&self.picks.dir, self.config.harness) else {
            return;
        };
        let mut picked = Settings::of(agent, &self.transcript);
        picked.auto_accept = false;
        picked.mode = None;
        let remembered = |id: &str| {
            self.transcript
                .options
                .iter()
                .any(|option| option.id == id && REMEMBERED.contains(&option.category))
        };
        picked.options.retain(|setting| remembered(&setting.id));
        if picked.options.is_empty() {
            return;
        }
        let kept = crate::known::picked(dir, agent);
        if let Some(of_role) = &self.picks.role_model
            && let Some(at) = picked.options.iter().position(|one| one == of_role)
        {
            let own = kept
                .iter()
                .flat_map(|kept| &kept.options)
                .find(|one| one.id == of_role.id);
            match own {
                Some(own) => picked.options[at] = own.clone(),
                None => {
                    picked.options.remove(at);
                }
            }
        }
        if kept.as_ref() == Some(&picked) {
            return;
        }
        if let Err(error) = crate::known::save_picked(dir, agent, &picked) {
            eprintln!(
                "sheprd-acp: could not keep {}'s picked settings: {error:#}",
                agent.name()
            );
        }
    }
}
