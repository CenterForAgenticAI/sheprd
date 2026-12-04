//! The settings a dispatched chat starts with. A chat opened by hand
//! switches to the mode last chosen for its agent, such as Claude's
//! "Bypass Permissions", while nothing was said in it yet; a dispatched
//! chat starts with its brief already given, so the dialog names the mode
//! up front instead, preselected with that one, and the chat carries it,
//! with the model and thinking last picked, as `sheprd chat new` carries
//! another chat's settings.

use super::{Dialog, OrchestratorView};
use crate::{chat::modes::Remembered, config::corners, i18n::fl};
use gpui::{prelude::*, *};
use serde::Deserialize;
use sheprd_chat_protocol::{Agent, ConfigOption, Modes, OptionKind, OptionValue, Settings, picks};
use std::path::Path;

/// What an agent offered when it last opened a session on this computer,
/// and the model and thinking last picked for it in a chat here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::orchestrator::view) struct Offer {
    modes: Option<Modes>,
    options: Vec<ConfigOption>,
    picked: Option<Settings>,
}

/// Each chat agent's offer, by agent.
pub(in crate::orchestrator::view) type Offers = Vec<(Agent, Offer)>;

#[derive(Deserialize)]
struct Offered {
    #[serde(default)]
    modes: Option<Modes>,
    #[serde(default)]
    options: Vec<ConfigOption>,
}

/// The offers kept in `dir`; reads files, so off the UI thread.
pub(super) fn read(dir: &Path) -> Offers {
    Agent::ALL
        .iter()
        .filter_map(|&agent| {
            let offered = picks::read_json::<Offered>(&picks::offered_path(dir, agent));
            let picked = picks::picked(dir, agent);
            if offered.is_none() && picked.is_none() {
                return None;
            }
            let (modes, options) = offered.map_or((None, Vec::new()), |offered| {
                (offered.modes, offered.options)
            });
            Some((
                agent,
                Offer {
                    modes,
                    options,
                    picked,
                },
            ))
        })
        .collect()
}

impl Dialog {
    fn offer(&self, agent: Agent) -> Option<&Offer> {
        self.offers
            .iter()
            .find(|(offered, _)| *offered == agent)
            .map(|(_, offer)| offer)
    }

    /// The modes `agent` offered, when known and more than one.
    fn modes(&self, agent: Agent) -> Option<&Modes> {
        self.offer(agent)
            .and_then(|offer| offer.modes.as_ref())
            .filter(|modes| modes.available.len() > 1)
    }

    /// The mode a chat with `agent` starts in: the one chosen here, else
    /// `remembered`, the one last chosen in a chat with it; `None` leaves
    /// the agent's own. One the agent no longer offers is dropped.
    pub(super) fn chat_mode(&self, agent: Agent, remembered: Option<&str>) -> Option<String> {
        let mode = self
            .mode
            .as_ref()
            .filter(|(chosen, _)| *chosen == agent)
            .map(|(_, mode)| mode.as_str())
            .or(remembered)?;
        let offered = self.offer(agent).and_then(|offer| offer.modes.as_ref());
        offered
            .is_none_or(|modes| modes.available.iter().any(|known| known.id == mode))
            .then(|| mode.to_owned())
    }

    /// The settings a chat with `agent` carries: its mode with the model
    /// and thinking last picked, which the chat would otherwise apply
    /// itself; `None` without a mode, so the chat applies its picks alone.
    pub(super) fn chat_settings(&self, agent: Agent, remembered: Option<&str>) -> Option<Settings> {
        let mode = self.chat_mode(agent, remembered)?;
        let options = self
            .offer(agent)
            .and_then(|offer| offer.picked.as_ref())
            .filter(|picked| picked.is_for(agent))
            .map(|picked| picked.options.clone())
            .unwrap_or_default();
        Some(Settings {
            agent: agent.name().to_owned(),
            auto_accept: false,
            mode: Some(mode),
            options,
        })
    }

    /// The names of the model and thinking last picked for `agent`, as
    /// its offer lists them, joined for a caption.
    fn picked_names(&self, agent: Agent) -> Option<String> {
        let offer = self.offer(agent)?;
        let names: Vec<&str> = offer
            .picked
            .as_ref()?
            .options
            .iter()
            .filter_map(|setting| {
                let option = offer
                    .options
                    .iter()
                    .find(|option| option.id == setting.id)?;
                match (&option.kind, &setting.value) {
                    (OptionKind::Select { choices, .. }, OptionValue::Choice { id }) => choices
                        .iter()
                        .find(|choice| &choice.id == id)
                        .map(|choice| choice.name.as_str()),
                    _ => None,
                }
            })
            .collect();
        (!names.is_empty()).then(|| names.join(" · "))
    }
}

impl OrchestratorView {
    /// The agent the dialog starts a chat with, when it starts one.
    fn chat_agent(&self, dialog: &Dialog) -> Option<Agent> {
        let kind = dialog.kind.filter(|_| self.dispatches_chat(dialog))?;
        kind.name().parse().ok()
    }

