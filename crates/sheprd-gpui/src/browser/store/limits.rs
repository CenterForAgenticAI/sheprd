//! How many tabs the app holds: so many a host, so one busy host never
//! takes the others' room, and so many in all. The Herdr desktop app's tabs
//! and those of a host's shared document are bounded where they are kept,
//! so they only need room in all.

use super::{Scope, Store};
use std::fmt;

/// The most tabs the app holds, across every host.
pub(crate) const MAX_TABS: usize = sheprd_session::MAX_SAVED_TABS;
/// The most tabs opened on one host: as many as its shared document holds,
/// so a tab opened here always fits there.
pub(crate) const MAX_HOST_TABS: usize = sheprd_session::spaces::MAX_ENTRIES;

/// Why another tab does not open, and how many are open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TabsFull {
    /// Every host together has [`MAX_TABS`].
    All { open: usize },
    /// The host has [`MAX_HOST_TABS`].
    Host { open: usize },
}

/// For the command line; windows show [`crate::SheprdWindow::tabs_full_text`].
impl fmt::Display for TabsFull {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // i18n: data
            Self::All { open } => write!(
                f,
                "Too many tabs are open: {open} across every host, of {MAX_TABS} at most"
            ),
            // i18n: data
            Self::Host { open } => write!(
                f,
                "Too many tabs are open: {open} on this host, of {MAX_HOST_TABS} at most"
            ),
        }
    }
}

impl TabsFull {
    /// What the command line says of a tab that did not open: the limit
    /// reached, or `None` when it was refused for another reason.
    pub(crate) fn answer(full: Option<Self>) -> String {
        full.map_or_else(
            || "The tab could not open".to_owned(), // i18n: data
            |full| full.to_string(),
        )
    }
}

/// How many tabs are open, to tell whether more fit. Counts rather than the
/// room left: a host's shared document can take it past [`MAX_HOST_TABS`],
/// and tabs closing there make no room until it is back under.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Room {
    /// Across every host.
    all: usize,
    /// On one host.
    host: usize,
}

impl Room {
    /// Whether the host takes `opening` more tabs once `closing` of its own
    /// have closed, whatever the other hosts hold.
    pub(crate) fn host_fits(self, opening: usize, closing: usize) -> bool {
        opening == 0 || self.host.saturating_sub(closing) + opening <= MAX_HOST_TABS
    }

    /// Whether the app takes `opening` more tabs once `closing` have closed.
    pub(crate) fn all_fit(self, opening: usize, closing: usize) -> bool {
        opening == 0 || self.all.saturating_sub(closing) + opening <= MAX_TABS
    }
}

impl Store {
    pub(crate) fn room(&self, scope: &Scope) -> Room {
        Room {
            all: self.tabs.len(),
            host: self.own_tabs_in(scope),
        }
    }

    /// Why another tab on `scope`'s host does not open, if it does not.
    pub(crate) fn tabs_full(&self, scope: &Scope) -> Option<TabsFull> {
        let open = self.tabs.len();
        if open >= MAX_TABS {
            return Some(TabsFull::All { open });
        }
        let open = self.own_tabs_in(scope);
        (open >= MAX_HOST_TABS).then_some(TabsFull::Host { open })
    }

    /// How many tabs `scope`'s host has, without the Herdr desktop app's,
    /// which are that app's to close.
    fn own_tabs_in(&self, scope: &Scope) -> usize {
        self.in_scope(scope)
            .filter(|tab| !tab.is_herdr_app())
            .count()
    }

    /// Opens tabs on made-up hosts until only `left` more fit in all.
    #[cfg(test)]
    pub(crate) fn fill_for_test(&mut self, left: usize) -> Vec<super::TabId> {
        let mut opened = Vec::new();
        for host in 0.. {
            let scope = Scope::endpoint(&format!("ssh:full-{host}"));
            loop {
                let room = self.room(&scope);
                if !room.all_fit(left + 1, 0) {
                    return opened;
                }
                if !room.host_fits(1, 0) {
                    break;
                }
                opened.extend(self.open(scope.clone(), "w", None, None));
            }
        }
        opened
    }

    /// Gives `scope`'s host `count` tabs whatever its limit, as a shared
    /// document can.
    #[cfg(test)]
    pub(crate) fn crowd_for_test(&mut self, scope: &Scope, count: usize) {
        for _ in 0..count {
            let id = super::TabId(self.next);
            self.next += 1;
            self.tabs.push(super::Tab {
                id,
                scope: scope.clone(),
                workspace_id: "w".into(),
                location: None,
                title: String::new(),
                origin: None,
                place: super::Place::Group,
                space: None,
                zoom: Default::default(),
            });
        }
    }
}
