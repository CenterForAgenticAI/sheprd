//! The Luau chat rail worker: runs either the bundled `chat-rail` script
//! (`crates/sheprd-gpui/mods/chat-rail/`) or a user's custom `chat_rail` mod
//! from `<config>/sheprd/gpui-mods/<name>/` on a single background thread.
//!
//! Each open chat pane gets its own sandboxed Luau [`Mod`] instance inside
//! this worker so split panes keep independent fold/toggle state while mod
//! authors write a plain `herdr.mod { watch = { "chat" }, ... }`.

use sheprd_mods::{
    Chat, Data, Effect, Error, Limits, LogLine, Mod, Node, Place, Sources, Stamp, State,
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant, SystemTime},
};

const BUNDLED_MANIFEST: &str = include_str!("../../mods/chat-rail/mod.toml");
const BUNDLED_MAIN: &str = include_str!("../../mods/chat-rail/main.luau");

/// Node cap for a full scrolling chat rail (up to 24 rows across sections).
const RAIL_NODE_LIMIT: usize = 1000;
/// Maximum independent chat pane VMs kept alive in one window's worker.
const MAX_PANES: usize = 16;
/// How often a user mod's folder is checked for file edits.
const SCAN: Duration = Duration::from_secs(1);
const MAX_MESSAGES: usize = 32;
const MAX_EFFECTS: usize = 16;
const MAX_LOG: usize = 200;

/// Where the Luau chat rail comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RailSource {
    Builtin,
    Dir(PathBuf),
}

/// An app-side effect requested by a user click inside a pane's Luau rail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RailEffect {
    Command(sheprd_commands::Command),
    ChatInspect(String),
    ChatStop(String),
    OpenUrl(String),
}

/// What [`ChatRailHost::poll`] drained from the worker.
#[derive(Default)]
pub(crate) struct RailPolled {
    pub(crate) changed: bool,
    pub(crate) effects: Vec<(String, RailEffect)>,
}

/// One pane's latest snapshot and its generation counter.
type PaneOffer = HashMap<String, (u64, Arc<Chat>)>;

#[derive(Default)]
struct Inbox {
    panes: Option<PaneOffer>,
    messages: VecDeque<(String, Data)>,
    reload: bool,
    stopped: bool,
}

#[derive(Default)]
struct Outbox {
    /// Latest rendered tree and acknowledged generation per pane.
    trees: HashMap<String, (u64, Option<Node>)>,
    /// Panes pruned after closing.
    removed: Vec<String>,
    error: Option<Option<Error>>,
    log: Vec<LogLine>,
    effects: Vec<(String, RailEffect)>,
}

struct Link {
    inbox: Mutex<Inbox>,
    wake: Condvar,
    outbox: Mutex<Outbox>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

struct RailHandle {
    link: Arc<Link>,
}

impl RailHandle {
    fn spawn(source: RailSource) -> Result<Self, super::Error> {
        let link = Arc::new(Link {
            inbox: Mutex::new(Inbox {
                reload: true,
                ..Inbox::default()
            }),
            wake: Condvar::new(),
            outbox: Mutex::new(Outbox::default()),
        });
        let worker = Arc::clone(&link);
        thread::Builder::new()
            .name("sheprd-chat-rail".to_owned())
            .spawn(move || RailWorker::new(source, worker).run())
            .map_err(|source| super::Error::Spawn {
                name: "chat-rail".to_owned(),
                source,
            })?;
        Ok(Self { link })
    }

    fn offer(&self, panes: PaneOffer) {
        lock(&self.link.inbox).panes = Some(panes);
        self.link.wake.notify_one();
    }

    fn send(&self, pane_id: String, msg: Data) -> Result<(), super::Error> {
        let mut inbox = lock(&self.link.inbox);
        if inbox.messages.len() == MAX_MESSAGES {
            return Err(super::Error::Busy("chat-rail".to_owned()));
        }
        inbox.messages.push_back((pane_id, msg));
        drop(inbox);
        self.link.wake.notify_one();
        Ok(())
    }

