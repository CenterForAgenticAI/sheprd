//! Entries on a timeline: a gutter down the left marks each entry, with an
//! avatar where the speaker changes and a dot colored by state for the
//! agent's thoughts, tool calls, and notices. The line through the gutter
//! breaks at each turn's summary. The composer is one card, filled a
//! shade off the background with no border, its settings along the foot.

use super::{
    super::{Hues, agent_icon, automatic::update_color},
    ChatLayout, ComposerParts, Look, Row, Side, sender_of, side, summary_row,
};
use crate::{
    chat::updates::UpdateLine,
    config::{Theme, corners},
    notifications::safe_text,
    roles::Badge,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{Entry, EntryKind, NoticeLevel, Role, ToolStatus};

/// Width of the timeline's gutter, and the size of an avatar in it.
const GUTTER: f32 = 22.;
/// Space above each entry, which the gutter's line spans.
const SPACING: f32 = 8.;

pub(super) struct Timeline;

impl ChatLayout for Timeline {
    fn row(&self, row: Row<'_>, look: &Look<'_>) -> AnyElement {
        let Some(this_side) = row.side() else {
            return summary_row(row, look, SPACING + 4.);
        };
        let speaker = row.speaker();
        let id = row.entry.id.0;
        let theme = look.theme;
        let line = rgb(crate::config::mix(theme.background, theme.foreground, 22));
        // The reply right under an update's line goes on from it unmarked.
        let answer = row.answers_update();
        let speaker = speaker && !answer;
        let mark = match row.update {
            Some(update) => Some(update_mark(id, update, theme)),
            None if answer && matches!(row.entry.kind, EntryKind::Agent { .. }) => None,
            None => Some(mark(row.entry, speaker, (row.agent, row.role), look)),
        };
        let gutter = div()
            .flex_none()
            .w(px(GUTTER))
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .w(px(1.))
                    .h(px(if answer { 0. } else { SPACING }))
                    .when(row.previous.is_some(), |segment| segment.bg(line)),
            )
            .children(mark)
            .child(
                div()
                    .flex_1()
                    .w(px(1.))
                    .when(row.next.is_some(), |segment| segment.bg(line)),
            );
        let selector = row.speaker_selector();
        let color = row.sender().map(|sender| sender.color(theme));
        let label = (speaker && row.update.is_none()).then(|| {
            let name = match this_side {
                Side::User => row.user_name(),
                Side::Agent => safe_text(row.role.map_or(row.agent, |role| &role.name), 80),
            };
            // Under a role's name, the agent that acts in it.
            let role = row.role.filter(|_| this_side == Side::Agent);
            let color = color.or_else(|| role.map(|role| Badge::from(role).text(theme)));
            let agent = role.map(|_| {
                div()
                    .flex_none()
                    .font_weight(FontWeight::NORMAL)
                    .text_color(rgb(theme.muted))
                    .child(format!("\u{b7} {}", safe_text(row.agent, 80)))
            });
            let speaker_name = div()
                .debug_selector(move || selector.clone())
                .min_w_0()
                .flex()
                .gap(px(5.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .when_some(color, |name, color| name.text_color(rgb(color)))
                        .child(name),
                )
                .children(agent);
            let time = (this_side == Side::User)
                .then(|| row.time_label(look))
                .flatten();
            div()
                .min_h(px(GUTTER))
                .flex()
                .items_center()
                .gap(px(6.))
                .min_w_0()
                .child(speaker_name)
                .when_some(time, |row, time| row.child(div().flex_1()).child(time))
        });
        look.column(
            div()
                .id(("chat-entry", row.entry.id.0))
                .flex()
                .px(px(12.))
                .min_w_0()
                .child(gutter)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .pl(px(10.))
                        .pt(px(if answer { 0. } else { SPACING }))
                        .pb(px(2.))
                        .children(label)
                        .child(row.content),
                ),
        )
        .into_any_element()
    }

    fn places_updates(&self) -> bool {
        true
    }

    fn dates_prompts(&self) -> bool {
        true
    }

    fn inset(&self, _look: &Look<'_>) -> f32 {
        12. + GUTTER + 10.
    }

    fn composer(&self, parts: ComposerParts, look: &Look<'_>) -> Div {
        let theme = look.theme;
        div()
            .flex()
            .flex_col()
            .rounded(px(corners::PANEL))
            .bg(rgb(crate::config::mix(
                theme.background,
                theme.foreground,
                5,
            )))
            .when_some(parts.edge, |card, edge| {
                card.border_1().border_color(rgb(edge))
            })
            .children(parts.chips)
            .child(parts.draft.px(px(14.)).pt(px(12.)).pb(px(8.)))
            .child(
                super::composer_foot(
                    parts.attach,
                    parts.drafts,
                    parts.settings,
                    parts.usage,
                    parts.send,
                )
                .px(px(10.))
                .pb(px(10.)),
            )
    }
}

