//! Revalidate every backend after the potentially long repository transfer.
//! These reads narrow the race; neither daemon offers an atomic session-bound
//! stop, so they cannot fence a replacement between the last read and retirement.
//!
//! No check here reports [`Step::Retire`]: a failure with that step tells the
//! app that all of them had passed.

use super::*;
use crate::teleport::snapshot::{HostSnapshot, PaneStatus, SnapshotResult};
use sheprd_chat_protocol::EntryId;
use std::collections::HashSet;

/// The newest entry of each chat, by pane, when its history was copied.
pub(super) type Copied = HashMap<String, Option<EntryId>>;

/// Each chat still in its pane, idle, with nothing said since it was
/// `copied`. Returns what [`Copied`] takes for the chats of this moment.
pub(super) fn chats(
    place: &Place,
    review: &Review,
    copied: &Copied,
    cancelled: &AtomicBool,
) -> Result<Copied> {
    let mut found = Copied::new();
    for tab in &review.tabs {
        for pane in &tab.panes {
            let Work::Chat(expected) = &pane.work else {
                continue;
            };
            let id = &pane.pane_id;
            let last = chat::confirm(
                place,
                tab.generation,
                id,
                expected,
                copied.get(id).copied(),
                cancelled,
            )?;
            found.insert(id.clone(), last);
        }
    }
    Ok(found)
}

/// The source's checkout still holds what was `captured` from it.
pub(super) fn checkout(
    host: &Host,
    review: &Review,
    captured: &git::Captured,
    cancelled: &AtomicBool,
) -> Result<()> {
    let notes: Vec<&str> = review
        .panes()
        .filter_map(|pane| match &pane.action {
            Action::Handoff { note, .. } => Some(note.as_str()),
            _ => None,
        })
        .collect();
    git::unchanged(
        host,
        &review.checkout,
        &review.branch,
        captured,
        &notes,
        cancelled,
    )
}

/// Each agent session still in its pane, idle, and each idle shell still one.
/// Herdr 1 closes whole tabs, so its workspace must also hold the very panes
/// reviewed. The app closes only tabs it knows moved: one opened or split
/// since stays open by itself.
pub(super) fn programs(source: &Source, review: &Review, cancelled: &AtomicBool) -> Result<()> {
    let host = &source.place.host;
    // Herdr 1's panes, then the app's terminals, read by the backend that
    // runs each.
    let expected = |herdr: bool| -> Vec<&PanePlan> {
        review
            .tabs
            .iter()
            .filter(|tab| (tab.generation == TerminalBackend::Herdr) == herdr)
            .flat_map(|tab| &tab.panes)
            .filter(|pane| matches!(pane.work, Work::Session { .. } | Work::Shell))
            .collect()
    };
    if source.keeping == Keeping::Herdr1 {
        herdr1(source, review, &expected(true), cancelled)?;
    }
    let (shells, sessions): (Vec<&PanePlan>, Vec<&PanePlan>) = expected(false)
        .into_iter()
        .partition(|pane| pane.work == Work::Shell);
    let ids = |panes: &[&PanePlan]| -> Vec<String> {
        panes.iter().map(|pane| pane.pane_id.clone()).collect()
    };
    // Shells first: an agent started in one is a change, whatever a look for
    // its session would answer.
    let terminals = terminals::list(host, &ids(&shells), cancelled)?;
    for shell in shells {
        // One that is gone has nothing left to end.
        if let Some(terminal) = terminals.get(&shell.pane_id)
            && !(terminal.known() && terminal.work() == Work::Shell)
        {
            return Err(Error::SourceSessionChanged);
        }
    }
    if sessions.is_empty() {
        return Ok(());
    }
    let (terminals, found) = terminals::read(host, &ids(&sessions), cancelled)?;
    for expected in sessions {
        let terminal = terminals
            .get(&expected.pane_id)
            .ok_or(Error::SourceSessionChanged)?;
        if !terminal.idle() {
            return Err(Error::SessionAgentWorking);
        }
        unchanged(
            expected,
            &core::work(terminal, found.sessions.get(&expected.pane_id)),
            terminal.cwd().as_deref(),
        )?;
        if expected.binding.as_ref() != found.bindings.get(&expected.pane_id) {
            return Err(Error::SourceSessionChanged);
        }
    }
    Ok(())
}

fn herdr1(
    source: &Source,
    review: &Review,
    expected: &[&PanePlan],
    cancelled: &AtomicBool,
) -> Result<()> {
    let host = &source.place.host;
    let snapshot: SnapshotResult = host.herdr(Step::Review, &["api", "snapshot"], cancelled)?;
    let snapshot = snapshot.snapshot;
    same_panes(&snapshot, &source.workspace_id, review)?;
    if expected.is_empty() {
        return Ok(());
    }
    let ids: Vec<String> = expected.iter().map(|pane| pane.pane_id.clone()).collect();
    let processes = plan::process_infos(host, &ids, cancelled)?;
    for expected in expected {
        let pane = snapshot
            .pane(&expected.pane_id)
            .ok_or(Error::SourceSessionChanged)?;
        let process = processes
            .get(&expected.pane_id)
            .ok_or(Error::SourceSessionChanged)?;
        if expected.work == Work::Shell {
            // One that cannot be read may run anything.
            if !matches!(plan::pane_work(pane, process), Ok(Work::Shell)) {
                return Err(Error::SourceSessionChanged);
            }
            continue;
        }
        if !matches!(pane.status, PaneStatus::Idle | PaneStatus::Done) {
            return Err(Error::SessionAgentWorking);
        }
        let cwd = process
            .foreground_job()
            .and_then(|job| job.cwd.as_deref())
            .or(pane.foreground_cwd.as_deref())
            .or(pane.cwd.as_deref());
        unchanged(expected, &Work::classify(pane, process), cwd)?;
    }
    Ok(())
}

/// The Herdr 1 workspace holds exactly the panes reviewed: closing its tabs
/// would end one opened since.
pub(super) fn same_panes(snapshot: &HostSnapshot, workspace: &str, review: &Review) -> Result<()> {
    let expected: HashSet<&str> = review
        .tabs
        .iter()
        .filter(|tab| tab.generation == TerminalBackend::Herdr)
        .flat_map(|tab| tab.panes.iter().map(|pane| pane.pane_id.as_str()))
        .collect();
    let tabs = snapshot.tabs_of(workspace);
    let now: HashSet<&str> = snapshot
        .panes
        .iter()
        .filter(|pane| tabs.iter().any(|tab| tab.tab_id == pane.tab_id))
        .map(|pane| pane.pane_id.as_str())
        .collect();
    if expected != now {
        return Err(Error::SourceSessionChanged);
    }
    Ok(())
}

fn unchanged(expected: &PanePlan, work: &Work, cwd: Option<&str>) -> Result<()> {
    if expected.work != *work || expected.cwd.as_deref() != cwd {
        return Err(Error::SourceSessionChanged);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