    fn take(&self) -> Outbox {
        std::mem::take(&mut *lock(&self.link.outbox))
    }
}

impl Drop for RailHandle {
    fn drop(&mut self) {
        lock(&self.link.inbox).stopped = true;
        self.link.wake.notify_one();
    }
}

/// Window-side coordinator for the Luau chat rail.
#[derive(Default)]
pub(crate) struct ChatRailHost {
    active: Option<(RailSource, RailHandle)>,
    offered: HashMap<String, (u64, Arc<Chat>)>,
    trees: HashMap<String, Option<Node>>,
    pending: HashSet<String>,
    generation: u64,
    error: Option<Error>,
}

impl ChatRailHost {
    /// Starts, switches, or stops the worker to match `source`.
    pub(crate) fn sync(&mut self, source: Option<RailSource>) -> bool {
        if self.active.as_ref().map(|(current, _)| current) == source.as_ref() {
            return false;
        }
        self.active = None;
        self.offered.clear();
        self.trees.clear();
        self.pending.clear();
        self.error = None;
        if let Some(source) = source {
            match RailHandle::spawn(source.clone()) {
                Ok(handle) => self.active = Some((source, handle)),
                Err(error) => tracing::warn!(%error, "could not start chat rail worker"),
            }
        }
        true
    }

    /// Offers updated chat snapshots for currently visible/active chat panes.
    pub(crate) fn offer(&mut self, panes: HashMap<String, Chat>) {
        let Some((_, handle)) = &self.active else {
            return;
        };
        let mut changed = false;
        let previous_len = self.offered.len();
        self.offered.retain(|pane, _| panes.contains_key(pane));
        self.trees.retain(|pane, _| panes.contains_key(pane));
        self.pending.retain(|pane| panes.contains_key(pane));
        if self.offered.len() != previous_len {
            changed = true;
        }
        for (pane, chat) in panes {
            let same = self
                .offered
                .get(&pane)
                .is_some_and(|(_, prev)| **prev == chat);
            if !same {
                self.generation = self.generation.saturating_add(1);
                self.offered
                    .insert(pane.clone(), (self.generation, Arc::new(chat)));
                self.pending.insert(pane);
                changed = true;
            }
        }
        if changed {
            handle.offer(self.offered.clone());
        }
    }

    /// Queues a click message for `pane_id`'s Luau `update`.
    pub(crate) fn send(&mut self, pane_id: &str, msg: Data) -> Result<(), super::Error> {
        let Some((_, handle)) = &self.active else {
            return Err(super::Error::NotRunning("chat-rail".to_owned()));
        };
        self.pending.insert(pane_id.to_owned());
        handle.send(pane_id.to_owned(), msg)
    }

    /// Drains rendered trees and click effects from the worker.
    pub(crate) fn poll(&mut self) -> RailPolled {
        let Some((_, handle)) = &self.active else {
            return RailPolled::default();
        };
        let outbox = handle.take();
        let mut polled = RailPolled {
            changed: false,
            effects: outbox.effects,
        };
        for pane in outbox.removed {
            if self.trees.remove(&pane).is_some() {
                polled.changed = true;
            }
            self.pending.remove(&pane);
        }
        for (pane, (ack_gen, tree)) in outbox.trees {
            if self.offered.contains_key(&pane) {
                let latest_gen = self.offered.get(&pane).map_or(0, |(g, _)| *g);
                if ack_gen >= latest_gen {
                    self.pending.remove(&pane);
                }
                if self.trees.get(&pane) != Some(&tree) {
                    self.trees.insert(pane, tree);
                    polled.changed = true;
                }
            }
        }
        if let Some(error) = outbox.error {
            if self.error.as_ref().map(ToString::to_string)
                != error.as_ref().map(ToString::to_string)
            {
                polled.changed = true;
            }
            self.error = error;
            if self.error.is_some() {
                self.pending.clear();
            }
        }
        polled
    }

    /// Latest rendered tree for `pane_id`, or `None` while still loading.
    pub(crate) fn tree(&self, pane_id: &str) -> Option<&Option<Node>> {
        self.trees.get(pane_id)
    }

