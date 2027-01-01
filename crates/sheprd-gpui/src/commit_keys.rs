//! The key the person's agents sign commits with
//! (`sheprd_remote_control::control::commit_key`,
//! `docs/remote-signing-plan.md`), made in Settings > Commit signing. This app keeps
//! the original, and gives a copy to this computer's agents and to every
//! fleet host that protects it as well, one that joins later included.
//!
//! A computer is asked what it can do before it is sent anything private,
//! and only the fleet's hosts are: a machine merely open in a window, and a
//! host the fleet withholds (`relay_sharing::fleet_hosts`), are never
//! offered it. A host that joins after the key was made learns its public
//! half alone until the person copies the key there, as any member of the
//! fleet can add a host. Where each copy went is written down before it is sent
//! ([`Entry`]), so a computer out of reach, or out of the fleet, still shows
//! as one that may have it. Files, keychains, and SSH run on the background
//! executor.

mod ledger;
mod mode;
mod plan;

pub(crate) use crate::control::protocol::signing::{Computer, Device, State};

use crate::relay_sharing::FleetHosts;
use gpui::{App, BorrowAppContext, Global, Task};
use ledger::{Book, Ledger};
use plan::{Entry, Force, Next};
use secrecy::ExposeSecret as _;
use sheprd_client::{
    ConnectTarget, commit_key,
    link::{
        self, LinkExt as _, ShellLink,
        ops::{
            Approval, CommitKeyHeld, CommitKeyMode, CommitKeyOffer, CommitKeyStanding,
            CommitKeyStatus, HeldKey,
        },
    },
};
use sheprd_remote_control::control::{
    self,
    commit_key::{Error, Keeper, Store, System},
    signing::{Answer, Ask, Signer, sshsig},
};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

/// How often due computers are looked for.
const POLL: Duration = Duration::from_secs(30);
/// How soon a computer that could not be asked is tried again.
const RETRY: Duration = Duration::from_secs(120);
/// How often one that answered is asked again.
const REFRESH: Duration = Duration::from_secs(1800);
/// This computer's own agents, among the computers. Hosts' ids have a colon.
pub(crate) const HERE: &str = "here";
const LEDGER: &str = "hosts.json";

/// Asks computers; `None` is this one. Blocking.
pub(crate) trait Carrier: Send + Sync {
    fn standing(&self, to: Option<&ConnectTarget>) -> Result<CommitKeyStanding, link::Error>;
    fn offer(
        &self,
        to: Option<&ConnectTarget>,
        offer: &CommitKeyOffer,
    ) -> Result<CommitKeyHeld, link::Error>;
    /// The devices that sign for this computer; none without its daemon.
    fn devices(&self) -> Vec<Device>;
}

type Original = Store<Arc<dyn Keeper + Send + Sync>>;

#[derive(Clone, Debug, Default)]
struct Link {
    /// The route that answered the last signing probe, for helper installs.
    answered_by: Option<ConnectTarget>,
    state: Option<State>,
    last: Option<Instant>,
    running: bool,
    /// Something changed since: ask at once.
    due: bool,
    /// What a button asked for, until it is done.
    force: Option<Force>,
}

/// What a button started, so it shows at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Busy {
    Creating,
    Removing,
}

/// Why no first key is made ([`CommitKeys::create_first`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NotFirst {
    /// There is one.
    Exists,
    /// The person's phone signs, so computers keep none.
    Phone,
    /// It is being read, made, or removed.
    Busy,
    /// Whether there is one could not be read.
    Unread,
}

/// The exact fleet destination reviewed in Settings.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Helper {
    id: String,
    pub(crate) name: String,
    target: ConnectTarget,
}

pub(crate) struct CommitKeys {
    helper_progress: Option<(usize, usize)>,
    helper_failure: Option<String>,
    original: Option<Arc<Original>>,
    /// The folder of this computer's copy, which another computer's Sheprd
    /// may have sent.
    agents: Option<PathBuf>,
    carrier: Arc<dyn Carrier>,
    held: Option<CommitKeyHeld>,
    /// Those that sign for this computer, as last heard.
    devices: Vec<Device>,
    /// The key could not be read, so there may be one.
    unread: bool,
    /// `None` until read: nothing is sent before.
    ledger: Option<Ledger>,
    book: Option<Arc<Book>>,
    /// The number of the ledger's latest save.
    saves: u64,
    /// The fleet's, `None` until first heard.
    hosts: Option<BTreeMap<String, (String, Option<ConnectTarget>)>>,
    links: HashMap<String, Link>,
    busy: Option<Busy>,
    /// A choice of how commits are signed is on its way to the disk.
    saving: bool,
    error: Option<String>,
}

