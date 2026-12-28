//! What a finished move still asks of the app: closing the source's Herdr 2
//! tabs and opening the ones rebuilt on the destination. The window that
//! started it does this; when that window closed first, the move leaves it
//! here for whichever window ticks next, since the app, not a daemon, keeps
//! Herdr 2 tabs. An automatic move, which no window owns, always does.

use super::{Error, Event, Outcome};
use crate::{
    SheprdWindow,
    browser::{Location, Scope, Store, TabId},
    core_terminals::Purpose,
    i18n::fl,
    teleport::{
        Keeping, Landed, Source,
        marks::{Destination as MarkDestination, Mark},
    },
    window::Flash,
};
use gpui::{Context, Global, Window};
use sheprd_backend::Spawn;
use sheprd_session::panes::Panes;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError, mpsc},
};

/// What the app still has to do once a move finishes, as the window that
/// started it names it: another window may name a different session
/// `local`, so its scopes are read once, there.
#[derive(Clone)]
pub(in crate::teleport) struct Handover {
    /// The automatic move it finishes, if it is one.
    pub(in crate::teleport) auto: Option<u64>,
    /// The destination's label, for the mark left behind.
    pub(in crate::teleport) label: String,
    /// Where the destination's tabs belong.
    pub(in crate::teleport) scope: Scope,
    /// The source's Herdr 2 tabs and the panes that moved from each.
    pub(in crate::teleport) closing: Vec<(TabId, Panes)>,
    /// The workspace moved, which keeps one idle shell when the app keeps it.
    pub(in crate::teleport) source: Source,
    /// Where the source's workspace and that shell belong.
    pub(in crate::teleport) source_scope: Scope,
}

/// A move that finished after its window closed.
pub(in crate::teleport) struct Leftover {
    pub(in crate::teleport) outcome: Outcome,
    pub(in crate::teleport) handover: Handover,
}

/// Moves that finished with no window to take them, shared with the
/// workers that run them.
#[derive(Clone, Default)]
pub(in crate::teleport) struct Unclaimed(Arc<Mutex<Vec<Leftover>>>);

impl Global for Unclaimed {}

impl Unclaimed {
    pub(in crate::teleport) fn push(&self, leftover: Leftover) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(leftover);
    }

    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty()
    }

    fn take(&self) -> Vec<Leftover> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// Hands a move's `result` to its window, or, when that window closed, a
/// finished move's leftover work to `unclaimed`.
pub(super) fn deliver(
    sender: &mpsc::Sender<Event>,
    result: Result<Outcome, Error>,
    handover: Handover,
    unclaimed: &Unclaimed,
) {
    if let Err(mpsc::SendError(Event::Moved(Ok(outcome)))) = sender.send(Event::Moved(result)) {
        unclaimed.push(Leftover { outcome, handover });
    }
}

/// Of the source's Herdr 2 tabs, those whose every terminal moved. `now`
/// gives a tab's panes today. The window drops ended panes by itself, so a
/// tab with fewer panes still closes; one split during the move holds a
/// terminal that did not move and stays open with it.
pub(super) fn moved_tabs(
    closing: Vec<(TabId, Panes)>,
    now: impl Fn(TabId) -> Option<Panes>,
) -> Vec<TabId> {
    closing
        .into_iter()
        .filter(|(tab, moved)| {
            now(*tab).is_some_and(|panes| {
                panes
                    .terminals()
                    .into_iter()
                    .all(|terminal| moved.contains(terminal))
            })
        })
        .map(|(tab, _)| tab)
        .collect()
}

impl SheprdWindow {
    /// Finishes the moves whose window closed before they did.
    pub(super) fn claim_teleports(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(unclaimed) = cx.try_global::<Unclaimed>().cloned() else {
            return;
        };
        for Leftover { outcome, handover } in unclaimed.take() {
            let store = cx.try_global::<Store>();
            let panes = |tab| match store?.get(tab)?.location.as_ref()? {
                Location::CoreTerminal { panes, .. } => Some(panes.clone()),
                _ => None,
            };
            if outcome.source_retired {
                for tab in moved_tabs(handover.closing, panes) {
                    self.close_browser_tab(tab, window, cx);
                }
            }
            let workspace = self.settle_teleport(&outcome, &handover.scope, window, cx);
            if let Some(workspace) = &workspace {
                self.mark_teleport(&handover.source, &outcome, &handover.label, workspace);
            }
            if outcome.source_retired {
                // Nobody asked to look at a move nobody started in a window.
                let focus = handover.auto.is_none();
                self.retire_kept_source(&handover.source, handover.source_scope, focus, cx);
            }
            if let (Some(id), Some(workspace)) = (handover.auto, workspace) {
                crate::teleport::auto::landed(id, workspace, cx);
            }
        }
    }

    /// Marks the checkout `source` left behind; the one the work came back
    /// to, if any, no longer is.
    pub(super) fn mark_teleport(
        &mut self,
        source: &Source,
        outcome: &Outcome,
        destination: &str,
        workspace: &str,
    ) {
        self.teleport_marks
            .remove(&outcome.endpoint_id, &outcome.repo_key, &outcome.branch);
        if outcome.source_retired {
            self.teleport_marks.add(Mark {
                endpoint: source.place.endpoint_id.clone(),
                repo_key: source.repo_key.clone(),
                branch: outcome.branch.clone(),
                destination: MarkDestination {
                    endpoint: outcome.endpoint_id.clone(),
                    label: destination.to_owned(),
                    repo_key: outcome.repo_key.clone(),
                    workspace_id: workspace.to_owned(),
                },
            });
        }
    }