    pub(crate) fn error(&self) -> Option<&Error> {
        self.error.as_ref()
    }

    pub(crate) fn is_pending(&self) -> bool {
        !self.pending.is_empty()
    }
}

struct RailWorker {
    source: RailSource,
    link: Arc<Link>,
    sources: Option<Sources>,
    stamp: Option<Stamp>,
    next_scan: Instant,
    panes: HashMap<String, (u64, Arc<Chat>)>,
    mods: HashMap<String, Mod>,
}

impl RailWorker {
    fn new(source: RailSource, link: Arc<Link>) -> Self {
        Self {
            source,
            link,
            sources: None,
            stamp: None,
            next_scan: Instant::now(),
            panes: HashMap::new(),
            mods: HashMap::new(),
        }
    }

    fn run(mut self) {
        loop {
            let due = match self.source {
                RailSource::Builtin => None,
                RailSource::Dir(_) => Some(self.next_scan),
            };
            let Some(inbox) = self.wait(due) else {
                return;
            };
            let now = Instant::now();
            let mut dirty_panes: HashSet<String> = HashSet::new();

            if let Some(panes) = inbox.panes {
                let mut removed = Vec::new();
                self.mods.retain(|pane, _| {
                    let keep = panes.contains_key(pane);
                    if !keep {
                        removed.push(pane.clone());
                    }
                    keep
                });
                if !removed.is_empty() {
                    lock(&self.link.outbox).removed.extend(removed);
                }
                for (pane, (revision, _chat)) in &panes {
                    let changed = self
                        .panes
                        .get(pane)
                        .is_none_or(|(prev_rev, _)| *prev_rev != *revision);
                    if changed {
                        dirty_panes.insert(pane.clone());
                    }
                }
                self.panes = panes;
            }

            let reload_due = match self.source {
                RailSource::Builtin => self.sources.is_none() || inbox.reload,
                RailSource::Dir(_) => inbox.reload || now >= self.next_scan,
            };
            if reload_due {
                if matches!(self.source, RailSource::Dir(_)) {
                    self.next_scan = now + SCAN;
                }
                if self.reload_sources(inbox.reload) {
                    dirty_panes.extend(self.panes.keys().cloned());
                }
            }

            for (pane, msg) in inbox.messages {
                if self.update_pane(&pane, &msg) {
                    dirty_panes.insert(pane);
                }
            }

            for pane in dirty_panes {
                self.view_pane(&pane);
            }
        }
    }

    fn wait(&self, due: Option<Instant>) -> Option<Inbox> {
        let mut inbox = lock(&self.link.inbox);
        loop {
            if inbox.stopped {
                return None;
            }
            let due_now = due.is_some_and(|at| Instant::now() >= at);
            if inbox.panes.is_some() || !inbox.messages.is_empty() || inbox.reload || due_now {
                return Some(std::mem::take(&mut *inbox));
            }
            inbox = match due {
                Some(at) => {
                    let wait = at.saturating_duration_since(Instant::now());
                    self.link
                        .wake
                        .wait_timeout(inbox, wait)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0
                }
                None => self
                    .link
                    .wake
                    .wait(inbox)
                    .unwrap_or_else(PoisonError::into_inner),
            };
        }
    }

    fn reload_sources(&mut self, force: bool) -> bool {
        let loaded = match &self.source {
            RailSource::Builtin => {
                if !force && self.sources.is_some() {
                    return false;
                }
                bundled_sources()
            }
            RailSource::Dir(dir) => {
                let stamp = match Stamp::take(dir) {
                    Ok(stamp) => stamp,
                    Err(error) => {
                        lock(&self.link.outbox).error = Some(Some(error));
                        return false;
                    }
                };
                if !force && self.stamp.as_ref() == Some(&stamp) {
                    return false;
                }
                self.stamp = Some(stamp);
                Sources::read(dir).and_then(|sources| {
                    if !sources.manifest.places.contains(&Place::ChatRail) {
                        return Err(Error::Manifest {
                            at: "places".to_owned(),
                            problem: sheprd_mods::Problem::Expected {
                                expected: "includes \"chat_rail\"",
                            },
                        });
                    }
                    Ok(sources)
                })
            }
        };
        match loaded {
            Ok(sources) => {
                // Validate by loading once before replacing running pane VMs.
                if let Err(error) = Mod::load(&sources, rail_limits(), SystemTime::now()) {
                    lock(&self.link.outbox).error = Some(Some(error));
                    return false;
                }
                self.sources = Some(sources);
                self.mods.clear();
                lock(&self.link.outbox).error = Some(None);
                true
            }
            Err(error) => {
                lock(&self.link.outbox).error = Some(Some(error));
                false
            }
        }
    }