impl Global for CommitKeys {}

/// Where the app keeps the original, beside `agents`, the folder of this
/// computer's copy. Not inside it: made first, it would leave that one open
/// to others, and the copy refuses such a folder.
fn original_dir(agents: &Path) -> PathBuf {
    agents.with_file_name("signing-app")
}

impl CommitKeys {
    pub(crate) fn install(cx: &mut App) {
        let agents = commit_key::dir();
        let dir = agents.as_deref().map(original_dir);
        cx.set_global(Self::new(
            dir,
            agents,
            Arc::new(System::App),
            Arc::new(Shell),
        ));
        Self::start(cx);
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                cx.update(|cx| {
                    Self::follow_here(cx);
                    Self::tick(cx);
                });
            }
        })
        .detach();
    }

    fn new(
        dir: Option<PathBuf>,
        agents: Option<PathBuf>,
        keeper: Arc<dyn Keeper + Send + Sync>,
        carrier: Arc<dyn Carrier>,
    ) -> Self {
        let book = dir
            .as_ref()
            .map(|dir| Arc::new(Book::new(dir.join(LEDGER))));
        Self {
            helper_progress: None,
            helper_failure: None,
            original: dir.map(|dir| Arc::new(Store::new(dir, keeper))),
            agents,
            carrier,
            held: None,
            devices: Vec::new(),
            unread: false,
            ledger: None,
            book,
            saves: 0,
            hosts: None,
            links: HashMap::new(),
            busy: None,
            saving: false,
            error: None,
        }
    }

    /// Reads what the app keeps, then asks the computers.
    fn start(cx: &mut App) {
        let this = cx.global::<Self>();
        let (Some(original), Some(book)) = (this.original.clone(), this.book.clone()) else {
            return;
        };
        let task = cx
            .background_executor()
            .spawn(async move { (original.held(), book.read()) });
        cx.spawn(async move |cx| {
            let (held, ledger) = task.await;
            cx.update(|cx| {
                cx.update_global::<Self, _>(|this, _| {
                    match held {
                        // A button may have been quicker.
                        Ok(held) if this.held.is_none() => this.held = held,
                        Ok(_) => {}
                        Err(error) => {
                            this.unread = true;
                            this.error = Some(error.to_string());
                        }
                    }
                    this.ledger = Some(ledger.unwrap_or_else(|error| {
                        tracing::warn!(%error, "Could not read where signing keys are");
                        this.error = Some(crate::i18n::fl!("settings-signing-lost"));
                        Ledger::new()
                    }));
                });
                Self::tick(cx);
            });
        })
        .detach();
    }

    /// Whether this app manages the key: a second one started beside it does
    /// not.
    pub(crate) fn managed(cx: &App) -> bool {
        cx.has_global::<Self>()
    }

    /// The public key in use, for a person to register.
    pub(crate) fn public(cx: &App) -> Option<String> {
        let held = cx.try_global::<Self>()?.held.as_ref()?;
        let used = held.mode.approval != Approval::Phone;
        held.key.public().filter(|_| used).map(str::to_owned)
    }

    pub(crate) fn busy(cx: &App) -> Option<Busy> {
        cx.try_global::<Self>()?.busy
    }

    pub(crate) fn error(cx: &App) -> Option<String> {
        cx.try_global::<Self>()?.error.clone()
    }

    /// Whether `id` is being asked, or will be at once.
    pub(crate) fn asking(cx: &App, id: &str) -> bool {
        cx.try_global::<Self>()
            .and_then(|this| this.links.get(id))
            .is_some_and(|link| link.running)
    }

    /// How this computer stands to the key, `None` until it answered.
    pub(crate) fn here(cx: &App) -> Option<State> {
        if !SIGNS_HERE {
            return Some(State::Unprotected);
        }
        let link = cx.try_global::<Self>()?.links.get(HERE)?;
        link.state.filter(|_| !link.running && !link.due)
    }

    /// Every computer the key concerns: this one, the fleet's, then those
    /// that left it with a copy. Without a key, those that may still have one,
    /// or all while the phone signs.
    pub(crate) fn computers(cx: &App) -> Vec<Computer> {
        let Some(this) = cx.try_global::<Self>() else {
            return Vec::new();
        };
        let empty = Ledger::new();
        let ledger = this.ledger.as_ref().unwrap_or(&empty);
        let ours = this.held.as_ref().map(|held| held.mode).unwrap_or_default();
        let computer = |id: &str, name: String, state: State| {
            let entry = ledger.get(id);
            Computer {
                id: id.to_owned(),
                name,
                state,
                kept: entry.is_some_and(Entry::kept),
                protection: entry.and_then(|entry| entry.protection),
                unasked: entry.is_some_and(|entry| entry.unasked(ours)),
            }
        };
        let asked = |id: &str| this.links.get(id).and_then(|link| link.state);
        let mut out = Vec::new();
        if SIGNS_HERE {
            let state = asked(HERE).unwrap_or(State::Waiting);
            out.push(computer(HERE, crate::remote::nearby::host_name(), state));
        }
        for (id, (name, target)) in this.hosts.iter().flatten() {
            let state = match target {
                Some(_) => asked(id).unwrap_or(State::Waiting),
                None => State::Unreachable,
            };
            out.push(computer(id, name.clone(), state));
        }
        for (id, entry) in ledger {
            let state = match &this.hosts {
                _ if id == HERE => continue,
                Some(all) if all.contains_key(id) => continue,
                Some(_) => State::Left,
                // Whether it left is not known before the fleet is.
                None => State::Waiting,
            };
            if entry.kept() {
                out.push(computer(id, entry.name.clone(), state));
            }
        }
        let made = this
            .held
            .as_ref()
            .is_some_and(|held| held.key.public().is_some());
        let on_phone = ours.approval == Approval::Phone;
        out.retain(|computer| made || on_phone || computer.kept);
        out
    }

    /// The fleet's hosts, as relay sharing hears them.
    pub(crate) fn fleet(cx: &mut App, hosts: &FleetHosts) {
        if !cx.has_global::<Self>() {
            return;
        }
        let hosts = hosts.named();
        let changed = cx.update_global::<Self, _>(|this, _| {
            if this.hosts.as_ref() == Some(&hosts) {
                return false;
            }
            // One that moved or came back is asked anew.
            let before = this.hosts.replace(hosts).unwrap_or_default();
            let now = this.hosts.as_ref();
            this.links.retain(|id, link| {
                let same = now.and_then(|now| now.get(id)) == before.get(id);
                if !same {
                    link.answered_by = None;
                }
                link.due |= link.running && !same;
                link.running || id == HERE || (same && before.contains_key(id))
            });
            true
        });
        if changed {
            Self::tick(cx);
        }
    }

    /// Makes a key, in place of the one held.
    pub(crate) fn create(cx: &mut App) {
        let comment = format!("Sheprd agents ({})", crate::remote::nearby::host_name());
        Self::change(cx, Busy::Creating, move |original, now| {
            original.create(&comment, now)
        });
    }

    /// Makes a key where there is none, as when an agent asks: one in use is
    /// the person's to replace, also one this app did not make. Ends once the
    /// making started.
    pub(crate) fn create_first(cx: &mut App) -> Task<Result<(), NotFirst>> {
        let agents = cx.global::<Self>().agents.clone();
        let copy = cx.background_executor().spawn(async move {
            match agents.map_or(Ok(None), |dir| commit_key::held(&dir)) {
                Ok(held)
                    if held
                        .as_ref()
                        .is_some_and(|held| held.key.public().is_some()) =>
                {
                    Err(NotFirst::Exists)
                }
                Ok(Some(held)) if held.mode.approval == Approval::Phone => Err(NotFirst::Phone),
                Ok(_) => Ok(()),
                Err(error) => {
                    tracing::warn!(%error, "Could not read this computer's signing key");
                    Err(NotFirst::Unread)
                }
            }
        });
        cx.spawn(async move |cx| {
            let copy = copy.await;
            cx.update(|cx| copy.and_then(|()| Self::create_unless_made(cx)))
        })
    }

    fn create_unless_made(cx: &mut App) -> Result<(), NotFirst> {
        let this = cx.global::<Self>();
        if this.busy.is_some() || (this.original.is_some() && this.ledger.is_none()) {
            return Err(NotFirst::Busy);
        }
        match &this.held {
            Some(held) if held.key.public().is_some() => return Err(NotFirst::Exists),
            Some(held) if held.mode.approval == Approval::Phone => return Err(NotFirst::Phone),
            None if this.unread || this.original.is_none() => return Err(NotFirst::Unread),
            _ => {}
        }
        Self::create(cx);
        Ok(())
    }

    /// Removes the key here and from every computer.
    pub(crate) fn remove(cx: &mut App) {
        Self::change(cx, Busy::Removing, Original::remove);
    }

    fn change(
        cx: &mut App,
        busy: Busy,
        act: impl FnOnce(&Original, u64) -> Result<CommitKeyHeld, Error> + Send + 'static,
    ) {
        let Some(this) = cx.try_global::<Self>() else {
            return;
        };
        if this.busy.is_some() {
            return;
        }
        let Some(original) = this.original.clone() else {
            return;
        };
        cx.update_global::<Self, _>(|this, _| {
            this.busy = Some(busy);
            this.error = None;
        });
        let now = crate::chat::now_ms();
        // The fleet the person sees as they press: it may grow meanwhile.
        let present = cx.global::<Self>().reachable();
        let task = cx
            .background_executor()
            .spawn(async move { act(&original, now) });
        cx.spawn(async move |cx| {
            let answer = task.await;
            let created = answer.is_ok();
            cx.update(|cx| {
                cx.update_global::<Self, _>(|this, cx| {
                    this.busy = None;
                    match answer {
                        Ok(held) => this.held = Some(held),
                        Err(error) => this.error = Some(error.to_string()),
                    }
                    if created && busy == Busy::Creating {
                        this.allow(&present);
                        this.save(cx);
                    }
                });
                Self::ask_all(cx);
            });
        })
        .detach();
    }

    /// The person made a key with `present` in the fleet, so those still
    /// there get it; one that joins later, or comes back, asks first
    /// ([`Entry::allowed`]).
    fn allow(&mut self, present: &BTreeMap<String, Option<ConnectTarget>>) {
        // That was for the key before, which this one may be to replace.
        for entry in self.ledger.iter_mut().flat_map(BTreeMap::values_mut) {
            entry.allowed = false;
        }
        for (id, target) in self.reachable() {
            if present.get(&id) != Some(&target) {
                continue;
            }
            let name = self.name(&id);
            if let Some(ledger) = &mut self.ledger {
                let entry = ledger.entry(id).or_default();
                entry.name = name;
                entry.allowed = true;
            }
        }
    }

    pub(crate) fn outdated_helpers(cx: &App) -> Vec<Helper> {
        let Some(this) = cx.try_global::<Self>() else {
            return Vec::new();
        };
        this.hosts
            .iter()
            .flatten()
            .filter_map(|(id, (name, target))| {
                let link = this.links.get(id)?;
                if target.is_none() || link.state != Some(State::Old) || link.running || link.due {
                    return None;
                }
                Some(Helper {
                    id: id.clone(),
                    name: name.clone(),
                    target: link.answered_by.clone().or_else(|| target.clone())?,
                })
            })
            .collect()
    }

    pub(crate) fn helper_progress(cx: &App) -> Option<(usize, usize)> {
        cx.try_global::<Self>()?.helper_progress
    }

    pub(crate) fn helper_failure(cx: &App) -> Option<&str> {
        cx.try_global::<Self>()?.helper_failure.as_deref()
    }

    /// Run once across all windows, even if Settings closes. Recheck the
    /// destination before each copy in case the fleet changed meanwhile.
    pub(crate) fn update_helpers(cx: &mut App, helpers: Vec<Helper>) {
        if helpers.is_empty()
            || Self::helper_progress(cx).is_some()
            || helpers != Self::outdated_helpers(cx)
        {
            return;
        }
        let total = helpers.len();
        cx.update_global::<Self, _>(|this, _| {
            this.helper_progress = Some((0, total));
            this.helper_failure = None;
        });
        cx.spawn(async move |cx| {
            let mut failed = None;
            for (index, helper) in helpers.into_iter().enumerate() {
                if !cx.update(|cx| Self::outdated_helpers(cx).contains(&helper)) {
                    continue;
                }
                let result = cx
                    .background_executor()
                    .spawn(
                        async move { crate::remote::links::install::update_helper(&helper.target) },
                    )
                    .await;
                if let Err(error) = result {
                    failed = Some(format!("{}: {error}", helper.name));
                }
                cx.update(|cx| {
                    cx.update_global::<Self, _>(|this, _| {
                        this.helper_progress = Some((index + 1, total));
                    })
                });
            }
            cx.update(|cx| {
                cx.update_global::<Self, _>(|this, _| {
                    this.helper_progress = None;
                    this.helper_failure = failed;
                });
                Self::check(cx);
            });
        })
        .detach();
    }

    /// Asks every computer again now.
    pub(crate) fn check(cx: &mut App) {
        if cx.has_global::<Self>() {
            cx.update_global::<Self, _>(|this, _| this.error = None);
            Self::follow_here(cx);
            Self::ask_all(cx);
        }
    }

    fn ask_all(cx: &mut App) {
        if !cx.has_global::<Self>() {
            return;
        }
        cx.update_global::<Self, _>(|this, _| {
            for id in this.reachable().into_keys() {
                this.links.entry(id).or_default().due = true;
            }
        });
        Self::tick(cx);
    }

    /// Copies the key to `id`, over another it holds.
    pub(crate) fn copy_to(cx: &mut App, id: &str) {
        Self::force(cx, id, Force::Copy);
    }

    /// Removes the key from `id`, whichever it is, and keeps it away.
    pub(crate) fn remove_from(cx: &mut App, id: &str) {
        Self::force(cx, id, Force::Remove);
    }

    fn force(cx: &mut App, id: &str, force: Force) {
        if !cx.has_global::<Self>() {
            return;
        }
        cx.update_global::<Self, _>(|this, cx| {
            let name = this.name(id);
            let Some(ledger) = &mut this.ledger else {
                return;
            };
            let entry = ledger.entry(id.to_owned()).or_default();
            entry.name = name;
            entry.excluded = force == Force::Remove;
            entry.allowed |= force == Force::Copy;
            this.save(cx);
            let link = this.links.entry(id.to_owned()).or_default();
            link.due = true;
            link.force = Some(force);
        });
        Self::tick(cx);
    }

    /// Drops a computer that left the fleet from the list.
    pub(crate) fn forget(cx: &mut App, id: &str) {
        if !cx.has_global::<Self>() {
            return;
        }
        cx.update_global::<Self, _>(|this, cx| {
            if let Some(ledger) = &mut this.ledger {
                ledger.remove(id);
            }
            this.save(cx);
        });
    }

    /// The ledger as it is now, to write.
    fn page(&mut self) -> Option<(Arc<Book>, u64, Ledger)> {
        let (book, ledger) = (self.book.clone()?, self.ledger.clone()?);
        self.saves += 1;
        Some((book, self.saves, ledger))
    }

    fn save(&mut self, cx: &App) {
        let Some((book, number, ledger)) = self.page() else {
            return;
        };
        let write = async move {
            if let Err(error) = book.write(number, &ledger) {
                tracing::warn!(%error, "Could not save where signing keys are");
            }
        };
        cx.background_executor().spawn(write).detach();
    }

    fn name(&self, id: &str) -> String {
        if id == HERE {
            return crate::remote::nearby::host_name();
        }
        let host = self.hosts.as_ref().and_then(|hosts| hosts.get(id));
        let known = || Some(&self.ledger.as_ref()?.get(id)?.name);
        let name = host.map(|(name, _)| name).or_else(known);
        name.map_or_else(|| id.to_owned(), Clone::clone)
    }

    /// The computers that may be asked.
    fn reachable(&self) -> BTreeMap<String, Option<ConnectTarget>> {
        let hosts = self.hosts.iter().flatten();
        let mut out: BTreeMap<_, _> = hosts
            .filter_map(|(id, (_, target))| Some((id.clone(), Some(target.clone()?))))
            .collect();
        if SIGNS_HERE {
            out.insert(HERE.to_owned(), None);
        }
        out
    }

    /// Asks the computers that are due.
    fn tick(cx: &mut App) {
        let Some(this) = cx.try_global::<Self>() else {
            return;
        };
        if this.held.is_none() || this.ledger.is_none() || this.busy.is_some() {
            return;
        }
        let now = Instant::now();
        for (id, target) in this.reachable() {
            let link = cx.global::<Self>().links.get(&id);
            if link.is_none_or(|link| link.asks(now)) {
                Self::ask(cx, id, target, now);
            }
        }
    }

    fn ask(cx: &mut App, id: String, target: Option<ConnectTarget>, now: Instant) {
        let carrier = cx.update_global::<Self, _>(|this, _| {
            let link = this.links.entry(id.clone()).or_default();
            link.running = true;
            link.due = false;
            link.last = Some(now);
            this.carrier.clone()
        });
        let task = {
            let carrier = carrier.clone();
            let first = target.clone();
            cx.background_executor().spawn(async move {
                let result = carrier.standing(first.as_ref());
                if matches!(result, Err(link::Error::Transport(_)))
                    && let Some(relay) = first.as_ref().and_then(relay_fallback)
                {
                    let result = carrier.standing(Some(&relay));
                    return (Some(relay), result);
                }
                (first, result)
            })
        };
        cx.spawn(async move |cx| {
            // Only the status read can fall back. An offer is sent once,
            // through the same authenticated route that answered it.
            let (route, result) = task.await;
            cx.update(|cx| {
                cx.update_global::<Self, _>(|this, _| {
                    if let Some(link) = this.links.get_mut(&id)
                        && !link.due
                    {
                        link.answered_by = route.clone();
                    }
                })
            });
            let standing = match result {
                Ok(standing) => standing,
                Err(error) => {
                    cx.update(|cx| Self::settle(cx, &id, failed(&id, &error)));
                    return;
                }
            };
            let asked = standing.clone();
            // While it answered, the fleet may have withdrawn it, it may have
            // moved, or a button may have removed or replaced the key.
            let gone = |cx: &mut App| {
                let this = cx.global::<Self>();
                let changed = this.busy.is_some() || this.links.get(&id).is_none_or(|l| l.due);
                let still = !changed && this.reachable().get(&id) == Some(&target);
                if !still {
                    Self::settle(cx, &id, State::Unreachable);
                }
                !still
            };
            if cx.update(gone) {
                return;
            }
            let (next, before) = cx.update(|cx| Self::next(cx, &id, &standing));
            let (mut offer, private) = match next {
                Next::Stay(state) => {
                    cx.update(|cx| Self::settle(cx, &id, state));
                    return;
                }
                Next::Offer { offer, private } => (offer, private),
            };
            if private {
                let (original, page) = cx.update(|cx| {
                    cx.update_global::<Self, _>(|this, _| (this.original.clone(), this.page()))
                });
                let ready = cx.background_executor().spawn(async move {
                    let seed = original.map(|original| original.seed()).transpose();
                    let seed = seed.map_err(|error| error.to_string())?.flatten();
                    // Never sent before it is written down.
                    let (book, number, ledger) = page.ok_or_else(String::new)?;
                    book.write(number, &ledger).map_err(|error| {
                        tracing::warn!(%error, "Could not save where a signing key goes");
                        crate::i18n::fl!("settings-signing-unsaved")
                    })?;
                    Ok::<_, String>(seed)
                });
                let ready = ready.await;
                let failed = ready.is_err();
                match ready {
                    Ok(seed) => offer.seed = seed.map(|seed| seed.expose_secret().to_owned()),
                    Err(error) => cx.update(|cx| {
                        cx.update_global::<Self, _>(|this, _| this.error = Some(error));
                        Self::settle(cx, &id, State::Unreachable);
                    }),
                }
                if failed || cx.update(gone) {
                    // It was not sent, so it is not there.
                    cx.update(|cx| Self::unsend(cx, &id, before));
                    return;
                }
            }
            let task = cx
                .background_executor()
                .spawn(async move { carrier.offer(route.as_ref(), &offer) });
            let answer = task.await;
            cx.update(|cx| {
                let state = match answer {
                    Ok(held) => {
                        let standing = CommitKeyStanding {
                            held: Some(held),
                            ..asked
                        };
                        match Self::next(cx, &id, &standing).0 {
                            Next::Stay(state) => state,
                            // The key changed meanwhile, or it did not take it.
                            Next::Offer { .. } => State::Unreachable,
                        }
                    }
                    Err(error) => failed(&id, &error),
                };
                Self::settle(cx, &id, state);
            });
        })
        .detach();
    }

    /// Notes what `id` answered, and what it may be about to hold. Also
    /// what was known before, for [`Self::unsend`].
    fn next(cx: &mut App, id: &str, standing: &CommitKeyStanding) -> (Next, Entry) {
        if let Some(held) = &standing.held {
            Self::hear(cx, id, held.mode);
        }
        cx.update_global::<Self, _>(|this, cx| {
            let name = this.name(id);
            let force = this.links.get(id).and_then(|link| link.force);
            let (Some(ours), Some(ledger)) = (&this.held, &mut this.ledger) else {
                return (Next::Stay(State::Waiting), Entry::default());
            };
            let known = this.hosts.iter().flatten().any(|(host, _)| host == id);
            let before = ledger.get(id).cloned().unwrap_or_default();
            let mut entry = before.clone();
            if known || id == HERE {
                entry.name = name;
            }
            // This computer's own agents are no later arrival.
            entry.allowed |= id == HERE;
            let next = plan::next(ours, &mut entry, force, standing);
            if entry != before {
                ledger.insert(id.to_owned(), entry);
                this.save(cx);
            }
            (next, before)
        })
    }

    /// Takes back the note of a copy that was never sent, but not what a
    /// button changed since.
    fn unsend(cx: &mut App, id: &str, before: Entry) {
        cx.update_global::<Self, _>(|this, cx| {
            let entry = this.ledger.as_mut().and_then(|ledger| ledger.get_mut(id));
            if let Some(entry) = entry {
                entry.sent = before.sent;
                entry.unsure = before.unsure;
                entry.protection = before.protection;
                this.save(cx);
            }
        });
    }

    fn settle(cx: &mut App, id: &str, state: State) {
        let again = cx.update_global::<Self, _>(|this, _| {
            let gone = !this.reachable().contains_key(id);
            let Some(link) = this.links.get_mut(id) else {
                return false;
            };
            link.running = false;
            link.state = Some(state);
            let due = link.due;
            // Done, unless a button was pressed again or nobody answered.
            if !due && !matches!(state, State::Unreachable | State::Old) {
                link.force = None;
            }
            if gone {
                this.links.remove(id);
            }
            due
        });
        // Something changed while it was asked.
        if again {
            Self::tick(cx);
        }
    }
}

