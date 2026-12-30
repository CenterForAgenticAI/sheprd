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
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum NoRoom {
    Workspace(Refused),
    /// `count` more tabs, across every host.
    AllTabs {
        count: usize,
    },
    /// `count` more tabs on `host`, the source's or the destination's.
    HostTabs {
        count: usize,
        host: String,
    },
}

impl Room {
    pub(in crate::teleport) fn at(destination: &Scope, source: &Scope, cx: &App) -> Self {
        let store = cx.try_global::<Store>();
        let room = |scope| store.map_or_else(Default::default, |store| store.room(scope));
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
        let (there, freed) = match self.source {
            Some(_) => (rebuilt, 0),
            None => (count, closing),
        };
        if !self.tabs.host_fits(there, freed) {
            return Err(NoRoom::HostTabs {
                count: there,
                host: candidate.place.label.clone(),
            });
        }
        if let Some(here) = self.source
            && !here.host_fits(kept_source, closing)
        {
            return Err(NoRoom::HostTabs {
                count: kept_source,
                host: source.place.label.clone(),
            });
        }
        if !self.tabs.all_fit(count, closing) {
            return Err(NoRoom::AllTabs { count });
        }
        Ok(())
    }
}

impl Localize for NoRoom {
    fn localize(&self) -> String {
        match self {
            Self::Workspace(refused) => crate::core_terminals::refused_text(*refused),
            Self::AllTabs { count } => fl!("teleport-too-many-tabs", count = *count),
            Self::HostTabs { count, host } => fl!(
                "teleport-too-many-tabs-host",
                count = *count,
                host = host.as_str()
            ),
        }
    }
}
