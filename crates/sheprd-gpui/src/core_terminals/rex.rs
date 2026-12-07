//! Projects a local Rex server's session tree (`session -> window -> split tree
//! -> block`) into Sheprd's sidebar workspaces and tabs when both the `rex`
//! Cargo feature and `[features] rex = true` are enabled.
//!
//! All network/socket I/O runs on a short-lived worker thread every few
//! seconds, never on the UI thread. Mirrored Rex workspaces and tabs are held
//! in memory by [`Store::mirror_rex`], never saved to disk, and closing one in
//! Sheprd hides it while leaving the Rex server's processes running.

use crate::{
    SheprdWindow,
    browser::{HerdrSpace, HerdrSpaces, HerdrTab, Scope, Store, rex_space_id},
};
use gpui::{Context, Global};
use sheprd_backend::TerminalInfo;
use sheprd_rex::{ProjectedSession, RexBackend};
use std::{
    collections::BTreeSet,
    sync::mpsc::{Receiver, TryRecvError, sync_channel},
    time::{Duration, Instant},
};

const READ_EVERY: Duration = Duration::from_secs(2);

type Outcome = Result<Vec<ProjectedSession>, sheprd_rex::Error>;

#[derive(Default)]
pub(crate) struct RexMirror {
    read: Option<Instant>,
    pending: Option<Receiver<Outcome>>,
    mirrored: Option<HerdrSpaces>,
}

impl Global for RexMirror {}

/// Converts Rex's projected sessions into external store spaces/tabs and
/// flattens all block [`TerminalInfo`] records for inventory updates.
pub(crate) fn project_rex_sessions(
    sessions: &[ProjectedSession],
) -> (HerdrSpaces, Vec<TerminalInfo>) {
    let mut listed = BTreeSet::new();
    let mut spaces = Vec::with_capacity(sessions.len());
    let mut blocks = Vec::new();

    for session in sessions {
        let space_id = rex_space_id(&session.session_id);
        listed.insert(space_id.clone());
        let mut tabs = Vec::with_capacity(session.tabs.len());
        for tab in &session.tabs {
            let tab_id = rex_space_id(&format!("{}:{}", session.session_id, tab.window_id));
            listed.insert(tab_id.clone());
            blocks.extend(tab.blocks.iter().cloned());
            tabs.push(HerdrTab {
                id: tab_id,
                name: tab.title.clone(),
                panes: tab.panes.clone(),
            });
        }
        let cwd = session
            .cwd
            .as_deref()
            .and_then(|p| p.to_str())
            .unwrap_or_default()
            .to_owned();
        spaces.push(HerdrSpace {
            id: space_id,
            label: session.label.clone(),
            custom: true,
            cwd,
            tabs,
        });
    }

    (HerdrSpaces { spaces, listed }, blocks)
}

impl SheprdWindow {
    /// Polls the local Rex server on a worker thread and mirrors its session
    /// tree into the store while `[features] rex = true`.
    pub(super) fn sync_rex(&mut self, cx: &mut Context<Self>) {
        let Some(index) = self.core_host() else {
            return;
        };
        let scope = crate::browser::scope(&self.endpoints[index]);
        if !cx.has_global::<RexMirror>() {
            cx.set_global(RexMirror::default());
        }
        if !self.config.features.rex {
            let had_mirrored = cx.global_mut::<RexMirror>().mirrored.take().is_some();
            cx.global_mut::<RexMirror>().pending = None;
            let mut changed = self.core_terminals.infos.clear_rex_available();
            if had_mirrored && cx.has_global::<Store>() {
                changed |= Store::update(cx, |store| {
                    store.mirror_rex(&scope, &HerdrSpaces::default())
                });
            }
            if changed {
                self.sync_core_views(cx);
                cx.notify();
            }
            return;
        }

        let now = Instant::now();
        let finished = {
            let state = cx.global_mut::<RexMirror>();
            match state.pending.as_ref().map(Receiver::try_recv) {
                Some(Ok(outcome)) => {
                    state.pending = None;
                    Some(outcome)
                }
                Some(Err(TryRecvError::Disconnected)) => {
                    state.pending = None;
                    Some(Err(sheprd_rex::Error::Closed))
                }
                Some(Err(TryRecvError::Empty)) | None => None,
            }
        };

        let mut changed = false;
        if let Some(outcome) = finished {
            match outcome {
                Ok(sessions) => {
                    let (spaces, blocks) = project_rex_sessions(&sessions);
                    changed |= self.core_terminals.infos.apply_rex_list(blocks, now);
                    changed |= apply_mirror(&scope, spaces, cx);
                }
                Err(error) => {
                    tracing::debug!(%error, "Could not list Rex sessions");
                    changed |= self.core_terminals.infos.clear_rex_available();
                }
            }
        }

        let should_poll = {
            let state = cx.global::<RexMirror>();
            state.pending.is_none()
                && state
                    .read
                    .is_none_or(|read| now.saturating_duration_since(read) >= READ_EVERY)
        };
        if should_poll {
            cx.global_mut::<RexMirror>().read = Some(now);
            let scrollback = self.config.herdr_2_scrollback;
            if let Some(backend) = RexBackend::discover(scrollback) {
                cx.global_mut::<RexMirror>().pending = spawn_read(backend);
            } else {
                changed |= self.core_terminals.infos.clear_rex_available();
                changed |= apply_mirror(&scope, HerdrSpaces::default(), cx);
            }
        }

        if changed {
            self.sync_core_views(cx);
            cx.notify();
        }
    }
}

fn apply_mirror(scope: &Scope, spaces: HerdrSpaces, cx: &mut gpui::App) -> bool {
    let unchanged = match &cx.global::<RexMirror>().mirrored {
        Some(mirrored) => *mirrored == spaces,
        None => spaces.spaces.is_empty(),
    };
    if unchanged || !cx.has_global::<Store>() {
        return false;
    }
    let changed = Store::update(cx, |store| store.mirror_rex(scope, &spaces));
    cx.global_mut::<RexMirror>().mirrored = Some(spaces);
    changed
}

fn spawn_read(backend: RexBackend) -> Option<Receiver<Outcome>> {
    let (tx, rx) = sync_channel(1);
    let started = std::thread::Builder::new()
        .name("sheprd-rex-mirror".into())
        .spawn(move || {
            let _ = tx.send(backend.projected_sessions());
        });
    match started {
        Ok(_) => Some(rx),
        Err(error) => {
            tracing::warn!(%error, "Could not start a Rex session mirror worker");
            None
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