/// Chats on Windows do not sign (`sheprd-acp`'s `signing`).
const SIGNS_HERE: bool = !cfg!(windows);

impl Link {
    fn asks(&self, now: Instant) -> bool {
        let wait = match self.state {
            Some(State::Unreachable) | None => RETRY,
            Some(_) => REFRESH,
        };
        let since = self
            .last
            .is_none_or(|last| now.duration_since(last) >= wait);
        !self.running && (self.due || since)
    }
}

fn relay_fallback(first: &ConnectTarget) -> Option<ConnectTarget> {
    let ConnectTarget::Ssh { target, session } = first else {
        return None;
    };
    Some(ConnectTarget::Ssh {
        target: sheprd_client::relay_host::relay_target_for_direct(target)?,
        session: session.clone(),
    })
}

fn failed(id: &str, error: &link::Error) -> State {
    if error.unsupported() {
        return State::Old;
    }
    tracing::debug!(id, %error, "Could not ask a computer about the signing key");
    State::Unreachable
}

/// The computers' own `sheprd-remote-control`.
struct Shell;

impl Shell {
    fn link(to: Option<&ConnectTarget>) -> Result<ShellLink, link::Error> {
        let Some(target) = to else {
            // The one beside this app signs for this computer's chats.
            let program = crate::bundled::locate("sheprd-remote-control");
            let program = program.ok_or(link::Error::NoRemoteControl)?;
            return Ok(ShellLink::local().with_program(program));
        };
        // Fleet hosts are all SSH targets.
        let host = target.remote_host().ok_or(link::Error::NoRemoteControl)?;
        Ok(ShellLink::remote(host))
    }
}

impl Carrier for Shell {
    fn standing(&self, to: Option<&ConnectTarget>) -> Result<CommitKeyStanding, link::Error> {
        Self::link(to)?.call(&CommitKeyStatus {})
    }

    fn offer(
        &self,
        to: Option<&ConnectTarget>,
        offer: &CommitKeyOffer,
    ) -> Result<CommitKeyHeld, link::Error> {
        Self::link(to)?.call(offer)
    }

    fn devices(&self) -> Vec<Device> {
        let Some(address) = commit_key::dir().and_then(|dir| Some(control::address(dir.parent()?)))
        else {
            return Vec::new();
        };
        let ask = control::Request::Signing(Ask::Status);
        match control::request(&address, &ask) {
            Ok(control::Response::Signing(Answer::Status { devices })) => {
                devices.into_iter().map(device).collect()
            }
            _ => Vec::new(),
        }
    }
}

fn device(signer: Signer) -> Device {
    Device {
        fingerprint: sshsig::fingerprint(&signer.key),
        name: signer.name,
        public: signer.key,
    }
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests;
