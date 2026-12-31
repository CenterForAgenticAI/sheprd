//! The workspaces the app keeps for Herdr 2 terminals. herdr-core has no
//! workspaces, so the app keeps each one's name, folder, and place in the
//! user's order beside its tabs, in the same file the remote control daemon
//! reads (`sheprd_session::SavedTabs`).

use super::{Location, Scope, Store, Tab};
use sheprd_session::{
    SavedWorkspace,
    saved::{MAX_CWD_BYTES, MAX_LABEL_CHARS},
};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

/// Outcome of rescuing a disappearing Herdr 1 workspace that still holds
/// driving Herdr 2 terminal tabs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum WorkspacePromotion {
    /// Promoted into a dedicated new (or already-promoted) kept workspace.
    Promoted(String),
    /// At the kept-workspace cap: moved tabs non-destructively into an
    /// existing workspace on the same host (`kept` is whether that target
    /// is an app-kept workspace).
    Rescued { target: String, kept: bool },
    /// At the kept-workspace cap with no existing workspace on this host:
    /// tabs stay untouched in the store so live terminals are never killed.
    PreservedAtLimit,
}

/// Why the app did not keep a new workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// Its host already has [`MAX_HOST_WORKSPACES`].
    HostFull,
    /// Every host together already has [`MAX_WORKSPACES`].
    AllFull,
    /// Its folder's path is longer than the saved file holds.
    FolderTooLong,
    /// It is not one the saved file could hold, such as with no host.
    Invalid,
}

/// Active Herdr 1 archive-script tab that will run `herdr worktree remove`
/// when its script succeeds.
pub(super) struct ArchivingHerdr {
    scope: Scope,
    boot: String,
    workspace: String,
    tab: String,
    checkout: String,
}

impl ArchivingHerdr {
    pub(super) fn matches_any(&self, scope: &Scope, workspaces: &[String]) -> bool {
        &self.scope == scope && workspaces.contains(&self.workspace)
    }
}

/// The most workspaces the app keeps for one host.
pub(crate) const MAX_HOST_WORKSPACES: usize = 64;
/// The most workspaces the app keeps across every host: as many as the
/// saved file, which holds only the app's own, may carry.
pub(crate) const MAX_WORKSPACES: usize = sheprd_session::MAX_SAVED_WORKSPACES;
/// How long an explicit Herdr 1 workspace close or a promotion stays remembered
/// in memory so other windows reconcile the same snapshot consistently.
/// Exceeds remote-control's worktree-removal wait (70s) so slow phone removals
/// still tear down cleanly.
const HERDR_TRANSITION_TTL: Duration = Duration::from_secs(120);
/// Cap on in-memory Herdr 1 close/promotion markers.
const MAX_TRANSITION_MARKS: usize = 256;
/// How the app's workspace IDs start, apart from Herdr 1's and the one a
/// window without Herdr 1 gathered its tabs in before the app kept any.
const PREFIX: &str = "space-";

