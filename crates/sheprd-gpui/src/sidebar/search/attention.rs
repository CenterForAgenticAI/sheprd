//! The same two reasons as a phone's workspace badge. Count only rows this
//! window can open. A host fold hides its workspaces, never its requests.
use super::{Hit, Kind, Target};
use crate::{
    SheprdWindow,
    i18n::fl,
    sidebar::{agents::listed::Listed, line_height, scaled},
};
use gpui::{prelude::*, *};
use sheprd_client::protocol::AgentStatus;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::sidebar) enum Scope {
    All,
    Host(String),
}

#[derive(Default)]
pub(in crate::sidebar) struct Attention {
    pub(in crate::sidebar) counts: Vec<usize>,
    pub(in crate::sidebar) hits: Vec<Hit>,
}

impl SheprdWindow {
    /// A single pass for both pinned and scrolling headers. Build titles
    /// and navigation targets only while someone is looking at the filter.
    pub(in crate::sidebar) fn sidebar_attention(&self, cx: &App) -> Attention {
        let mut attention = Attention {
            counts: vec![0; self.endpoints.len()],
            ..Attention::default()
        };
        let mut replies = Vec::new();
        for (index, live) in self.listed_lives() {
            let endpoint = &self.endpoints[index];
            let include = match &self.sidebar_search.attention {
                None => false,
                Some(Scope::All) => true,
                Some(Scope::Host(id)) => id == &endpoint.id,
            };
            let has_marks = self.agent_read.has_attention(&endpoint.id);
            let mut visit = |agent: Listed<'_>| {
                let key = if has_marks {
                    self.read_agent(index, &agent).map(|agent| agent.key)
                } else {
                    None
                };
                let reported = agent.status() == AgentStatus::Blocked
                    || key
                        .as_ref()
                        .is_some_and(|key| self.agent_read.requests_input(&endpoint.id, key));
                // An attached chat knows about a question or its answer
                // before the next read-mark exchange with the host.
                let request = self
                    .listed_chat_pane(index, &agent)
                    .filter(|chat| {
                        chat.attached() && matches!(chat.input(), crate::chat::ChatInput::Composer)
                    })
                    .map_or(reported, |chat| {
                        chat.session.transcript().standing().needs_user()
                    });
                if !request
                    && !key
                        .as_ref()
                        .is_some_and(|key| self.agent_read.active_reply(&endpoint.id, key))
                {
                    return;
                }
                attention.counts[index] += 1;
                if !include {
                    return;
                }
                let text = self
                    .listed_pane_name(&agent, cx)
                    .or_else(|| {
                        super::sessions::agent_titles(&agent)
                            .first()
                            .map(|title| (*title).to_owned())
                    })
                    .unwrap_or_else(|| agent.name().to_owned());
                let context = [
                    Some(endpoint.label.as_str()),
                    agent.place().map(|(space, _)| space),
                    Some(agent.name()),
                ]
                .into_iter()
                .flatten()
                .filter(|s| !s.is_empty() && *s != text)
                .collect::<Vec<_>>()
                .join(" · ");
                let hit = Hit {
                    kind: if request { Kind::Request } else { Kind::Unread },
                    target: Target::Session {
                        endpoint: endpoint.id.clone(),
                        target: agent.target(),
                    },
                    text,
                    range: 0..0,
                    context,
                    status: Some(if request {
                        AgentStatus::Blocked
                    } else {
                        agent.status()
                    }),
                };
                if request {
                    attention.hits.push(hit);
                } else {
                    replies.push(hit);
                }
            };
            if let Some(snapshot) = live
                .snapshot
                .as_deref()
                .filter(|_| live.status.is_connected())
            {
                // Not the panel's rows: a plugin's view may leave out an
                // agent that waits, and its pane still opens.
                for agent in &snapshot.agents {
                    visit(Listed::Herdr1 { agent, snapshot });
                }
            }
            if let Some(core) = self.listed_core_agents(index).filter(|core| core.answers) {
                for agent in core.agents {
                    visit(Listed::Core(agent));
                }
            }
        }
        attention.hits.append(&mut replies);
        attention
    }

    pub(in crate::sidebar) fn attention_filter(
        &self,
        counts: &[usize],
        searchable: bool,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let scope = self.sidebar_search.attention.clone().unwrap_or(Scope::All);
        let count = match &scope {
            Scope::All => counts.iter().sum(),
            Scope::Host(id) => self
                .endpoints
                .iter()
                .position(|e| e.id == *id)
                .map_or(0, |i| counts[i]),
        };
        if self.sidebar_search.attention.is_none()
            && (count == 0 || (searchable && self.sidebar_search.query().is_some()))
        {
            return None;
        }
        let (_, pill) = self.attention_pill(count, scope, "filter-", cx);
        Some(
            div()
                .flex_none()
                .flex()
                .px(px(8.))
                .py(px(3.))
                .overflow_hidden()
                // Without a Spaces field the filter itself receives the
                // result keys, so they never reach the terminal behind it.
                .when(
                    !searchable && self.sidebar_search.attention.is_some(),
                    |row| {
                        row.track_focus(&self.sidebar_search.focus(cx))
                            .on_key_down(cx.listener(Self::sidebar_search_key))
                    },
                )
                .child(pill),
        )
    }

    fn toggle_attention(&mut self, scope: Scope, window: &mut Window, cx: &mut Context<Self>) {
        let search = &mut self.sidebar_search;
        search.attention = if search.attention.as_ref() == Some(&scope) {
            None
        } else {
            Some(scope)
        };
        search.selected = 0;
        search.scroll.scroll_to_item(0);
        if search.attention.is_some() {
            window.focus(&search.focus(cx), cx);
        } else {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    pub(in crate::sidebar) fn attention_pill(
        &self,
        count: usize,
        scope: Scope,
        prefix: &'static str,
        cx: &mut Context<Self>,
    ) -> (f32, Stateful<Div>) {
        let font = &self.config.sidebar;
        let size = (font.size * 0.85).round();
        let host = match &scope {
            Scope::Host(host) => Some(host.as_str()),
            Scope::All => None,
        };
        let id = format!("{prefix}sidebar-attention-{}", host.unwrap_or("all"));
        let active = self.sidebar_search.attention.as_ref() == Some(&scope);
        let label = fl!("palette-deck-chip-needs-you-count", count = count);
        let caption = if active {
            let name = host
                .and_then(|id| self.endpoints.iter().find(|e| e.id == id))
                .map(|e| format!(" · {}", e.label))
                .unwrap_or_default();
            format!("×  {label}{name}")
        } else if host.is_some() {
            count.to_string()
        } else {
            label.clone()
        };
        let height = line_height(font);
        let width = (size * 0.72 * caption.chars().count() as f32 + scaled(font, 10.)).max(height);
        let fill = self.theme.palette[1];
        let ink = self.theme.text_on(fill);
        let hint = SharedString::from(label.clone());
        let (foreground, surface) = (self.theme.foreground, self.theme.surface);
        let button = div()
            .id(SharedString::from(id.clone()))
            .debug_selector(move || id.clone());
        let pill = self
            .sidebar_button(button, label)
            .flex_none()
            .h(px(height))
            .rounded_full()
            .bg(rgb(fill))
            .text_color(rgb(ink))
            .text_size(px(size))
            .font_weight(FontWeight::SEMIBOLD)
            .when(host.is_some() && !active, |d| d.w(px(width)))
            .px(px(scaled(font, 5.)))
            .truncate()
            .text_center()
            .cursor_pointer()
            .hover(|s| s.opacity(0.83))
            .tooltip(move |_, cx| {
                cx.new(|_| crate::usage::Hint {
                    text: hint.clone(),
                    foreground,
                    surface,
                })
                .into()
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.toggle_attention(scope.clone(), window, cx);
            }))
            .child(caption);
        (width, pill)
    }
}
