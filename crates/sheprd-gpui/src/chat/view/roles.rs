//! Where a role shows in the conversation: the name and badge over what the
//! agent said in it, and a line where the person switched roles.

use super::super::chats::ChatPane;
use crate::{SheprdWindow, i18n::fl, notifications::safe_text, roles::Badge};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{Entry, EntryKind, Role, Roles};

/// The role the entry at `index` belongs to: that of the prompt it answers.
/// A role picked while a turn runs reaches the agent with the next prompt,
/// so what the turn still says is not said in it.
pub(super) fn acting<'a>(roles: &'a Roles, entries: &[Entry], index: usize) -> Option<&'a Role> {
    let entries = entries.get(..=index)?;
    let prompt = entries
        .iter()
        .rfind(|entry| matches!(entry.kind, EntryKind::User { .. }));
    roles.at(prompt.or(entries.last())?.id)
}

/// The switch shown over the prompt at `index`: the role that takes over
/// there, and the one it replaced. The role a conversation starts in is no
/// switch.
fn switched<'a>(
    roles: &'a Roles,
    entries: &[Entry],
    index: usize,
) -> Option<(Option<&'a Role>, Option<&'a Role>)> {
    let prompt = matches!(entries.get(index)?.kind, EntryKind::User { .. });
    let before = index.checked_sub(1).filter(|_| prompt)?;
    let (now, was) = (
        acting(roles, entries, index),
        acting(roles, entries, before),
    );
    (now != was).then_some((now, was))
}

impl SheprdWindow {
    /// `row` of `entry`, under a line naming the role that takes over there.
    pub(super) fn with_chat_role(
        &self,
        chat: &ChatPane,
        index: usize,
        entry: &Entry,
        row: AnyElement,
    ) -> AnyElement {
        let transcript = chat.session.transcript();
        let roles = transcript.roles.as_ref();
        let Some((now, was)) = roles.and_then(|r| switched(r, &transcript.entries, index)) else {
            return row;
        };
        let theme = &self.theme;
        let name = |role: &Role| safe_text(&role.name, 80);
        let text = match (now, was) {
            (Some(now), Some(was)) => fl!("role-now-was", now = name(now), was = name(was)),
            (Some(now), None) => fl!("role-now", now = name(now)),
            (None, Some(was)) => fl!("role-ended", was = name(was)),
            (None, None) => return row,
        };
        let rule = || div().flex_1().h(px(1.)).bg(rgb(theme.active));
        let id = entry.id.0;
        let line = div()
            .debug_selector(move || format!("chat-role-switch-{id}"))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .pt(px(14.))
            .pb(px(4.))
            .text_size(self.chat_small_text())
            .text_color(rgb(theme.subtext()))
            .child(rule())
            .children(now.map(|role| Badge::from(role).element(16.)))
            .child(div().min_w_0().truncate().child(text))
            .child(rule());
        div()
            .flex()
            .flex_col()
            .child(self.chat_column(line))
            .child(row)
            .into_any_element()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use sheprd_chat_protocol::EntryId;

    fn role(id: &str) -> Option<Role> {
        Some(Role {
            id: id.into(),
            name: id.into(),
            ..Role::default()
        })
    }

    fn entry(id: u64, prompt: bool) -> Entry {
        let text = "a".to_owned();
        let kind = if prompt {
            EntryKind::User {
                guest: None,
                text,
                files: 0,
                note: None,
            }
        } else {
            EntryKind::Agent { text }
        };
        Entry {
            id: EntryId(id),
            kind,
        }
    }

    #[test]
    fn a_role_picked_while_a_turn_runs_takes_over_with_the_next_prompt() {
        let mut roles = Roles::default();
        roles.switch(role("builder"), None);
        // Picked after the turn's first reply.
        roles.switch(role("auditor"), Some(EntryId(2)));
        let entries = [(1, true), (2, false), (3, false), (4, true), (5, false)]
            .map(|(id, prompt)| entry(id, prompt));
        let names: Vec<_> = (0..entries.len())
            .map(|index| acting(&roles, &entries, index).unwrap().id.as_str())
            .collect();
        assert_eq!(
            names,
            ["builder", "builder", "builder", "auditor", "auditor"]
        );
        let marked: Vec<_> = (0..entries.len())
            .filter(|&index| switched(&roles, &entries, index).is_some())
            .collect();
        assert_eq!(marked, [3]);
    }
}
