//! Unread agents in the agents panel: a dot at the row's end while the
//! agent has a reply no one read, on any device. Each host's daemon keeps
//! what was read (`crate::agent_read`); an agent focused here a moment is
//! read.

use super::listed::Listed;
use crate::direction::Logical;
use crate::i18n::fl;
use crate::{
    SheprdWindow,
    agent_read::{Agent, AgentRead},
};
use gpui::{prelude::*, *};
use sheprd_backend::TerminalId;
use sheprd_remote_control::control::favorites::sheprd_pane;

/// Whether the native Sheprd daemon runs the terminal at `address`.
fn is_sheprd(address: &str) -> bool {
    TerminalId::new(address).is_ok_and(|terminal| terminal.is_sheprd())
}

impl SheprdWindow {
    /// Follows the unread agents as their daemons answer.
    pub(crate) fn observe_agent_read(cx: &mut Context<Self>) -> Subscription {
        cx.observe_global::<AgentRead>(|this, cx| {
            this.agent_read = AgentRead::current(cx);
            cx.notify();
        })
    }

    /// `agent`, of the host at `index`, as read marks know it.
    pub(crate) fn read_agent(&self, index: usize, agent: &Listed<'_>) -> Option<Agent> {
        let endpoint = self.endpoints.get(index)?.id.clone();
        let key = match agent {
            Listed::Herdr1 { agent, snapshot } => {
                self.agent_read
                    .herdr_pane(&endpoint, &snapshot.boot_id, &agent.pane_id)?
            }
            Listed::Core(core) if is_sheprd(&core.agent.pane) => sheprd_pane(&core.agent.pane),
            Listed::Core(_) => agent.favorite_key()?,
        };
        Some(Agent { endpoint, key })
    }

    /// The agent in `pane`, as [`Self::starred_pane`] takes it, as read
    /// marks know it.
    pub(crate) fn read_pane(&self, pane: &str) -> Option<Agent> {
        let starred = self.starred_pane(pane)?;
        let key = match self.core_terminals.terminal_keyed(pane) {
            Some((_, terminal)) if terminal.is_sheprd() => sheprd_pane(terminal.as_str()),
            Some(_) => starred.key,
            None => {
                let snapshot = self.live.snapshot.as_ref()?;
                self.agent_read
                    .herdr_pane(&starred.endpoint, &snapshot.boot_id, pane)?
            }
        };
        Some(Agent {
            endpoint: starred.endpoint,
            key,
        })
    }

    /// Tells which agent this window shows focused, while it is in front
    /// and the selected host has any unread: only then can focus read one.
    pub(crate) fn report_agent_focus(&self, window: &Window, cx: &mut Context<Self>) {
        let id = window.window_handle().window_id();
        let unread_here = self
            .endpoints
            .get(self.selected_endpoint)
            .is_some_and(|endpoint| self.agent_read.any(&endpoint.id));
        let focused = (self.active && unread_here)
            .then(|| {
                self.panel_agents()
                    .into_iter()
                    .find(|(index, agent)| *index == self.selected_endpoint && agent.focused())
                    .and_then(|(index, agent)| self.read_agent(index, &agent))
            })
            .flatten();
        AgentRead::focus(cx, id, focused);
    }

    /// The dot at an unread agent's row end, which marks it read; `None`
    /// for an agent with nothing unread. It sits under the star's corner.
    pub(in crate::sidebar) fn unread_dot(
        &self,
        index: usize,
        agent: &Listed<'_>,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let target = self.read_agent(index, agent)?;
        if !self.agent_read.contains(&target.endpoint, &target.key) {
            return None;
        }
        let label = fl!("agent-read-mark-read", agent = agent.name());
        let selector = format!("agent-unread-{}-{}", target.endpoint, target.key);
        Some(
            div()
                .id(SharedString::from(selector.clone()))
                .debug_selector(move || selector.clone())
                .role(Role::Button)
                .aria_label(label)
                .absolute()
                .bottom(px(2.))
                .inset_e(px(2.))
                .size(px(14.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(
                    div()
                        .size(px(7.))
                        .rounded_full()
                        .bg(rgb(self.theme.palette[4])),
                )
                .on_click(cx.listener(move |_, _, _, cx| {
                    // The row under the dot opens its agent on click.
                    cx.stop_propagation();
                    AgentRead::set(cx, &target, true);
                })),
        )
    }
}
