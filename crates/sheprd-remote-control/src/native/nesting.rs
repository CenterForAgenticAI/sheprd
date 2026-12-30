//! Which chats phones list as a line under the chat whose agent runs them,
//! by the rules of the apps' `AgentNesting`.

use super::model::{creator, listed, threads};
use crate::{
    control::favorites::Favorites,
    hub::{ChatRow, Layout, Summary},
};
use sheprd_client::protocol::AgentStatus;
use std::collections::{BTreeSet, HashMap};

/// The panes without a row of their own on a phone's Home. A chat whose
/// caller is closed or put away, or that is starred, keeps its row, as do
/// chats that name each other.
pub(crate) fn nested(
    layout: &Layout,
    summaries: &HashMap<String, Summary>,
    favorites: &Favorites,
) -> BTreeSet<String> {
    if !summaries.values().any(|summary| summary.managed) {
        return BTreeSet::new();
    }
    let targets = listed(layout);
    let threads = threads(layout, summaries);
    // Phones bring a chat back from its folder while it needs an answer.
    let shown = |row: &ChatRow| {
        row.status == AgentStatus::Blocked
            || summaries.get(&row.pane).is_none_or(|summary| {
                summary.questions > 0 || !summary.inbox.is_some_and(|inbox| inbox.deferred())
            })
    };
    let panes: HashMap<String, &str> = layout
        .chats()
        .filter(|row| shown(row))
        .map(|row| (row.endpoint.chat_target(), row.pane.as_str()))
        .collect();
    let caller = |pane: &str| {
        let summary = summaries.get(pane)?;
        if !summary.managed || favorites.contains(pane) {
            return None;
        }
        let target =
            creator(summary, &targets, &threads).or_else(|| summary.coordinator.clone())?;
        panes.get(&target).copied()
    };
    panes
        .values()
        .copied()
        .filter(|pane| {
            let mut seen = BTreeSet::from([*pane]);
            let mut top = *pane;
            while let Some(parent) = caller(top) {
                if !seen.insert(parent) {
                    return false;
                }
                top = parent;
            }
            top != *pane
        })
        .map(str::to_owned)
        .collect()
}
