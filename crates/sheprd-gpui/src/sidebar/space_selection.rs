//! Picking several spaces in the sidebar, as a file list does: Cmd (Ctrl
//! elsewhere) adds or drops a space, Shift takes every listed space from the
//! anchor to the one clicked, and a plain click goes back to focusing one.
//! A right-click on a picked space opens the automations that run once per
//! space (`for_each = "space"`) for every space picked
//! (`menu::space_automations`). Picking never moves focus, so the terminal
//! keeps the keyboard; a plain click, a run, or the menu's Clear Selection
//! ends it.

use crate::SheprdWindow;
use gpui::{prelude::*, *};

#[cfg(test)]
mod tests;

/// The spaces picked on one host, by workspace id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SpaceSelection {
    /// The endpoint the picked spaces are on: a pick on another host starts
    /// over there.
    endpoint: Option<String>,
    /// In the order they were picked; [`Self::listed`] gives sidebar order.
    ids: Vec<String>,
    /// Where the next Shift-click's range starts.
    anchor: Option<String>,
}

/// What a click on a space row does with its modifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pick {
    /// No modifier: focus the space, as before.
    Plain,
    /// Cmd (Ctrl): add the space, or drop it.
    Toggle,
    /// Shift: every listed space from the anchor to this one.
    Range,
}

impl Pick {
    pub(crate) fn of(modifiers: &Modifiers) -> Self {
        if modifiers.shift {
            Self::Range
        } else if crate::keymap::secondary(modifiers) {
            Self::Toggle
        } else {
            Self::Plain
        }
    }
}

impl SpaceSelection {
    pub(crate) fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    pub(crate) fn endpoint(&self) -> Option<&str> {
        self.endpoint.as_deref()
    }

    /// Whether the space `id` of `endpoint` is picked.
    pub(crate) fn contains(&self, endpoint: &str, id: &str) -> bool {
        self.endpoint.as_deref() == Some(endpoint) && self.ids.iter().any(|picked| picked == id)
    }

    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    /// A fresh pick on `endpoint`, keeping what is picked there already.
    /// The first pick takes the focused space with it, as a file list's
    /// first Cmd-click keeps the selected file.
    fn begin(&mut self, endpoint: &str, focused: Option<&str>, id: &str) {
        if self.endpoint.as_deref() == Some(endpoint) && !self.ids.is_empty() {
            return;
        }
        *self = Self {
            endpoint: Some(endpoint.to_owned()),
            ids: focused
                .filter(|focused| *focused != id)
                .map(str::to_owned)
                .into_iter()
                .collect(),
            anchor: focused.map(str::to_owned),
        };
    }

    /// Cmd-click on `id`: picks it, or drops it when picked.
    pub(crate) fn toggle(&mut self, endpoint: &str, focused: Option<&str>, id: &str) {
        self.begin(endpoint, focused, id);
        if let Some(at) = self.ids.iter().position(|picked| picked == id) {
            self.ids.remove(at);
        } else {
            self.ids.push(id.to_owned());
        }
        self.anchor = Some(id.to_owned());
        if self.ids.is_empty() {
            self.clear();
        }
    }

    /// Shift-click on `id`: every space of `listed` (the host's rows in
    /// sidebar order) from the anchor, else the focused space, to `id`.
    pub(crate) fn extend(
        &mut self,
        endpoint: &str,
        listed: &[String],
        focused: Option<&str>,
        id: &str,
    ) {
        let anchor = self
            .anchor
            .clone()
            .filter(|_| self.endpoint.as_deref() == Some(endpoint))
            .or_else(|| focused.map(str::to_owned));
        let at = |wanted: &str| listed.iter().position(|listed| listed == wanted);
        let ids = match (anchor.as_deref().and_then(at), at(id)) {
            (Some(from), Some(to)) => listed[from.min(to)..=from.max(to)].to_vec(),
            _ => vec![id.to_owned()],
        };
        *self = Self {
            endpoint: Some(endpoint.to_owned()),
            ids,
            anchor: anchor.or_else(|| Some(id.to_owned())),
        };
    }

    /// The picked ids in `listed`'s order, dropping any no longer listed.
    pub(crate) fn listed(&self, listed: &[String]) -> Vec<String> {
        listed
            .iter()
            .filter(|id| self.ids.contains(id))
            .cloned()
            .collect()
    }
}

impl SheprdWindow {
    /// A click on the space `id` of `endpoint`: with Cmd or Shift it picks
    /// and returns true, leaving focus where it is; a plain click ends any
    /// pick and returns false, for the row to focus the space as before.
    pub(crate) fn pick_space(
        &mut self,
        endpoint: &str,
        id: &str,
        modifiers: &Modifiers,
        cx: &mut Context<Self>,
    ) -> bool {
        let pick = Pick::of(modifiers);
        let Some(index) = self.endpoints.iter().position(|host| host.id == endpoint) else {
            return false;
        };
        if pick == Pick::Plain {
            if !self.space_selection.is_empty() {
                self.space_selection.clear();
                cx.notify();
            }
            return false;
        }
        let focused = self.front_space(index, cx);
        match pick {
            Pick::Toggle => self
                .space_selection
                .toggle(endpoint, focused.as_deref(), id),
            Pick::Range | Pick::Plain => {
                let listed = self.listed_spaces(index, cx);
                self.space_selection
                    .extend(endpoint, &listed, focused.as_deref(), id);
            }
        }
        cx.notify();
        true
    }

    /// The space ids the sidebar lists for host `index`, top to bottom.
    pub(crate) fn listed_spaces(&self, index: usize, cx: &App) -> Vec<String> {
        self.sidebar_workspaces(cx)
            .into_iter()
            .filter(|(host, _)| *host == index)
            .map(|(_, id)| id)
            .collect()
    }

    /// The space shown focused on host `index`: only the selected host's.
    fn front_space(&self, index: usize, cx: &App) -> Option<String> {
        if index != self.selected_endpoint {
            return None;
        }
        if let Some(kept) = self.kept_in_front() {
            return Some(kept.to_owned());
        }
        self.sidebar_sessions(index, cx).merged().focused.clone()
    }
}

/// The bar a picked space's row carries on its leading edge, over the row's
/// hover wash, so a pick reads apart from the focused row and from hover.
pub(crate) fn picked_mark(endpoint: &str, id: &str, color: u32) -> impl IntoElement {
    let selector = format!("space-picked-{endpoint}-{id}");
    div()
        .debug_selector(move || selector)
        .absolute()
        .left_0()
        .top(px(3.))
        .bottom(px(3.))
        .w(px(3.))
        .rounded(px(1.5))
        .bg(rgb(color))
}
