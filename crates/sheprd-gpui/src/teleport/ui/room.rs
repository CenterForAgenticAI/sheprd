//! Whether this app has room for what a move brings back into it: a
//! workspace it would keep, and a tab for every program rebuilt in Herdr 2
//! or tmux. A program without a tab would run unseen, so this is checked
//! before the source stops.

use crate::{
    browser::{Refused, Scope, Store},
    i18n::{errors::Localize, fl},
    teleport::{
        Keeping, Source,
        job::{Candidate, Destination, Review},
    },
};
use gpui::App;
use sheprd_backend::TerminalBackend;
use sheprd_session::Keeper;

/// The app's room for a move, read in one turn of the UI thread.
#[derive(Clone, Copy, Debug)]
pub(in crate::teleport) struct Room {
    /// At the destination's host.
    tabs: crate::browser::Room,
    /// On the source's host, for the idle shell a kept source keeps there;
    /// none when it is the destination's.
    source: Option<crate::browser::Room>,
    /// Why no workspace fits at the destination.
    refused: Option<Refused>,
}

/// What does not fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NoRoom {
    Workspace(Refused),
    Tabs { count: usize },
}

impl Room {
    pub(in crate::teleport) fn at(destination: &Scope, source: &Scope, cx: &App) -> Self {
        let store = cx.try_global::<Store>();
        let room = |scope| {
            let empty = crate::browser::Room {
                all: usize::MAX,
                host: usize::MAX,
            };
            store.map_or(empty, |store| store.room(scope))
        };
        Self {
            tabs: room(destination),
            source: (source != destination).then(|| room(source)),
            refused: store.and_then(|store| store.room_refusal(destination)),
        }
    }

    /// Fails unless the reviewed move of `source` fits, once the `closing`
    /// tabs that move with it have closed.
    pub(in crate::teleport) fn fits(
        self,
        source: &Source,
        candidate: &Candidate,
        review: &Review,
        closing: usize,
    ) -> Result<(), NoRoom> {
        // A move into a new workspace the app keeps must find room for it
        // before the source stops; once the move ends, a full list would
        // leave its programs with no tab.
        let new_kept = candidate.lands_in == Keeper::App
            && !matches!(candidate.destination, Destination::Reclaim { .. });
        if let Some(refused) = self.refused.filter(|_| new_kept) {
            return Err(NoRoom::Workspace(refused));
        }
        // The tabs rebuilt in Herdr 2 must all open once the move ends, when
        // the source's own Herdr 2 tabs have closed. A kept source takes one
        // more, for the idle shell it keeps.
        let kept_source = usize::from(matches!(source.keeping, Keeping::App { .. }));
        let rebuilt = review
            .tabs
            .iter()
            .filter(|tab| tab.into != TerminalBackend::Herdr)
            .count();
        let count = rebuilt + kept_source;
        // The closing tabs make room on the source's host alone.
        let hosts_fit = match self.source {
            Some(source) => {
                rebuilt <= self.tabs.host && kept_source <= source.host.saturating_add(closing)
            }
            None => count <= self.tabs.host.saturating_add(closing),
        };
        if !hosts_fit || count > self.tabs.all.saturating_add(closing) {
            return Err(NoRoom::Tabs { count });
        }
        Ok(())
    }
}

impl Localize for NoRoom {
    fn localize(&self) -> String {
        match self {
            Self::Workspace(refused) => crate::core_terminals::refused_text(*refused),
            Self::Tabs { count } => fl!("teleport-too-many-tabs", count = *count),
        }
    }
}
