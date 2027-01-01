//! Setting up every other host like this computer, in a window of its own
//! that never holds up the main one: each host gets herdr-core, `sheprd-acp`
//! for its chats, the coding agents this computer has, and the repositories
//! the main window shows here, cloned into the same folder under its home.
//!
//! Nothing changes on a host before the user confirms. The window first
//! reads this computer (`survey`), which says what every host should have
//! (`plan::Wanted`), then each host, at most [`PARALLEL`] at a time, and
//! shows what each lacks with the way it would install (`recipe`), ticked.
//! Once confirmed, every ticked item installs without a question, the
//! hosts side by side. An agent that needs a sign-in is then asked for one
//! host at a time: its sign-in opens in a tab on that host in the main
//! window (`open`), where the user answers it, and this window stays open
//! beside it for the next one. Closing the window ends the setup.
// i18n: migrated

mod flow;
pub(crate) mod install;
mod local;
mod open;
mod plan;
mod recipe;
pub(crate) mod suite;
mod survey;
#[cfg(test)]
mod tests;
mod view;

pub(crate) use view::key_bindings;
#[cfg(test)]
pub(crate) use view::{HostSetupWindow, opened};

use plan::{Cell, Item, Wanted};
use survey::Survey;

use crate::{automations::Machine, cloud_setup::Agent, teleport::Host};
use gpui::Task;
use sheprd_client::ConnectTarget;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// Hosts read or set up at once; the rest wait their turn.
pub(crate) const PARALLEL: usize = 4;

/// Where the setup is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    /// Reading this computer, then the hosts.
    Checking,
    /// Every host read: the user picks what installs.
    Review,
    Installing,
    /// Asking for each sign-in, one at a time.
    SignIn,
    Done,
}

/// Where one item on one host stands once the user confirmed.
#[derive(Clone, Debug)]
pub(crate) enum Progress {
    Idle,
    Waiting,
    Running,
    Suite(suite::Status),
    Done,
    Failed(Arc<install::Failed>),
}

/// One item of one host.
#[derive(Clone, Debug)]
pub(crate) struct Row {
    pub(crate) item: Item,
    pub(crate) cell: Cell,
    /// Whether it installs once confirmed.
    pub(crate) picked: bool,
    pub(crate) progress: Progress,
}

impl Row {
    fn choices(wanted: &Wanted, survey: &Survey) -> Vec<Self> {
        let items = plan::plan(wanted, survey);
        let suite = items.iter().any(|(item, _)| *item == Item::Suite);
        items
            .into_iter()
            .map(|(item, cell)| Self {
                item,
                cell,
                picked: matches!(cell, Cell::Install(_))
                    && !(suite && matches!(item, Item::Core | Item::Chats)),
                progress: Progress::Idle,
            })
            .collect()
    }

    /// A standalone tool and the package that provides it are alternatives.
    fn toggle(rows: &mut [Self], index: usize) -> bool {
        let Some(row) = rows.get_mut(index) else {
            return false;
        };
        if !matches!(row.cell, Cell::Install(_)) {
            return false;
        }
        row.picked = !row.picked;
        if row.picked {
            let selected = row.item;
            for other in rows {
                if matches!(
                    (selected, other.item),
                    (Item::Suite, Item::Core | Item::Chats)
                        | (Item::Core | Item::Chats, Item::Suite)
                ) {
                    other.picked = false;
                }
            }
        }
        true
    }
}

/// What reading a host gave.
#[derive(Clone, Debug)]
pub(crate) enum Read {
    Waiting,
    Reading,
    Ready(Survey),
    Failed(Arc<sheprd_client::Error>),
}

/// One host the window sets up.
#[derive(Clone)]
pub(crate) struct HostRow {
    pub(crate) machine: Machine,
    pub(crate) label: String,
    pub(crate) endpoint: String,
    /// Whose herdr-core runs the host's terminals.
    scope: crate::browser::Scope,
    target: ConnectTarget,
    host: Host,
    pub(crate) read: Read,
    pub(crate) rows: Vec<Row>,
    /// Whether its installs run now.
    installing: bool,
    /// Whether its installs ended.
    installed: bool,
}

/// Where one sign-in stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Asked,
    /// Its tab opened on the host.
    Opened,
    /// No main window could open its tab.
    NotOpened,
    Checking,
    /// Checked, and the host has no sign-in yet.
    NotYet,
    Signed,
    Skipped,
}

/// A sign-in to ask for.
#[derive(Clone, Debug)]
pub(crate) struct SignIn {
    /// Index into [`Run::hosts`].
    pub(crate) host: usize,
    pub(crate) agent: Agent,
    pub(crate) answer: Answer,
}

/// Suite repairs never read local projects or third-party agent settings.
/// A mirror starts with local roots, then carries the resulting survey.
#[derive(Clone)]
enum SetupScope<T> {
    Suite,
    Mirror(T),
}

impl SetupScope<Option<Arc<Wanted>>> {
    fn wanted(&self) -> Option<&Wanted> {
        static SUITE: Wanted = Wanted {
            agents: Vec::new(),
            repos: Vec::new(),
        };
        match self {
            Self::Suite => Some(&SUITE),
            Self::Mirror(wanted) => wanted.as_deref(),
        }
    }
}

/// One setup, from opening the dialog to its last sign-in.
pub(crate) struct Run {
    id: u64,
    scope: SetupScope<Option<Arc<Wanted>>>,
    pub(crate) stage: Stage,
    /// Why this computer could not be read.
    pub(crate) local_failed: Option<Arc<sheprd_client::Error>>,
    pub(crate) hosts: Vec<HostRow>,
    pub(crate) sign_ins: Vec<SignIn>,
    /// Index into `sign_ins` of the one asked now.
    pub(crate) current: usize,
    cancelled: Arc<AtomicBool>,
    tasks: Vec<Task<()>>,
}

impl Drop for Run {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

impl Run {
    /// The sign-in asked for now, if any is left.
    pub(crate) fn asking(&self) -> Option<&SignIn> {
        (self.stage == Stage::SignIn)
            .then(|| self.sign_ins.get(self.current))
            .flatten()
    }

    /// How many hosts are read; how many there are.
    pub(crate) fn read_count(&self) -> (usize, usize) {
        let read = self
            .hosts
            .iter()
            .filter(|host| matches!(host.read, Read::Ready(_) | Read::Failed(_)))
            .count();
        (read, self.hosts.len())
    }

    /// How many picked items there are, over every host.
    pub(crate) fn picked_count(&self) -> usize {
        self.hosts
            .iter()
            .flat_map(|host| &host.rows)
            .filter(|row| row.picked)
            .count()
    }
}