/// An update's mark: what its news comes to, on a wash of its color.
fn update_mark(id: u64, update: &UpdateLine, theme: &Theme) -> Div {
    let color = update_color(update, theme);
    div()
        .debug_selector(move || format!("chat-avatar-{id}"))
        .flex_none()
        .size(px(GUTTER))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(rgb(crate::config::mix(theme.background, color, 16)))
        .child(
            svg()
                .path(update.icon())
                .size(px(12.))
                .text_color(rgb(color)),
        )
}

/// The gutter's mark for an entry: an avatar where the speaker changes,
/// else a dot colored by the entry's state.
fn mark(
    entry: &Entry,
    speaker: bool,
    (agent, role): (&str, Option<&Role>),
    look: &Look<'_>,
) -> Div {
    let theme = look.theme;
    let hues = Hues::of(theme);
    let sender = sender_of(&entry.kind);
    if speaker
        && side(&entry.kind) == Some(Side::Agent)
        && let Some(role) = role
    {
        let id = entry.id.0;
        return Badge::from(role)
            .element(GUTTER)
            .debug_selector(move || format!("chat-avatar-{id}"));
    }
    if speaker {
        let (icon, fill, ink) = match (sender, side(&entry.kind)) {
            (Some(sender), _) => (
                sender.icon(),
                sender.wash(theme, theme.background),
                sender.color(theme),
            ),
            (None, Some(Side::User)) => {
                ("icons/user.svg", theme.active, theme.text_on(theme.active))
            }
            _ => (
                agent_icon(agent),
                theme.surface,
                theme.text_on(theme.surface),
            ),
        };
        let id = entry.id.0;
        return div()
            .debug_selector(move || format!("chat-avatar-{id}"))
            .flex_none()
            .size(px(GUTTER))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(fill))
            .child(svg().path(icon).size(px(12.)).text_color(rgb(ink)));
    }
    let (color, filled) = match &entry.kind {
        EntryKind::Tool(tool) => match tool.status {
            ToolStatus::Pending => (theme.muted, false),
            ToolStatus::InProgress => (hues.yellow, false),
            ToolStatus::Completed => (hues.green, true),
            ToolStatus::Failed => (hues.red, true),
        },
        EntryKind::Notice { level, .. } => match level {
            NoticeLevel::Info => (theme.subtext(), false),
            NoticeLevel::Warning => (hues.yellow, true),
            NoticeLevel::Error => (hues.red, true),
        },
        _ => (theme.muted, false),
    };
    // A row as tall as a line of text, so the dot sits beside the first.
    let id = entry.id.0;
    div()
        .debug_selector(move || format!("chat-dot-{id}"))
        .flex_none()
        .h(px(look.text * 1.5))
        .flex()
        .items_center()
        .child(
            div()
                .size(px(8.))
                .rounded_full()
                .border_2()
                .border_color(rgb(color))
                .bg(rgb(if filled { color } else { theme.background })),
        )
}
