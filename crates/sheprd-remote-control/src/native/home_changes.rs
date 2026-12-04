//! A home as what changed of the one sent before it: with many agents at
//! work, some row changes every few seconds, and a whole home each time
//! costs a phone tens of kilobytes where one workspace would do.

use super::{model::Home, wire::ServerMessage};
use std::collections::{HashMap, HashSet};

/// `current` as the message for a phone that holds `sent`: the
/// `home_changes` that turn one into the other, or the whole `home` when
/// the phone holds none, or a workspace id repeats in either, which only a
/// whole home can say.
pub(super) fn message(sent: Option<&Home>, current: &Home) -> ServerMessage {
    let changes = sent.and_then(|sent| {
        let before: HashMap<&str, _> = sent
            .workspaces
            .iter()
            .map(|workspace| (workspace.id.as_str(), workspace))
            .collect();
        let mut ids = HashSet::new();
        let unique = before.len() == sent.workspaces.len()
            && current
                .workspaces
                .iter()
                .all(|workspace| ids.insert(workspace.id.as_str()));
        unique.then(|| {
            let mut home = current.clone();
            home.workspaces
                .retain(|workspace| before.get(workspace.id.as_str()) != Some(&workspace));
            ServerMessage::HomeChanges {
                home,
                order: current
                    .workspaces
                    .iter()
                    .map(|workspace| workspace.id.clone())
                    .collect(),
            }
        })
    });
    changes.unwrap_or_else(|| ServerMessage::Home {
        home: current.clone(),
    })
}
