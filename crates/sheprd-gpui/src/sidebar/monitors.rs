//! A workspace row's pulse while a chat in it runs a monitor: the mark the
//! chat rail's Monitors section shows (`chat::view::rail::activity`), in
//! the row's status slot. A chat's agent reports itself idle once its turn
//! ends, however long its monitors watch, so the pulse takes the slot from
//! a settled status only; working, waiting, finished, closing and closed
//! marks keep it.

use crate::config::{FontConfig, Theme};
use crate::core_terminals::Host;
use crate::direction::Logical;
use crate::i18n::fl;
use crate::session_model::Sessions;
use crate::{SheprdWindow, browser::scope};
use gpui::{prelude::*, *};
use sheprd_backend::TerminalId;
use sheprd_chat_protocol::{ActivityKind, Status, Transcript};
use sheprd_client::protocol::AgentStatus;
use sheprd_session::Keeper;
use std::collections::HashMap;

/// How many monitors `transcript`'s chat runs while its agent is up to say
/// when they end: none once it exited or failed, as `still_running` counts.
pub(super) fn running(transcript: &Transcript) -> usize {
    if !matches!(transcript.status, Status::Idle | Status::Working) {
        return 0;
    }
    transcript
        .activities
        .iter()
        .filter(|activity| activity.kind == ActivityKind::Monitor && activity.is_running())
        .count()
}

/// The monitors a row's pulse counts: `running`, while its status slot would
/// otherwise show only a settled status, else none.
pub(super) fn shown(running: usize, status: AgentStatus, removing: bool, closed: bool) -> usize {
    let settled = matches!(status, AgentStatus::Idle | AgentStatus::Unknown);
    if settled && !removing && !closed {
        running
    } else {
        0
    }
}

/// The monitors each workspace of `sessions` runs, by the workspace's id.
/// `chats` holds the key and running monitors of each chat that runs one;
/// a Herdr 1 chat is keyed by its pane, which only the window's selected
/// host (`herdr_1`) names, and a herdr-core chat by its host-scoped key.
fn by_workspace<'a>(
    sessions: &'a Sessions,
    (herdr_1, host): (bool, &Host),
    chats: &[(&str, usize)],
) -> HashMap<&'a str, usize> {
    let mut found = HashMap::new();
    if chats.is_empty() {
        return found;
    }
    let running = |key: &str| {
        chats
            .iter()
            .find(|(chat, _)| *chat == key)
            .map_or(0, |(_, count)| *count)
    };
    for (keeper, session) in sessions.keyed() {
        for agent in &session.agents {
            let count = match keeper {
                Keeper::Herdr1 if herdr_1 => running(&agent.pane),
                Keeper::Herdr1 => 0,
                Keeper::App => TerminalId::new(agent.pane.as_str()).map_or(0, |terminal| {
                    running(&crate::chat::core_pane::key_on(host, &terminal))
                }),
            };
            if count > 0 {
                *found.entry(agent.workspace.as_str()).or_default() += count;
            }
        }
    }
    found
}

impl SheprdWindow {
    /// Each attached chat that currently runs at least one monitor, keyed by
    /// pane id and sorted so pane reordering in `reconcile_within` never
    /// registers as a change. Empty (no allocation) when no monitor runs.
    pub(crate) fn running_monitor_counts(&self) -> Vec<(String, usize)> {
        let mut counts: Vec<(String, usize)> = self
            .chats
            .panes()
            .filter_map(|chat| {
                let count = running(chat.session.transcript());
                (count > 0).then(|| (chat.target.pane_id.clone(), count))
            })
            .collect();
        counts.sort_unstable();
        counts
    }

    /// The monitors the chats this window attaches to run in each workspace
    /// of `sessions`, the host at `index`'s. Only a running chat's key is
    /// built, so a window with no monitor running walks no agent.
    pub(super) fn monitored_workspaces<'a>(
        &self,
        index: usize,
        sessions: &'a Sessions,
    ) -> HashMap<&'a str, usize> {
        let chats: Vec<(&str, usize)> = self
            .chats
            .panes()
            .filter_map(|chat| {
                let count = running(chat.session.transcript());
                (count > 0).then_some((chat.target.pane_id.as_str(), count))
            })
            .collect();
        let Some(endpoint) = self.endpoints.get(index) else {
            return HashMap::new();
        };
        let host = Host::of(&scope(endpoint));
        by_workspace(sessions, (index == self.selected_endpoint, &host), &chats)
    }
}

/// The pulse, `icon` across, centered in a status slot `width` wide and
/// placed as a status dot is on a line `line` tall. An icon wider than the
/// slot spills evenly into the gaps beside it.
fn mark(key: &str, count: usize, (width, icon, line): (f32, f32, f32), theme: &Theme) -> Div {
    let hint: SharedString = fl!("sidebar-monitors-running", count = count).into();
    let (foreground, surface) = (theme.foreground, theme.surface);
    let accent = crate::menu::accent(theme);
    let selector = format!("monitor-{key}");
    div()
        .w(px(width))
        .h(px(width))
        .mt(px((line - width) / 2.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .id(SharedString::from(selector.clone()))
                .debug_selector(move || selector.clone())
                .role(Role::Image)
                .aria_label(hint.clone())
                .flex_none()
                .child(svg().path(PULSE).size(px(icon)).text_color(accent))
                .tooltip(move |_, cx| {
                    cx.new(|_| crate::menu::SettingsHint {
                        text: hint.clone(),
                        foreground,
                        surface,
                    })
                    .into()
                }),
        )
}

/// The pulse badging a Superset row's icon slot at its top right corner,
/// `diameter` across, where its status dot would sit.
pub(super) fn corner(key: &str, count: usize, diameter: f32, theme: &Theme) -> Div {
    div()
        .absolute()
        .top_0()
        .inset_e(px(0.))
        .size(px(diameter + 2.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(rgb(theme.sidebar_background()))
        .child(mark(key, count, (diameter, diameter, diameter), theme))
}

/// The pulse at `font`, for a slot `width` wide. A waveform as narrow as a
/// dot's slot is a smudge, so it takes at least most of a line's height, as
/// the drawn status sets do.
pub(super) fn slot(key: &str, count: usize, width: f32, font: &FontConfig, theme: &Theme) -> Div {
    let line = super::line_height(font);
    let icon = width.max((line * 0.7).round());
    mark(key, count, (width, icon, line), theme)
}

/// The rail's Monitors icon.
const PULSE: &str = "icons/pulse.svg";

#[cfg(test)]
mod tests;
