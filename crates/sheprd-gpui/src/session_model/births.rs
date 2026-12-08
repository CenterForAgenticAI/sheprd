//! When each linked worktree on this computer was made, so the sidebar lists
//! a repository's worktrees in the order they were made whichever backend
//! keeps each: Herdr 1 and the app each keep theirs in that order, but the
//! merged list would otherwise show all of Herdr 1's before any of the app's.

use sheprd_session::Workspace;
use std::{collections::HashMap, sync::Arc, time::SystemTime};

/// Linked worktrees' creation times, by workspace folder. Empty for a host
/// whose folders this computer cannot read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Births(Arc<HashMap<String, SystemTime>>);

impl Births {
    pub(crate) fn new(known: HashMap<String, SystemTime>) -> Self {
        Self(Arc::new(known))
    }

    #[cfg(test)]
    pub(crate) fn knows(&self, cwd: &str) -> bool {
        self.0.contains_key(cwd)
    }

    fn of(&self, workspace: &Workspace) -> Option<SystemTime> {
        self.0.get(&workspace.cwd).copied()
    }

    /// Reorders the linked worktrees of each repository in `workspaces`, the
    /// first `split` kept by Herdr 1 and the rest by the app, so the two
    /// keepers' worktrees interleave by when each was made. Each keeper's
    /// own order stands, as the user may have arranged it, and so does every
    /// other row: only the places those worktrees already hold are refilled.
    /// A worktree whose time is unknown keeps Herdr 1's first. `workspaces`
    /// is Herdr 1's list then the app's, as [`super::Sessions::merged`]
    /// joins them.
    pub(crate) fn interleave(&self, workspaces: &mut [Workspace], split: usize) {
        if self.0.is_empty() {
            return;
        }
        let mut repositories = HashMap::<String, (Vec<usize>, Vec<usize>)>::new();
        for (index, workspace) in workspaces.iter().enumerate() {
            if let Some(tree) = workspace.worktree.as_ref().filter(|tree| tree.linked) {
                let (herdr_1, app) = repositories.entry(tree.key.clone()).or_default();
                if index < split { herdr_1 } else { app }.push(index);
            }
        }
        for (herdr_1, app) in repositories.into_values() {
            if herdr_1.is_empty() || app.is_empty() {
                continue;
            }
            // Herdr 1's come first, so its places sorted are already in order.
            let places = herdr_1.iter().chain(&app).copied();
            let order = self.merge(workspaces, &herdr_1, &app);
            if places.clone().eq(order.iter().copied()) {
                continue;
            }
            let moved: Vec<Workspace> = order.iter().map(|&i| workspaces[i].clone()).collect();
            for (place, workspace) in places.zip(moved) {
                workspaces[place] = workspace;
            }
        }
    }

    /// The indexes of `herdr_1` and `app`, each in its own order, merged by
    /// creation time.
    fn merge(&self, workspaces: &[Workspace], herdr_1: &[usize], app: &[usize]) -> Vec<usize> {
        let (mut left, mut right) = (herdr_1.iter().peekable(), app.iter().peekable());
        let mut order = Vec::with_capacity(herdr_1.len() + app.len());
        loop {
            let next = match (left.peek(), right.peek()) {
                (Some(&&a), Some(&&b)) => {
                    let born = |index: usize| self.of(&workspaces[index]);
                    match (born(a), born(b)) {
                        (Some(a_born), Some(b_born)) if b_born < a_born => right.next(),
                        _ => left.next(),
                    }
                }
                (Some(_), None) => left.next(),
                (None, Some(_)) => right.next(),
                (None, None) => break,
            };
            order.extend(next.copied());
        }
        order
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
