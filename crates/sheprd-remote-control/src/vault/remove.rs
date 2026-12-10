//! Taking back what a phone delivered, and telling it what is still here.
//! A phone sees and removes only its own writes.

use super::{Error, audit, ledger::Entry, now_secs};
use crate::{
    control::{
        DeviceId,
        vault::{Held, RemoveItem, RemoveReceipt, Removed, Target},
    },
    web::State,
};
use sheprd_credentials::writer::{self, Roots};
use std::path::Path;

/// What this computer holds from `device`. Blocking.
pub(crate) fn held(state: &State, device: &DeviceId) -> Result<Vec<Held>, Error> {
    Ok(state
        .vault
        .ledger()?
        .entries()
        .iter()
        .filter(|entry| entry.device == *device)
        .map(|entry| Held {
            name: entry.name.clone(),
            target: target(entry),
            worktree: entry.worktree.clone(),
            dest: entry.dest.clone(),
            generation: entry.generation,
            written: entry.written,
        })
        .collect())
}

/// Removes what each of `items` wrote, while it is still the latest write
/// there. One that fails stops the rest; asking again is safe. Blocking.
pub(crate) fn remove(
    state: &State,
    device: &DeviceId,
    items: Vec<RemoveItem>,
) -> Result<Vec<RemoveReceipt>, Error> {
    let vault = &state.vault;
    let _changing = vault.changing();
    items
        .into_iter()
        .map(|item| {
            let status = remove_one(state, device, &item)?;
            if status == Removed::Removed {
                audit::append(
                    &vault.dir,
                    &audit::Event {
                        time: now_secs(),
                        action: "remove",
                        name: &item.name,
                        device: &device.0,
                        target: &item.target,
                        dest: &item.dest,
                        request: None,
                        result: status,
                    },
                );
            }
            Ok(RemoveReceipt {
                name: item.name,
                status,
            })
        })
        .collect()
}

fn remove_one(state: &State, device: &DeviceId, item: &RemoveItem) -> Result<Removed, Error> {
    let vault = &state.vault;
    let Ok(destination) = writer::parse_destination(&item.dest) else {
        return Ok(Removed::Absent);
    };
    let dest = destination.to_string();
    let mut ledger = vault.ledger()?;
    let Some(entry) = ledger
        .entries()
        .iter()
        .find(|entry| {
            entry.generation == item.generation
                && entry.device == *device
                && entry.name == item.name
                && entry.dest == dest
                && target(entry) == item.target
        })
        .cloned()
    else {
        let workspace = item.target.workspace();
        return Ok(
            if ledger.superseded(&item.name, workspace, &dest, item.generation) {
                Removed::Superseded
            } else {
                Removed::Absent
            },
        );
    };
    let root = entry.worktree.as_deref().map(Path::new);
    // A deleted worktree took the file with it.
    let gone = root.is_some_and(|root| !root.exists());
    let removed = !gone
        && writer::remove(
            &Roots {
                workspace: root,
                credentials: &vault.credentials(),
                store: vault.store,
                env: None,
            },
            &item.name,
            &destination,
        )?;
    ledger.forget(entry.generation)?;
    Ok(if removed {
        Removed::Removed
    } else {
        Removed::Absent
    })
}

fn target(entry: &Entry) -> Target {
    match &entry.workspace {
        Some(workspace) => Target::Workspace {
            workspace: workspace.clone(),
        },
        None => Target::Computer,
    }
}
