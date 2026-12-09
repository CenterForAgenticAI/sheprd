//! Where the person is, so a page an agent asks for opens in the window
//! they use rather than on the machine the agent runs on.
//!
//! A window that shows another host's Herdr 2 terminals, and that the person
//! has just used, labels the terminals of the workspace it shows with
//! `sheprd-viewer-ID`, its own random ID, set to the time in Unix seconds.
//! The labels ride the core connection the window already holds, so every
//! client of that core sees them:
//!
//! - The Sheprd app on the agent's own computer compares when it saw a
//!   label change with when the person last used one of its own windows
//!   showing the terminal, both by its own clock, and forwards the request
//!   to the other window when that was more recent (`Forward`).
//! - A request on a terminal several windows show is served by the window
//!   with the freshest label ([`elected`]), or by all of them when none has
//!   labelled it lately, as before. The others look again each tick, and
//!   open it themselves when it is still there after [`GRACE`], since the
//!   elected window may be gone.
use std::{
    collections::BTreeMap,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Every presence label starts with this.
pub(crate) const PREFIX: &str = "sheprd-viewer-";
/// A label older than this no longer wins an election: its window may
/// have closed without removing it.
pub(crate) const FRESH: Duration = Duration::from_secs(10 * 60);
/// Labels are written at most this often while the person keeps working.
pub(crate) const REFRESH: Duration = Duration::from_secs(15);
/// Terminals labelled at once, from one workspace.
pub(crate) const MAX_LABELLED: usize = 16;
/// How long a window leaves a request to the one elected for it before
/// opening it itself: the elected window may have closed or lost its
/// connection while its label was still fresh.
pub(crate) const GRACE: Duration = Duration::from_secs(10);
/// Requests a window waits on at once; past this, it opens the next at once.
const MAX_WAITING: usize = 64;
/// A request still waited on after this was taken or removed long ago.
const FORGET: Duration = Duration::from_secs(5 * 60);

/// A request by its host's scope, terminal, and ID.
pub(crate) type Waiting = (String, String, String);

/// The time as labels carry it.
pub(crate) fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// Whether `name` is a presence label.
pub(crate) fn is_label(name: &str) -> bool {
    name.starts_with(PREFIX)
}

/// One window among the viewers of the terminals it shows.
#[derive(Debug)]
pub(crate) struct Viewer {
    /// Random, so windows on different computers never share one.
    id: String,
    /// When the person last pressed a key or clicked in the window.
    last_input: Option<Instant>,
    /// The input last announced, and when.
    announced: Option<(Instant, Instant)>,
    /// Requests left to the window elected for them, since first seen.
    waiting: BTreeMap<Waiting, Instant>,
}

impl Default for Viewer {
    fn default() -> Self {
        let mut bytes = [0_u8; 6];
        let id = match getrandom::fill(&mut bytes) {
            Ok(()) => bytes.iter().map(|byte| format!("{byte:02x}")).collect(),
            // Without the system's randomness, the process and the moment
            // still tell windows apart.
            Err(_) => {
                let nanos = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |elapsed| elapsed.subsec_nanos());
                format!(
                    "{:012x}",
                    (u64::from(std::process::id()) << 32 | u64::from(nanos)) & 0xffff_ffff_ffff
                )
            }
        };
        Self {
            id,
            last_input: None,
            announced: None,
            waiting: BTreeMap::new(),
        }
    }
}

impl Viewer {
    #[cfg(test)]
    pub(crate) fn with_id(id: &str) -> Self {
        Self {
            id: id.to_owned(),
            ..Self::default()
        }
    }

    /// This window's label name.
    pub(crate) fn label(&self) -> String {
        format!("{PREFIX}{}", self.id)
    }

    /// The person pressed a key or clicked in the window.
    pub(crate) fn touch(&mut self, now: Instant) {
        self.last_input = Some(now);
    }

    pub(crate) fn last_input(&self) -> Option<Instant> {
        self.last_input
    }

    /// Whether input since the last announcement should be announced now:
    /// only in the active window, and not sooner than [`REFRESH`] after the
    /// last one.
    pub(crate) fn due(&self, active: bool, now: Instant) -> bool {
        let Some(input) = self.last_input.filter(|_| active) else {
            return false;
        };
        match self.announced {
            None => true,
            Some((announced, at)) => input > announced && now.duration_since(at) >= REFRESH,
        }
    }