    fn ensure_mod(&mut self, pane: &str) -> Result<&mut Mod, Error> {
        if !self.mods.contains_key(pane) {
            if self.mods.len() >= MAX_PANES
                && let Some(evict) = self
                    .mods
                    .keys()
                    .find(|key| !self.panes.contains_key(key.as_str()))
                    .cloned()
            {
                self.mods.remove(&evict);
            }
            let Some(sources) = &self.sources else {
                return Err(Error::NoMain);
            };
            let module = Mod::load(sources, rail_limits(), SystemTime::now())?;
            self.mods.insert(pane.to_owned(), module);
        }
        self.mods.get_mut(pane).ok_or(Error::NoMain)
    }

    fn update_pane(&mut self, pane: &str, msg: &Data) -> bool {
        let module = match self.ensure_mod(pane) {
            Ok(module) => module,
            Err(error) => {
                lock(&self.link.outbox).error = Some(Some(error));
                return false;
            }
        };
        let result = module.update(msg, SystemTime::now());
        let log = module.take_log();
        let mut outbox = lock(&self.link.outbox);
        push_log(&mut outbox, log);
        match result {
            Ok(effects) => {
                for effect in effects {
                    if outbox.effects.len() >= MAX_EFFECTS {
                        break;
                    }
                    let mapped = match effect {
                        Effect::Run(command) => Some(RailEffect::Command(command)),
                        Effect::ChatInspect(call_id) => Some(RailEffect::ChatInspect(call_id)),
                        Effect::ChatStop(call_id) => Some(RailEffect::ChatStop(call_id)),
                        Effect::OpenUrl(url) => Some(RailEffect::OpenUrl(url)),
                        Effect::Timer { .. } => None,
                    };
                    if let Some(mapped) = mapped {
                        outbox.effects.push((pane.to_owned(), mapped));
                    }
                }
                true
            }
            Err(error) => {
                outbox.error = Some(Some(error));
                false
            }
        }
    }

    fn view_pane(&mut self, pane: &str) {
        let Some((revision, chat)) = self.panes.get(pane).cloned() else {
            return;
        };
        let module = match self.ensure_mod(pane) {
            Ok(module) => module,
            Err(error) => {
                lock(&self.link.outbox).error = Some(Some(error));
                return;
            }
        };
        let state = State {
            chat: Some((*chat).clone()),
            ..State::default()
        };
        let result = module.view(&state, SystemTime::now());
        let log = module.take_log();
        let mut outbox = lock(&self.link.outbox);
        push_log(&mut outbox, log);
        match result {
            Ok(tree) => {
                outbox.trees.insert(pane.to_owned(), (revision, tree));
                outbox.error = Some(None);
            }
            Err(error) => {
                outbox.error = Some(Some(error));
            }
        }
    }
}

pub(crate) fn bundled_sources() -> Result<Sources, Error> {
    Sources::new([
        ("mod.toml".to_owned(), BUNDLED_MANIFEST.as_bytes().to_vec()),
        ("main.luau".to_owned(), BUNDLED_MAIN.as_bytes().to_vec()),
    ])
}

pub(crate) fn rail_limits() -> Limits {
    Limits {
        nodes: RAIL_NODE_LIMIT,
        ..Limits::default()
    }
}

fn push_log(outbox: &mut Outbox, lines: Vec<LogLine>) {
    outbox.log.extend(lines);
    let excess = outbox.log.len().saturating_sub(MAX_LOG);
    outbox.log.drain(..excess);
}