    /// The settings the dialog's chat carries; see [`Dialog::chat_settings`].
    pub(super) fn dialog_chat_settings(&self, dialog: &Dialog, cx: &App) -> Option<Settings> {
        let agent = self.chat_agent(dialog)?;
        dialog.chat_settings(agent, Remembered::of(agent.display_name(), cx).as_deref())
    }

    /// The chat's Mode section: the agent's modes, the one it starts in
    /// marked, and the model and thinking it starts with.
    pub(super) fn render_chat_mode(&self, dialog: &Dialog, cx: &mut Context<Self>) -> Option<Div> {
        let agent = self.chat_agent(dialog)?;
        let modes = dialog.modes(agent)?;
        let theme = &self.look.theme;
        let remembered = Remembered::of(agent.display_name(), cx);
        let current = dialog
            .chat_mode(agent, remembered.as_deref())
            .unwrap_or_else(|| modes.current.clone());
        let choices = div()
            .flex()
            .flex_wrap()
            .self_start()
            .p(px(2.))
            .gap(px(2.))
            .rounded(px(corners::CONTROL))
            .bg(rgb(theme.surface))
            .children(modes.available.iter().map(|mode| {
                let on = mode.id == current;
                let id = mode.id.clone();
                div()
                    .id(SharedString::from(format!("orchestrator-mode-{}", mode.id)))
                    .px_3()
                    .py(px(3.))
                    .rounded(px(corners::SMALL))
                    .cursor_pointer()
                    .when(on, |el| el.bg(rgb(theme.background)))
                    .text_size(self.look.small())
                    .text_color(rgb(if on { theme.foreground } else { theme.muted }))
                    .child(mode.name.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(dialog) = &mut this.dialog {
                            dialog.mode = Some((agent, id.clone()));
                        }
                        cx.notify();
                    }))
            }));
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(self.look.label(fl!("orchestrator-section-mode")))
                .child(choices)
                .when_some(dialog.picked_names(agent), |el, names| {
                    el.child(
                        self.look
                            .muted(fl!("orchestrator-chat-picked", settings = names))
                            .debug_selector(|| "orchestrator-chat-picked".into()),
                    )
                }),
        )
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    // Not a glob: `gpui::test` would shadow the standard `#[test]`.
    use super::{Agent, Dialog, OptionValue, Path, Settings, read};
    use crate::search_input::SearchInput;
    use gpui::{AppContext, TestAppContext};
    use sheprd_chat_protocol::Setting;

    fn write(dir: &Path) {
        let offered = r#"{"modes":{"current":"default","available":[{"id":"default","name":"Ask First"},{"id":"bypassPermissions","name":"Bypass"}]},"options":[{"category":"model","id":"model","name":"Model","kind":{"type":"select","current":"default","choices":[{"id":"default","name":"Default"},{"id":"opus","name":"Opus 5.5"}]}}]}"#; // i18n: data
        std::fs::write(dir.join("claude.json"), offered).unwrap();
        let picked = r#"{"agent":"claude","options":[{"id":"model","value":{"type":"choice","id":"opus"}}]}"#; // i18n: data
        std::fs::write(dir.join("claude.picked.json"), picked).unwrap();
    }

    #[gpui::test]
    fn a_dispatched_chat_starts_in_the_mode_last_chosen_with_the_picks(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path());
        let offers = read(dir.path());
        assert_eq!(offers.len(), 1);
        cx.update(|cx| {
            let field = cx.new(SearchInput::new);
            let mut dialog = Dialog {
                item: "issue".into(),
                profile: None,
                kind: None,
                branch: field.clone(),
                extra: field.clone(),
                model: field,
                picks: Some(Vec::new()),
                offers,
                mode: None,
                submit_on_picks: false,
                host: None,
                problem: None,
                review: false,
                chat: true,
            };
            // Without a mode chosen anywhere, the chat applies its picks.
            assert_eq!(dialog.chat_settings(Agent::Claude, None), None);
            let model = Setting {
                id: "model".into(),
                value: OptionValue::Choice { id: "opus".into() },
            };
            assert_eq!(
                dialog.chat_settings(Agent::Claude, Some("bypassPermissions")),
                Some(Settings {
                    agent: "claude".into(),
                    auto_accept: false,
                    mode: Some("bypassPermissions".into()),
                    options: vec![model],
                })
            );
            // A mode the agent no longer offers is dropped.
            assert_eq!(dialog.chat_mode(Agent::Claude, Some("gone")), None);
            // One chosen in the dialog wins, for its own agent only.
            dialog.mode = Some((Agent::Claude, "default".into()));
            assert_eq!(
                dialog.chat_mode(Agent::Claude, Some("bypassPermissions")),
                Some("default".into())
            );
            assert_eq!(
                dialog.chat_mode(Agent::Codex, Some("full-access")),
                Some("full-access".into())
            );
            assert_eq!(dialog.picked_names(Agent::Claude), Some("Opus 5.5".into()));
        });
    }
}