impl Store {
    /// `scope`'s kept workspaces, in the user's order.
    pub(crate) fn kept_workspaces<'a>(
        &'a self,
        scope: &'a Scope,
    ) -> impl Iterator<Item = &'a SavedWorkspace> + 'a {
        self.workspaces
            .iter()
            .filter(move |workspace| workspace.scope == scope.as_str())
    }

    /// Every kept workspace, by its scope and ID.
    pub(crate) fn kept_ids(&self) -> impl Iterator<Item = (&str, &str)> {
        self.workspaces
            .iter()
            .map(|workspace| (workspace.scope.as_str(), workspace.id.as_str()))
    }

    /// Every kept workspace across all scopes.
    pub(crate) fn all_kept_workspaces(&self) -> &[SavedWorkspace] {
        &self.workspaces
    }

    pub(crate) fn kept_workspace(&self, scope: &Scope, id: &str) -> Option<&SavedWorkspace> {
        self.workspaces
            .iter()
            .find(|workspace| workspace.scope == scope.as_str() && workspace.id == id)
    }

    /// Whether `scope` holds a tab of a workspace only Herdr 1 lists: one the
    /// app neither keeps nor gathers a window's tabs in without Herdr 1. The
    /// window shows such a tab only while Herdr 1 runs there.
    pub(crate) fn holds_herdr_tabs(&self, scope: &Scope) -> bool {
        self.in_scope(scope).any(|tab| {
            tab.workspace_id != sheprd_session::DEFAULT_WORKSPACE
                && self.kept_workspace(scope, &tab.workspace_id).is_none()
        })
    }

    /// How many more workspaces the app can keep for `scope`'s host: the
    /// smaller of that host's room and the room left across every host.
    #[cfg(test)]
    pub(crate) fn kept_room(&self, scope: &Scope) -> usize {
        let host = MAX_HOST_WORKSPACES.saturating_sub(self.own_workspaces_in(scope));
        host.min(MAX_WORKSPACES.saturating_sub(self.own_workspaces()))
    }

    /// How many workspaces the app keeps for `scope`'s host.
    pub(super) fn own_workspaces_in(&self, scope: &Scope) -> usize {
        (self.workspaces.iter())
            .filter(|workspace| {
                workspace.scope == scope.as_str() && !super::is_herdr_app(&workspace.id)
            })
            .count()
    }

    /// How many workspaces the app keeps, across every host: the Herdr
    /// desktop app's spaces shown among them are that app's.
    pub(super) fn own_workspaces(&self) -> usize {
        (self.workspaces.iter())
            .filter(|workspace| !super::is_herdr_app(&workspace.id))
            .count()
    }

    /// Keeps a new workspace at the end of `scope`'s, and answers its ID, or
    /// why not when it cannot keep it. `custom` when the user gave its name,
    /// rather than the app taking its folder's.
    pub(crate) fn keep_workspace(
        &mut self,
        scope: &Scope,
        label: &str,
        cwd: &str,
        custom: bool,
    ) -> Result<String, Refused> {
        // Random, so two clients of one core never hand out the same ID,
        // and a closed workspace's ID is never given to another.
        let id = super::spaces::new_id(PREFIX);
        self.keep_as(scope, &id, label, cwd, custom)?;
        Ok(id)
    }

    /// Keeps `id`, unless it is kept already, as the workspace a window with
    /// no Herdr 1 installed gathers its tabs in.
    pub(crate) fn keep_default(&mut self, scope: &Scope, id: &str, label: &str) -> bool {
        self.kept_workspace(scope, id).is_none()
            && self.keep_as(scope, id, label, "", false).is_ok()
    }

    /// Why a new workspace for `scope` finds no room, if it does not.
    pub(crate) fn room_refusal(&self, scope: &Scope) -> Option<Refused> {
        if self.own_workspaces() >= MAX_WORKSPACES {
            Some(Refused::AllFull)
        } else if self.own_workspaces_in(scope) >= MAX_HOST_WORKSPACES {
            Some(Refused::HostFull)
        } else {
            None
        }
    }

    fn keep_as(
        &mut self,
        scope: &Scope,
        id: &str,
        label: &str,
        cwd: &str,
        custom: bool,
    ) -> Result<(), Refused> {
        let workspace = SavedWorkspace {
            cwd: cwd.to_owned(),
            custom,
            id: id.to_owned(),
            label: clean_label(label),
            scope: scope.as_str().to_owned(),
            titled: false,
        };
        if let Some(refused) = self.room_refusal(scope) {
            return Err(refused);
        }
        if cwd.len() > MAX_CWD_BYTES {
            return Err(Refused::FolderTooLong);
        }
        if !workspace.valid() {
            return Err(Refused::Invalid);
        }
        self.forget_closed_project_path(scope, cwd);
        let at = self.own_workspace_slot(scope);
        self.workspaces.insert(at, workspace);
        self.save();
        Ok(())
    }

    /// Whether [`Self::follow_kept_folder`] would change workspace `id`'s
    /// folder, read without writing: every write to the store redraws each
    /// window, so a caller checks this every tick rather than writing.
    pub(crate) fn refollows_folder(&self, scope: &Scope, id: &str, cwd: &str) -> bool {
        !cwd.is_empty()
            && cwd.len() <= MAX_CWD_BYTES
            && !cwd.contains('\0')
            && !super::is_herdr_app(id)
            && self.workspaces.iter().any(|workspace| {
                workspace.scope == scope.as_str() && workspace.id == id && workspace.cwd != cwd
            })
    }

    /// Whether [`Self::follow_kept_label`] would change workspace `id`'s
    /// name, read without writing, as [`Self::refollows_folder`].
    pub(crate) fn relabels(&self, scope: &Scope, id: &str, label: &str) -> bool {
        let label = clean_label(label);
        !label.is_empty()
            && !super::is_herdr_app(id)
            && self.workspaces.iter().any(|workspace| {
                workspace.scope == scope.as_str()
                    && workspace.id == id
                    && !workspace.custom
                    && workspace.label != label
            })
    }

    /// Saves the driving terminal's last folder without replacing a user name.
    pub(crate) fn follow_kept_folder(&mut self, scope: &Scope, id: &str, cwd: &str) -> bool {
        if !self.refollows_folder(scope, id, cwd) {
            return false;
        }
        let Some(workspace) = self
            .workspaces
            .iter_mut()
            .find(|workspace| workspace.scope == scope.as_str() && workspace.id == id)
        else {
            return false;
        };
        workspace.cwd = cwd.to_owned();
        // Automatic labels are projected from the checkout root, not this
        // potentially nested folder. Keep the saved name for linked worktrees.
        self.save();
        true
    }

    /// Saves the name a workspace the user has not named shows, which its
    /// folder gives it, so other clients can show it too; whether it changed.
    pub(crate) fn follow_kept_label(&mut self, scope: &Scope, id: &str, label: &str) -> bool {
        if !self.relabels(scope, id, label) {
            return false;
        }
        let label = clean_label(label);
        let Some(workspace) = (self.workspaces.iter_mut())
            .find(|workspace| workspace.scope == scope.as_str() && workspace.id == id)
        else {
            return false;
        };
        workspace.label = label;
        self.save();
        true
    }

    /// Renames a kept workspace; whether its name changed. One of the Herdr
    /// desktop app's spaces is renamed there.
    pub(crate) fn rename_kept(&mut self, scope: &Scope, id: &str, label: &str) -> bool {
        self.name_kept(scope, id, label, false)
    }

    /// [`Self::rename_kept`] with a title an agent gave, which another may
    /// replace.
    pub(crate) fn title_kept(&mut self, scope: &Scope, id: &str, label: &str) -> bool {
        self.name_kept(scope, id, label, true)
    }

    fn name_kept(&mut self, scope: &Scope, id: &str, label: &str, titled: bool) -> bool {
        if super::is_herdr_app(id) {
            return false;
        }
        let label = clean_label(label);
        let Some(workspace) = self
            .workspaces
            .iter_mut()
            .find(|workspace| workspace.scope == scope.as_str() && workspace.id == id)
        else {
            return false;
        };
        let same = workspace.custom && workspace.label == label && workspace.titled == titled;
        if label.is_empty() || same {
            return false;
        }
        workspace.label = label;
        workspace.custom = true;
        workspace.titled = titled;
        self.save();
        true
    }

    /// Forgets a kept workspace and hands back the tabs it held, whose
    /// terminals the caller ends. One of the Herdr desktop app's spaces is
    /// hidden here until Herdr drops it, and its terminals are that app's.
    pub(crate) fn forget_kept(&mut self, scope: &Scope, id: &str) -> Vec<Tab> {
        let before = self.workspaces.len();
        self.workspaces
            .retain(|workspace| workspace.scope != scope.as_str() || workspace.id != id);
        let tabs: Vec<Tab> = self
            .tabs
            .iter()
            .filter(|tab| &tab.scope == scope && tab.workspace_id == id)
            .cloned()
            .collect();
        self.hide_herdr_app(scope, id, &tabs);
        let closed = [id.to_owned()];
        if !self.forget_workspaces(scope, &closed) && self.workspaces.len() != before {
            self.save();
        }
        tabs
    }

    /// Moves a complete block in display order and saves it once. A stale
    /// member or anchor invalidates the whole request.
    pub(crate) fn move_kept(
        &mut self,
        scope: &Scope,
        ids: &[String],
        before: Option<&str>,
    ) -> bool {
        // The Herdr desktop app's spaces keep that app's order, after these.
        if (ids.iter().map(String::as_str))
            .chain(before)
            .any(super::is_herdr_app)
        {
            return false;
        }
        let belongs =
            |row: &SavedWorkspace| row.scope == scope.as_str() && !super::is_herdr_app(&row.id);
        let current: Vec<_> = self
            .kept_workspaces(scope)
            .filter(|row| !super::is_herdr_app(&row.id))
            .collect();
        let mut order = current.clone();
        let mut block = Vec::new();
        for id in ids {
            let Some(i) = order.iter().position(|row| row.id == *id) else {
                return false;
            };
            block.push(order.remove(i));
        }
        let at = if let Some(anchor) = before {
            let Some(i) = order.iter().position(|row| row.id == anchor) else {
                return false;
            };
            i
        } else {
            order.len()
        };
        order.splice(at..at, block);
        if order == current {
            return false;
        }
        let sorted: Vec<_> = order.into_iter().cloned().collect();
        for (row, next) in self
            .workspaces
            .iter_mut()
            .filter(|row| belongs(row))
            .zip(sorted)
        {
            *row = next;
        }
        self.save();
        true
    }

    /// Whether `(scope, workspace)` holds any driving Herdr 2 terminal tab
    /// (herdr-core or tmux) that would be killed if the workspace were dropped.
    pub(crate) fn has_driven_core_tabs(&self, scope: &Scope, workspace: &str) -> bool {
        self.in_workspace(scope, workspace).any(|tab| {
            matches!(
                &tab.location,
                Some(Location::CoreTerminal { observe: false, .. })
            )
        })
    }

    /// Records that the user explicitly asked to close or remove Herdr 1
    /// `workspaces` on `scope`, so their disappearance forgets their tabs
    /// instead of promoting them into kept workspaces.
    pub(crate) fn mark_closing_herdr_workspaces(&mut self, scope: &Scope, workspaces: &[String]) {
        let now = Instant::now();
        self.closing_herdr
            .retain(|(_, _, at)| now.saturating_duration_since(*at) < HERDR_TRANSITION_TTL);
        for workspace in workspaces {
            if workspace.is_empty() {
                continue;
            }
            self.closing_herdr
                .retain(|(saved, id, _)| saved != scope || id != workspace);
            self.closing_herdr
                .push((scope.clone(), workspace.clone(), now));
        }
        if self.closing_herdr.len() > MAX_TRANSITION_MARKS {
            let excess = self.closing_herdr.len() - MAX_TRANSITION_MARKS;
            self.closing_herdr.drain(..excess);
        }
    }

    /// Records an active Herdr 1 archive-script tab that will run
    /// `herdr worktree remove` when the script succeeds. Unlike `closing_herdr`,
    /// this has no TTL so long-running archive scripts still tear down cleanly;
    /// `checkout` is verified absent before tearing down surviving Herdr 2 tabs.
    pub(crate) fn mark_archiving_herdr_workspace(
        &mut self,
        scope: &Scope,
        boot: &str,
        workspace: &str,
        tab: &str,
        checkout: &str,
    ) {
        if boot.is_empty() || workspace.is_empty() || tab.is_empty() {
            return;
        }
        self.archiving_herdr
            .retain(|entry| &entry.scope != scope || entry.workspace != workspace);
        self.archiving_herdr.push(ArchivingHerdr {
            scope: scope.clone(),
            boot: boot.to_owned(),
            workspace: workspace.to_owned(),
            tab: tab.to_owned(),
            checkout: checkout.to_owned(),
        });
        if self.archiving_herdr.len() > MAX_TRANSITION_MARKS {
            let excess = self.archiving_herdr.len() - MAX_TRANSITION_MARKS;
            self.archiving_herdr.drain(..excess);
        }
    }

    /// Clears an archive-script mark when its tab is explicitly closed from
    /// the UI (e.g. closing a failed or cancelled archive tab).
    pub(crate) fn unmark_archiving_herdr_tab(
        &mut self,
        scope: &Scope,
        boot: &str,
        workspace: &str,
        tab: &str,
    ) {
        self.archiving_herdr.retain(|entry| {
            &entry.scope != scope
                || entry.boot != boot
                || entry.workspace != workspace
                || entry.tab != tab
        });
    }

    /// Clears any archive-script mark for `(scope, boot, workspace)` once the
    /// workspace has settled.
    pub(crate) fn unmark_archiving_herdr_workspace(
        &mut self,
        scope: &Scope,
        boot: &str,
        workspace: &str,
    ) {
        self.archiving_herdr.retain(|entry| {
            &entry.scope != scope || entry.boot != boot || entry.workspace != workspace
        });
    }

    /// Whether `scope` has any active Herdr 1 archive-script marks, so ticks
    /// without archive scripts avoid claiming `Store` mutably.
    pub(crate) fn has_archiving_herdr(&self, scope: &Scope) -> bool {
        self.archiving_herdr
            .iter()
            .any(|entry| &entry.scope == scope)
    }

    /// The checkout path of an active Herdr 1 archive-script removal for
    /// `(scope, boot, workspace)`, if one is tracked.
    pub(crate) fn archiving_herdr_checkout(
        &self,
        scope: &Scope,
        boot: &str,
        workspace: &str,
    ) -> Option<&str> {
        self.archiving_herdr
            .iter()
            .find(|entry| {
                &entry.scope == scope && entry.boot == boot && entry.workspace == workspace
            })
            .map(|entry| entry.checkout.as_str())
    }

    /// Reconciles active Herdr 1 archive-script marks on `scope` against the
    /// latest snapshot: clears marks from an older daemon boot, and clears a
    /// mark whose archive tab closed while its workspace remained open (e.g.
    /// after a script failure or cancellation).
    pub(crate) fn reconcile_archiving_herdr(
        &mut self,
        scope: &Scope,
        boot: &str,
        previous_tabs: &HashSet<&str>,
        current_workspaces: &HashSet<&str>,
        current_tabs: &HashSet<&str>,
    ) {
        self.archiving_herdr.retain(|entry| {
            if &entry.scope != scope {
                return true;
            }
            if entry.boot != boot {
                return false;
            }
            if current_workspaces.contains(entry.workspace.as_str())
                && previous_tabs.contains(entry.tab.as_str())
                && !current_tabs.contains(entry.tab.as_str())
            {
                return false;
            }
            true
        });
    }

    /// Clears a pending explicit-close mark when a worktree removal is refused.
    pub(crate) fn unmark_closing_herdr_workspace(&mut self, scope: &Scope, workspace: &str) {
        self.closing_herdr
            .retain(|(saved, id, _)| saved != scope || id != workspace);
    }

    /// Whether `workspace` on `scope` was explicitly closed or removed by the
    /// desktop app or a paired phone.
    pub(crate) fn is_explicitly_closing_herdr_workspace(
        &self,
        scope: &Scope,
        workspace: &str,
        now: Instant,
    ) -> bool {
        self.closing_herdr.iter().any(|(saved, id, at)| {
            saved == scope
                && id == workspace
                && now.saturating_duration_since(*at) < HERDR_TRANSITION_TTL
        })
    }

    /// The workspace ID that Herdr 1 `old_workspace` on `scope` was recently
    /// promoted or rescued into, along with whether it is a newly created kept
    /// workspace.
    pub(crate) fn promoted_workspace(
        &self,
        scope: &Scope,
        old_workspace: &str,
        now: Instant,
    ) -> Option<(&str, bool)> {
        self.promoted_herdr
            .iter()
            .rev()
            .find_map(|(saved, from, to, is_new_kept, at)| {
                (saved == scope
                    && from == old_workspace
                    && now.saturating_duration_since(*at) < HERDR_TRANSITION_TTL
                    && (!*is_new_kept || self.kept_workspace(scope, to).is_some()))
                .then_some((to.as_str(), *is_new_kept))
            })
    }

    /// Promotes a closing Herdr 1 workspace that still holds driving Herdr 2
    /// terminal tabs into a kept workspace, or rescues its tabs non-destructively
    /// when no room is left for its host so live Herdr 2 terminals are never killed.
    /// Idempotent across windows.
    pub(crate) fn promote_or_rescue_workspace(
        &mut self,
        scope: &Scope,
        old_workspace: &str,
        label: &str,
        cwd: &str,
        custom: bool,
        fallback_herdr: Option<&str>,
    ) -> Option<WorkspacePromotion> {
        let now = Instant::now();
        if let Some((existing, is_new_kept)) = self.promoted_workspace(scope, old_workspace, now) {
            let target = existing.to_owned();
            return Some(if is_new_kept {
                WorkspacePromotion::Promoted(target)
            } else {
                let kept = self.kept_workspace(scope, &target).is_some();
                WorkspacePromotion::Rescued { target, kept }
            });
        }
        if !self.has_driven_core_tabs(scope, old_workspace) {
            return None;
        }
        let safe_cwd = if cwd.len() <= MAX_CWD_BYTES && !cwd.contains('\0') {
            cwd
        } else {
            ""
        };
        let safe_label = if clean_label(label).is_empty() {
            old_workspace
        } else {
            label
        };
        if let Ok(kept_id) = self.keep_workspace(scope, safe_label, safe_cwd, custom) {
            self.move_workspace_tabs(scope, old_workspace, &kept_id, true, now);
            return Some(WorkspacePromotion::Promoted(kept_id));
        }
        // No room for this host: rescue tabs into an existing workspace on the same
        // host rather than dropping them and killing live Herdr 2 terminals.
        let rescue_target = self
            .kept_rescue_target(scope, safe_cwd)
            .map(|id| (id, true))
            .or_else(|| {
                fallback_herdr
                    .filter(|id| !id.is_empty() && *id != old_workspace)
                    .map(|id| (id.to_owned(), false))
            });
        if let Some((target, kept)) = rescue_target {
            self.move_workspace_tabs(scope, old_workspace, &target, false, now);
            return Some(WorkspacePromotion::Rescued { target, kept });
        }
        // No workspace exists on this host and no room is left for one: keep the
        // tabs intact in the store so live terminals are never terminated.
        Some(WorkspacePromotion::PreservedAtLimit)
    }

    fn kept_rescue_target(&self, scope: &Scope, cwd: &str) -> Option<String> {
        if !cwd.is_empty()
            && let Some(same_cwd) = self
                .kept_workspaces(scope)
                .find(|workspace| workspace.cwd == cwd)
        {
            return Some(same_cwd.id.clone());
        }
        self.kept_workspace(scope, crate::core_terminals::WORKSPACE)
            .or_else(|| self.kept_workspaces(scope).next())
            .map(|workspace| workspace.id.clone())
    }

    fn move_workspace_tabs(
        &mut self,
        scope: &Scope,
        old_workspace: &str,
        target: &str,
        is_new_kept: bool,
        now: Instant,
    ) {
        for tab in &mut self.tabs {
            if &tab.scope == scope && tab.workspace_id == old_workspace {
                tab.workspace_id = target.to_owned();
            }
        }
        self.closed.promote_workspace(scope, old_workspace, target);
        self.promoted_herdr
            .retain(|(_, _, _, _, at)| now.saturating_duration_since(*at) < HERDR_TRANSITION_TTL);
        self.promoted_herdr
            .retain(|(saved, from, _, _, _)| saved != scope || from != old_workspace);
        self.promoted_herdr.push((
            scope.clone(),
            old_workspace.to_owned(),
            target.to_owned(),
            is_new_kept,
            now,
        ));
        if self.promoted_herdr.len() > MAX_TRANSITION_MARKS {
            let excess = self.promoted_herdr.len() - MAX_TRANSITION_MARKS;
            self.promoted_herdr.drain(..excess);
        }
        self.save();
    }
}

/// Whether `id` names a workspace the app keeps rather than Herdr 1's.
pub(crate) fn is_kept_id(id: &str) -> bool {
    id == crate::core_terminals::WORKSPACE || id.starts_with(PREFIX)
}

/// A name the user typed, on one line and within bounds.
pub(super) fn clean_label(label: &str) -> String {
    crate::notifications::safe_text(label, MAX_LABEL_CHARS * 4)
        .chars()
        .take(MAX_LABEL_CHARS)
        .collect::<String>()
        .trim()
        .to_owned()
}