    /// Whether `request`, which another window was elected for, has waited
    /// [`GRACE`] since this window first left it, so this window opens it
    /// itself.
    pub(crate) fn waited_out(&mut self, request: Waiting, now: Instant) -> bool {
        self.waiting
            .retain(|_, since| now.duration_since(*since) < FORGET);
        if self.waiting.len() >= MAX_WAITING && !self.waiting.contains_key(&request) {
            return true;
        }
        let since = *self.waiting.entry(request).or_insert(now);
        now.duration_since(since) >= GRACE
    }

    pub(crate) fn announced(&mut self, now: Instant) {
        if let Some(input) = self.last_input {
            self.announced = Some((input, now));
        }
    }
}

/// Whether the window labelled `own` serves a request that names no window,
/// on a terminal carrying `labels`, at `now` in Unix seconds: when no label
/// is fresh, every window does; otherwise only the freshest, the smallest
/// name settling a tie.
pub(crate) fn elected(own: &str, labels: &BTreeMap<String, String>, now: u64) -> bool {
    let freshest = labels
        .iter()
        .filter(|(name, _)| is_label(name))
        .filter_map(|(name, value)| Some((name, value.parse::<u64>().ok()?)))
        .filter(|(_, at)| now.saturating_sub(*at) <= FRESH.as_secs())
        .max_by(|(a_name, a_at), (b_name, b_at)| a_at.cmp(b_at).then(b_name.cmp(a_name)));
    freshest.is_none_or(|(name, _)| name == own)
}

/// Where a page asked for by an agent in a terminal on this computer's
/// core goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Route {
    /// A window here: none elsewhere was used more recently.
    Here,
    /// The windows of other computers showing the terminal, through its
    /// labels.
    Forward,
}

/// Decides between this app's windows and other computers' for a terminal
/// of this computer's core. `here` is whether a window here shows it and
/// `local` when the person last used one that does; `remote` when this app
/// last saw another window's label on it change, and `elsewhere` whether
/// any window elsewhere ever labelled it. A request no window here shows
/// goes to the windows elsewhere that do; with none, it stays, as before.
pub(crate) fn route(
    here: bool,
    local: Option<Instant>,
    remote: Option<Instant>,
    elsewhere: bool,
) -> Route {
    if !here {
        return if elsewhere {
            Route::Forward
        } else {
            Route::Here
        };
    }
    match (local, remote) {
        (_, None) => Route::Here,
        (None, Some(_)) => Route::Forward,
        (Some(local), Some(remote)) if remote > local => Route::Forward,
        (Some(_), Some(_)) => Route::Here,
    }
}

/// When this app saw each presence label on its own core's terminals
/// change, by its own clock, so clocks of other computers never matter.
#[derive(Debug, Default)]
pub(crate) struct Seen {
    /// Label values as of the first listing, which carry no time: a label
    /// already there may be long stale.
    primed: bool,
    /// The listing last taken, so one is read once.
    read: Option<Instant>,
    labels: BTreeMap<(String, String), (String, Option<Instant>)>,
}

/// Far more labels than the windows looking at a few hosts write.
const MAX_SEEN: usize = 512;

impl Seen {
    /// Takes the listing of the core's terminals and their labels read at
    /// `now`, unless it already took that one.
    pub(crate) fn observe<'a>(
        &mut self,
        terminals: impl IntoIterator<Item = (&'a str, &'a BTreeMap<String, String>)>,
        now: Instant,
    ) {
        if self.read == Some(now) {
            return;
        }
        self.read = Some(now);
        let primed = self.primed;
        let mut listed = BTreeMap::new();
        'listing: for (terminal, labels) in terminals {
            for (name, value) in labels.iter().filter(|(name, _)| is_label(name)) {
                if listed.len() >= MAX_SEEN {
                    break 'listing;
                }
                let key = (terminal.to_owned(), name.clone());
                let changed = match self.labels.get(&key) {
                    Some((old, at)) if old == value => *at,
                    Some(_) => Some(now),
                    None => primed.then_some(now),
                };
                listed.insert(key, (value.clone(), changed));
            }
        }
        self.labels = listed;
        self.primed = true;
    }

    /// When a window elsewhere was last seen used on `terminal`.
    pub(crate) fn latest(&self, terminal: &str) -> Option<Instant> {
        self.labels
            .iter()
            .filter(|((id, _), _)| id == terminal)
            .filter_map(|(_, (_, at))| *at)
            .max()
    }
}

#[cfg(test)]
mod tests;
