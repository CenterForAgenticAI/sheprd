//! Ordering, visibility, and drag-and-drop payload for chat right-sidebar
//! sections. Built-in sections use fixed keys (`main_ci`, `pull_requests`, `plan`,
//! `subagents`, `shells`, `monitors`, `tasks`, `changed`), and agent-authored
//! panels use `agent:<id>`.

use crate::{
    chat::rail_folds::RailSection,
    config::{Theme, corners},
};
use gpui::{prelude::*, *};

/// Stable section key for a built-in [`RailSection`].
pub(super) fn section_key(section: RailSection) -> &'static str {
    match section {
        RailSection::MainCi => "main_ci",
        RailSection::Shared => "shared",
        RailSection::PullRequests => "pull_requests",
        RailSection::Automations => "automations",
        RailSection::Plan => "plan",
        RailSection::Subagents => "subagents",
        RailSection::Shells => "shells",
        RailSection::Monitors => "monitors",
        RailSection::Tasks => "tasks",
        RailSection::Changed => "changed",
        // Kept from before review services: saved rail orders name it.
        #[cfg(feature = "reviews")]
        RailSection::Reviews => "greptile",
    }
}

/// Stable section key for a worktree-scoped panel `id`.
pub(super) fn worktree_panel_key(id: &str) -> String {
    format!("worktree:{id}")
}

/// Stable section key for an agent-authored panel `id`.
pub(super) fn agent_panel_key(id: &str) -> String {
    format!("agent:{id}")
}

/// Visibility toggle group key in the `Sections` customize panel.
pub(super) fn visibility_group(key: &str) -> &str {
    if key.starts_with("worktree:") {
        "worktree"
    } else if key.starts_with("agent:") {
        "agent"
    } else {
        key
    }
}

/// Default vertical rank matching Sheprd's canonical rail order:
/// CI on the default branch -> Pull requests -> Review issues -> Worktree
/// panels -> Automations -> Agent panels -> Plan -> Work (Subagents, Shells,
/// Monitors, Tasks) -> Changed -> Shared here.
pub(super) fn default_rank(key: &str) -> usize {
    match key {
        "main_ci" => 0,
        "pull_requests" => 1,
        "greptile" => 2,
        other if other.starts_with("worktree:") => 3,
        "automations" => 4,
        other if other.starts_with("agent:") => 5,
        "plan" => 6,
        "subagents" => 7,
        "shells" => 8,
        "monitors" => 9,
        "tasks" => 10,
        "changed" => 11,
        "shared" => 12,
        _ => 13,
    }
}

/// Effective sort key for `key` given the user's persisted `order`.
/// Any key absent from `order` falls into its default slot relative to known keys.
pub(super) fn sort_position(
    order: &[String],
    key: &str,
    original_index: usize,
) -> (usize, usize, usize) {
    if let Some(pos) = order.iter().position(|entry| entry == key) {
        (0, pos, original_index)
    } else {
        (1, default_rank(key), original_index)
    }
}

/// Moves `dragged` directly before `target` (or to the end when `target` is
/// `None`) within `order`, seeding `order` with `present` keys in their current
/// visual order first so relative positions stay stable.
pub(super) fn reorder(
    order: &mut Vec<String>,
    present: &[String],
    dragged: &str,
    target: Option<&str>,
) -> bool {
    if target == Some(dragged) {
        return false;
    }
    // Ensure every currently rendered section key is represented in `order`
    // in its current displayed order before moving `dragged`, so newly seen
    // sections do not jump ahead of previously ordered ones.
    for key in present {
        if !order.iter().any(|existing| existing == key) {
            order.push(key.clone());
        }
    }
    let Some(from) = order.iter().position(|existing| existing == dragged) else {
        return false;
    };
    let moved = order.remove(from);
    match target {
        Some(target_key) => {
            if let Some(to) = order.iter().position(|existing| existing == target_key) {
                order.insert(to, moved);
            } else {
                order.push(moved);
            }
        }
        None => order.push(moved),
    }
    true
}

/// Whether `key` is hidden by the user's `hidden` list.
pub(super) fn is_hidden(hidden: &[String], key: &str) -> bool {
    let group = visibility_group(key);
    hidden.iter().any(|entry| entry == key || entry == group)
}

/// Toggles visibility of `group_key` inside `hidden`.
pub(super) fn toggle_hidden(hidden: &mut Vec<String>, group_key: &str) {
    if let Some(pos) = hidden.iter().position(|entry| entry == group_key) {
        hidden.remove(pos);
    } else {
        hidden.push(group_key.to_owned());
    }
}

/// Drag payload carried when the user drags a rail section title to reorder it.
#[derive(Clone, Debug)]
pub(super) struct RailSectionDrag {
    pub(super) pane_id: String,
    pub(super) key: String,
    pub(super) title: String,
    pub(super) bg: u32,
    pub(super) fg: u32,
    pub(super) accent: u32,
}

impl RailSectionDrag {
    pub(super) fn new(pane_id: &str, key: String, title: String, theme: &Theme) -> Self {
        Self {
            pane_id: pane_id.to_owned(),
            key,
            title,
            bg: theme.surface,
            fg: theme.foreground,
            accent: theme.primary(),
        }
    }
}

/// Floating pill drawn under the cursor while dragging a section title.
pub(super) struct DragPreview {
    title: String,
    bg: u32,
    fg: u32,
    accent: u32,
}

impl DragPreview {
    pub(super) fn from_drag(drag: &RailSectionDrag) -> Self {
        Self {
            title: drag.title.clone(),
            bg: drag.bg,
            fg: drag.fg,
            accent: drag.accent,
        }
    }
}

impl Render for DragPreview {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(10.))
            .py(px(5.))
            .rounded(px(corners::CONTROL))
            .bg(rgb(self.bg))
            .border_1()
            .border_color(rgb(self.accent))
            .shadow_md()
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(self.fg))
            .child(
                div()
                    .w(px(3.))
                    .h(px(11.))
                    .rounded_full()
                    .bg(rgb(self.accent)),
            )
            .child(self.title.clone())
    }
}
