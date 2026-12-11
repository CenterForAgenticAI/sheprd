//! The thread every chat's Luau components run on. A [`Mod`] is not `Send`,
//! so each is loaded here and only its trees, results, and errors leave.
//! One thread serves the app: a component only runs when its chat sends it
//! a message or its pending timer fires, and each call is held to tighter
//! chat-component budgets, so they take turns without starving one another.

use super::{Key, Owner};
use sheprd_mods::{Data, Effect, Limits, Mod, Node, Sources, State};
use std::{
    collections::HashMap,
    sync::{
        OnceLock,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    time::{Instant, SystemTime},
};

/// Components loaded at once across the app; loading another pauses the
/// one loaded longest ago.
pub(super) const MAX_RUNNING: usize = 16;
/// Timers one component may have waiting.
pub(super) const MAX_TIMERS: usize = 1;
/// Tighter budgets for untrusted agent-written chat components than for
/// user-installed mods, keeping total memory and per-call CPU work small
/// while chats stay open.
pub(super) fn chat_limits() -> Limits {
    let mut limits = Limits::default();
    limits.luau.interrupts = 100_000;
    limits.luau.memory = 2 * 1024 * 1024;
    limits.nodes = 120;
    limits
}
/// The manifest every component runs under: no places, no app state.
const MANIFEST: &str = "name = \"chat\"\napi = 1\n";

pub(super) enum Job {
    /// Loads `source` and draws it, replacing what `owner` ran before.
    Load {
        owner: Owner,
        run: u64,
        source: std::sync::Arc<str>,
        reply: Sender<Outcome>,
    },
    /// Hands a control's message to the component's `update`.
    Message { owner: Owner, msg: Data },
    /// A component left its chat: drops it and its timers.
    Drop { owner: Owner },
    /// A chat went: drops its components.
    Forget { chat: u64 },
}

/// A component's load: where it shows and which load of it this is, so
/// its chat can tell a reload's outcomes from an earlier run's.
pub(super) type Run = (Key, u64);

/// What a component did, for the chat that shows it.
#[derive(Debug)]
pub(super) enum Outcome {
    Drawn(Run, Result<Option<Node>, String>),
    Sent {
        run: Run,
        summary: String,
        data: Data,
    },
    /// Unloaded to make room for another; it runs again when asked.
    Paused(Run),
}

/// The sender to the shared thread, started on first use.
pub(super) fn jobs() -> &'static Sender<Job> {
    static JOBS: OnceLock<Sender<Job>> = OnceLock::new();
    JOBS.get_or_init(|| {
        let (sender, receiver) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("sheprd-chat-luau".into())
            .spawn(move || Worker::default().run(receiver));
        if let Err(error) = spawned {
            // Every load then waits forever; the card says it is starting.
            tracing::warn!(%error, "Cannot start the chat component thread");
        }
        sender
    })
}

struct Running {
    module: Mod,
    reply: Sender<Outcome>,
    timers: Vec<(Instant, Data)>,
    loaded: u64,
    run: u64,
}

#[derive(Default)]
struct Worker {
    running: HashMap<Owner, Running>,
    loads: u64,
}