    /// The scope of this window's endpoint `endpoint_id`, where its
    /// workspaces' tabs belong.
    pub(in crate::teleport) fn endpoint_scope(&self, endpoint_id: &str) -> Scope {
        self.endpoints
            .iter()
            .find(|endpoint| endpoint.id == endpoint_id)
            .map_or_else(|| Scope::endpoint(endpoint_id), crate::browser::scope)
    }

    /// Settles where a move landed: keeps the new workspace the app keeps
    /// there, closes the tabs of a kept checkout the work came back to, and
    /// opens the tabs rebuilt in the destination's Herdr 2. Their terminals
    /// already run there; the window joins them as it shows the workspace.
    /// Answers the workspace, or `None` when it could not be kept, which a
    /// flash says; then the terminals end, since no tab would show them.
    pub(super) fn settle_teleport(
        &mut self,
        outcome: &Outcome,
        scope: &Scope,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let workspace = match &outcome.workspace {
            Landed::Workspace(id) => {
                // A kept checkout's own tabs, like its idle teleported shell,
                // give way to the work's, as Herdr 1's do in the move.
                let stale: Vec<TabId> = cx
                    .try_global::<Store>()
                    .filter(|store| outcome.source_retired && store.kept_workspace(scope, id).is_some())
                    .map(|store| store.in_workspace(scope, id).filter(|tab| {
                        !matches!(&tab.location, Some(Location::CoreTerminal { panes, .. })
                            if outcome.core_tabs.iter().flat_map(Panes::terminals).any(|terminal| panes.contains(terminal)))
                    }).map(|tab| tab.id).collect())
                    .unwrap_or_default();
                for tab in stale {
                    self.close_browser_tab(tab, window, cx);
                }
                id.clone()
            }
            Landed::New { checkout, label } => {
                let (label, custom) =
                    crate::core_terminals::kept_label(label.as_deref(), Some(Path::new(checkout)));
                let held = cx.try_global::<Store>().and_then(|store| {
                    store
                        .kept_workspaces(scope)
                        .find(|workspace| workspace.cwd == *checkout)
                        .map(|workspace| workspace.id.clone())
                });
                let kept = match held {
                    Some(id) => Ok(id),
                    None => Store::update(cx, |store| {
                        store.keep_workspace(scope, &label, checkout, custom)
                    }),
                };
                match kept {
                    Ok(id) => id,
                    Err(refused) => {
                        self.show_flash(crate::core_terminals::refused_workspace(refused), cx);
                        return None;
                    }
                }
            }
        };
        if !outcome.core_tabs.is_empty() {
            // Checked before the move, so only tabs opened meanwhile can
            // leave one out; the rest still open.
            let missed = Store::update(cx, |store| {
                outcome
                    .core_tabs
                    .iter()
                    .filter(|panes| {
                        let held: std::collections::HashSet<_> = store
                            .tabs()
                            .filter(|tab| &tab.scope == scope)
                            .filter_map(|tab| match &tab.location {
                                Some(Location::CoreTerminal { panes, .. }) => {
                                    Some(panes.terminals())
                                }
                                _ => None,
                            })
                            .flatten()
                            .cloned()
                            .collect();
                        let Some(panes) = unheld_panes(panes, &held) else {
                            return false;
                        };
                        let location = Location::core_terminal(panes, false);
                        store
                            .open(scope.clone(), &workspace, Some(location), None)
                            .is_none()
                    })
                    .count()
            });
            if missed > 0 {
                self.show_flash(Flash::warning(fl!("core-terminals-too-many-tabs")), cx);
            }
        }
        self.refresh_core_session(cx);
        cx.notify();
        Some(workspace)
    }

    /// Leaves one idle shell in a kept source workspace whose programs the
    /// move stopped, as the move does in a Herdr 1 one. `focus` shows it.
    pub(super) fn retire_kept_source(
        &mut self,
        source: &Source,
        scope: Scope,
        focus: bool,
        cx: &mut Context<Self>,
    ) {
        let Keeping::App { checkout } = &source.keeping else {
            return;
        };
        let spawn = Spawn {
            cwd: Some(PathBuf::from(checkout)),
            ..Spawn::default()
        };
        let workspace = source.workspace_id.clone();
        self.start_core_program(
            Purpose::Tab {
                focus,
                group: None,
                scope,
                workspace,
            },
            spawn,
            cx,
        );
    }
}

fn unheld_panes(
    panes: &Panes,
    held: &std::collections::HashSet<sheprd_backend::TerminalId>,
) -> Option<Panes> {
    let ids = panes.terminals();
    if ids.iter().all(|id| held.contains(*id)) {
        return None;
    }
    let mut remaining = panes.clone();
    for id in ids.into_iter().filter(|id| held.contains(*id)) {
        remaining.remove(id);
    }
    Some(remaining)
}
