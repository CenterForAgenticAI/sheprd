//! What stands for an agent in its row: its logo beside its name, and the
//! badge of the role it acts in, as tall as the row's two lines.

use super::{RowKind, line_height, scaled};
use crate::{
    config::FontConfig,
    direction::Logical,
    roles::{AgentMark, Badge},
};
use gpui::{prelude::*, *};

/// A role's badge beside two lines of text, before scaling.
const ROLE: f32 = 24.;

/// An agent's icon and the room it takes before the name beside it.
pub(super) fn agent_icon_size(font: &FontConfig) -> (f32, f32) {
    (scaled(font, 12.), scaled(font, 16.))
}

pub(super) fn agent_mark(
    key: &str,
    icon: AgentMark,
    size: f32,
    color: u32,
    font: &FontConfig,
) -> Div {
    div()
        .debug_selector(|| format!("agent-icon-{key}"))
        .absolute()
        .inset_s(px(0.))
        .top(px((line_height(font) - size) / 2.))
        .size(px(size))
        .child(icon.element(size, color))
}

/// The badge that takes a column of its own in a `tall` row, and its size:
/// a one-line row draws it in place of the agent's logo.
pub(super) fn role_column(kind: RowKind, tall: bool, font: &FontConfig) -> Option<(Badge, f32)> {
    match kind {
        RowKind::Agent(mark) if tall => {
            let size = scaled(font, ROLE).min(line_height(font) * 2.);
            mark.role.map(|badge| (badge, size))
        }
        _ => None,
    }
}

pub(super) fn role_slot(key: &str, badge: Badge, size: f32, font: &FontConfig) -> Div {
    badge
        .element(size)
        .debug_selector(|| format!("agent-role-{key}"))
        .mt(px((line_height(font) * 2. - size) / 2.))
}