impl Worker {
    fn run(mut self, jobs: Receiver<Job>) {
        loop {
            let job = match self.next_timer() {
                Some(due) => {
                    match jobs.recv_timeout(due.saturating_duration_since(Instant::now())) {
                        Ok(job) => Some(job),
                        Err(RecvTimeoutError::Timeout) => None,
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
                None => match jobs.recv() {
                    Ok(job) => Some(job),
                    Err(_) => return,
                },
            };
            match job {
                Some(Job::Load {
                    owner,
                    run,
                    source,
                    reply,
                }) => self.load((owner, run), &source, reply),
                Some(Job::Message { owner, msg }) => self.update(&owner, &msg, true),
                Some(Job::Drop { owner }) => {
                    self.running.remove(&owner);
                }
                Some(Job::Forget { chat }) => self.running.retain(|owner, _| owner.chat != chat),
                None => {}
            }
            self.fire_timers();
        }
    }

    fn next_timer(&self) -> Option<Instant> {
        self.running
            .values()
            .flat_map(|running| running.timers.iter().map(|(due, _)| *due))
            .min()
    }

    fn fire_timers(&mut self) {
        let now = Instant::now();
        let due: Vec<(Owner, Data)> = self
            .running
            .iter_mut()
            .flat_map(|(owner, running)| {
                let (fired, waiting) = std::mem::take(&mut running.timers)
                    .into_iter()
                    .partition::<Vec<_>, _>(|(at, _)| *at <= now);
                running.timers = waiting;
                fired.into_iter().map(|(_, msg)| (*owner, msg))
            })
            .collect();
        for (owner, msg) in due {
            self.update(&owner, &msg, false);
        }
    }

    fn load(&mut self, (owner, run): (Owner, u64), source: &str, reply: Sender<Outcome>) {
        self.running.remove(&owner);
        if self.running.len() >= MAX_RUNNING
            && let Some(oldest) = self
                .running
                .iter()
                .min_by_key(|(_, running)| running.loaded)
                .map(|(owner, _)| *owner)
            && let Some(paused) = self.running.remove(&oldest)
        {
            let _ = paused.reply.send(Outcome::Paused((oldest.key, paused.run)));
        }
        let files = [
            ("mod.toml".to_owned(), MANIFEST.as_bytes().to_vec()),
            ("main.luau".to_owned(), source.as_bytes().to_vec()),
        ];
        let now = SystemTime::now();
        let loaded = Sources::new(files).and_then(|sources| {
            let mut module = Mod::load(&sources, chat_limits(), now)?;
            let tree = module.view(&State::default(), now)?;
            Ok((module, tree))
        });
        match loaded {
            Ok((module, tree)) => {
                let _ = reply.send(Outcome::Drawn((owner.key, run), Ok(tree)));
                self.loads += 1;
                self.running.insert(
                    owner,
                    Running {
                        module,
                        reply,
                        timers: Vec::new(),
                        loaded: self.loads,
                        run,
                    },
                );
            }
            Err(error) => {
                let _ = reply.send(Outcome::Drawn((owner.key, run), Err(error.to_string())));
            }
        }
    }

    /// Runs `update` with `msg`; `from_user` when a click in the chat sent
    /// it rather than a timer.
    fn update(&mut self, owner: &Owner, msg: &Data, from_user: bool) {
        let Some(running) = self.running.get_mut(owner) else {
            return;
        };
        let now = SystemTime::now();
        let run = (owner.key, running.run);
        let effects = match running.module.update(msg, now) {
            Ok(effects) => effects,
            Err(error) => {
                running.timers.clear();
                let failed = Outcome::Drawn(run, Err(error.to_string()));
                let _ = running.reply.send(failed);
                return;
            }
        };
        let mut sent = false;
        for effect in effects {
            match effect {
                Effect::Timer { after, msg } if running.timers.len() < MAX_TIMERS => {
                    running.timers.push((Instant::now() + after, msg));
                }
                // Only a click sends, so a timer cannot fill the message
                // box or take the keyboard while the person is elsewhere.
                // One result per click: a newer one would only bury it.
                Effect::Send { summary, data } if from_user && !sent => {
                    sent = true;
                    let sent = Outcome::Sent { run, summary, data };
                    let _ = running.reply.send(sent);
                }
                // A component only draws in its message: it cannot run the
                // app's commands or act on the chat, and its spare timers
                // are dropped.
                Effect::Run(_)
                | Effect::ChatInspect(_)
                | Effect::ChatStop(_)
                | Effect::OpenUrl(_)
                | Effect::ChatDraftGreptile(_)
                | Effect::ChatRefreshGreptile
                | Effect::ChatTriggerGreptile
                | Effect::Timer { .. }
                | Effect::Send { .. } => {}
            }
        }
        let tree = running
            .module
            .view(&State::default(), now)
            .map_err(|error| error.to_string());
        if tree.is_err() {
            running.timers.clear();
        }
        let _ = running.reply.send(Outcome::Drawn(run, tree));
    }
}
