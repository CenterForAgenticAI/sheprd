//! Reading an Azure DevOps source with its organization's token, looked up
//! once and renewed when Azure DevOps refuses it: an Azure CLI token lasts
//! about an hour, and the next one comes from the same sign-in, which also
//! takes over from a refused personal access token, and a token pasted in the
//! account menu may have replaced the refused one.

use super::{Error, Result, SourceKey, SyncState, Worker, azure};
use crate::Checkpoint;
use chrono::Utc;
use std::{collections::HashSet, sync::atomic::Ordering};

impl Worker {
    /// Syncs Azure DevOps source `key`, storing a complete listing when the
    /// database is `writable` and showing any other without storing it.
    pub(super) fn sync_azure(&mut self, key: &SourceKey, writable: bool) -> Result<SyncState> {
        let Some(store) = self.store.as_mut() else {
            return Ok(SyncState::Unsupported);
        };
        let previous = store.checkpoint(key)?;
        let listing = self.azure_listing(key, previous.as_ref())?;
        let Some(store) = self.store.as_mut() else {
            return Ok(SyncState::Unsupported);
        };
        let count = listing.items.len();
        if listing.viewer.is_some() {
            self.snapshot.viewer.clone_from(&listing.viewer);
        }
        // This source's own pull requests and its project's work items, as
        // the listing matched them; work items are keyed by the project.
        let prefixes: Vec<String> = std::iter::once(key.clone())
            .chain(
                azure::Repository::of(key)
                    .ok()
                    .map(|repository| repository.project_source()),
            )
            .map(|source| format!("{}:", source.canonical()))
            .collect();
        let replace = |kept: &HashSet<String>, read: &HashSet<String>| {
            let mut kept = kept.clone();
            kept.retain(|item| !prefixes.iter().any(|prefix| item.starts_with(prefix)));
            kept.extend(read.iter().cloned());
            std::sync::Arc::new(kept)
        };
        self.snapshot.authored = replace(&self.snapshot.authored, &listing.authored);
        self.snapshot.assigned = replace(&self.snapshot.assigned, &listing.assigned);
        // Its review verdicts, beside other sources' statuses.
        let mut statuses = (*self.snapshot.pr_status).clone();
        statuses.retain(|(repository, _), _| *repository != key.repository);
        statuses.extend(
            listing
                .statuses
                .iter()
                .map(|(at, status)| (at.clone(), status.clone())),
        );
        self.snapshot.pr_status = std::sync::Arc::new(statuses);
        if !listing.complete || !writable {
            self.uncached.insert(key.clone(), listing.items);
            return Ok(if listing.complete {
                SyncState::Synced {
                    at: Utc::now(),
                    count,
                }
            } else {
                SyncState::Capped { count }
            });
        }
        store.replace_items(key, &listing.items, &listing.checkpoint)?;
        self.wal.mark_dirty();
        self.uncached.remove(key);
        Ok(SyncState::Synced {
            at: Utc::now(),
            count,
        })
    }

    /// Lists Azure DevOps source `key`, continuing from `previous`.
    pub(super) fn azure_listing(
        &mut self,
        key: &SourceKey,
        previous: Option<&Checkpoint>,
    ) -> Result<azure::Listing> {
        let organization = azure::Repository::organization(key)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let looked_up = self
            .azure_token
            .as_ref()
            .is_some_and(|(looked_up, _)| *looked_up == organization);
        if !looked_up {
            let cancelled = &self.cancelled;
            let token = azure::token::lookup(&organization, self.request.azure_store, &|| {
                cancelled.load(Ordering::Relaxed)
            });
            self.azure_token = Some((organization.clone(), token));
        }
        match self.read_azure(key, previous) {
            Err(Error::Azure(azure::Error::Authentication)) => {
                let refused = self.azure_token.take().and_then(|(_, found)| found);
                let cancelled = &self.cancelled;
                let token = azure::token::renew(
                    &organization,
                    self.request.azure_store,
                    refused.as_ref().map(|found| &found.token),
                    &|| cancelled.load(Ordering::Relaxed),
                );
                self.azure_token = Some((organization, token));
                self.read_azure(key, previous)
            }
            result => result,
        }
    }

    fn read_azure(
        &mut self,
        key: &SourceKey,
        previous: Option<&Checkpoint>,
    ) -> Result<azure::Listing> {
        let found = self
            .azure_token
            .as_ref()
            .and_then(|(_, found)| found.as_ref());
        let cancelled = &self.cancelled;
        azure::sync(
            key,
            found.map(|found| &found.token),
            previous,
            &|| cancelled.load(Ordering::Relaxed),
            &mut self.cooldown,
        )
        .map_err(|error| match (error, found) {
            (Error::Azure(error), Some(found)) => Error::Azure(error.from_source(found.source)),
            (error, _) => error,
        })
    }
}
