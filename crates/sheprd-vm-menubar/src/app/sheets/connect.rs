//! The sheet that makes a key for one agent.

use super::{Agent, Field, Sheet, words};
use crate::app::{shell::AppView, theme::Palette, widgets::segments};
use gpui::{AnyElement, Context, Window, div, prelude::*};

pub(super) const AGENTS: [(Agent, &str); 4] = [
    (Agent::ClaudeCode, "Claude Code"),
    (Agent::Codex, "Codex"),
    (Agent::Cursor, "Cursor"),
    (Agent::Other, "Other"),
];

impl AppView {
    pub(super) fn connect_form(
        &self,
        agent: Agent,
        name: &Field,
        colors: &Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let view = cx.entity().downgrade();
        let mut form = vec![
            words(
                "This makes a key for one agent, which you can revoke, and copies a prompt with it. Paste that into the agent and it sets itself up. For an app that cannot, copy the settings and paste them yourself. The key is copied only this once.",
                colors,
            )
            .into_any_element(),
            div()
                .flex()
                .child(segments(
                    "agent",
                    &AGENTS,
                    agent,
                    colors,
                    move |choice, window, cx| {
                        let _ = view.update(cx, |view, cx| view.choose_agent(choice, window, cx));
                    },
                ))
                .into_any_element(),
        ];
        if agent == Agent::Other {
            form.push(self.name_field("Agent", name, None, colors, cx));
        }
        form
    }

    fn choose_agent(&mut self, choice: Agent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Sheet::Connect { agent, name }) = &mut self.sheet {
            *agent = choice;
            if choice == Agent::Other {
                name.input.update(cx, |input, cx| input.focus(window, cx));
            }
            cx.notify();
        }
    }
}
