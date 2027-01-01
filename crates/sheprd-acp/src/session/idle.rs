//! Keep the pane, transcript and attach socket alive when a native agent
//! has a durable session and no work left. Only the agent needs restarting.

use std::time::{Duration, Instant};

use sheprd_chat_protocol::{Agent, Change, Command, EntryId, Rejection, Settings, Status, TurnEnd};

use super::{HarnessId, Session, Update};

const TRIM_AFTER: Duration = Duration::from_secs(5 * 60);
const DEFAULT_MINUTES: u32 = 30;
/// How long a chat rests before it sleeps to move to an installed update.
const UPDATE_AFTER: Duration = Duration::from_secs(2 * 60);
/// How far apart the chats of one computer do, so an update does not stop
/// and start them all at once.
const UPDATE_SPREAD: u64 = 2 * 60;
const MINUTES_ENV: &str = "SHEPRD_CHAT_HIBERNATE_MINUTES";

/// Whether `command` is the person using the chat. Clients send the others
/// by themselves on every connection, so a flaky link must not keep an
/// agent awake.
pub(super) fn uses(command: &Command) -> bool {
    !matches!(
        command,
        Command::SetIdleSleep { .. }
            | Command::SetVirtualPods { .. }
            // What becomes of the agent's own chats and worktrees.
            | Command::HoldStartedChat { .. }
            | Command::SpaceLeft { .. }
            | Command::AgentClosed { .. }
            | Command::MovedAway
            | Command::WatchWorktree { .. }
            // Asks only whether a client that reconnected is up to date.
            | Command::LoadOutline { before: EntryId(0) }
    )
}

#[derive(Default)]
pub(super) struct Idle {
    enabled: bool,
    pub(super) last_used: Option<Instant>,
    trim: Option<Instant>,
    sleep: Option<Instant>,
    interval: Option<Duration>,
    // A completed turn on this particular harness, not history from another.
    completed: bool,
    /// An update waits for this chat to sleep.
    updating: bool,
    pub(super) waking: Option<Settings>,
    // Never open a second writer on a session still owned by the retiring agent.
    pub(super) retiring: Option<HarnessId>,
}

impl Idle {
    pub(super) fn deadline(&self) -> Option<Instant> {
        self.trim.into_iter().chain(self.sleep).min()
    }

    fn trimmed(&self) -> bool {
        self.enabled && self.trim.is_none()
    }

    pub(super) fn used(&mut self, now: Instant) {
        if !self.enabled {
            return;
        }
        self.last_used = Some(now);
        self.trim = Some(now + TRIM_AFTER);
        self.sleep = self.next_sleep(now);
    }

    fn next_sleep(&self, now: Instant) -> Option<Instant> {
        let after = self.interval?;
        let soon =
            UPDATE_AFTER + Duration::from_secs(u64::from(std::process::id()) % UPDATE_SPREAD);
        now.checked_add(if self.updating {
            after.min(soon)
        } else {
            after
        })
    }

    pub(super) fn finished(&mut self, end: TurnEnd) {
        self.completed = end == TurnEnd::Done;
    }

    pub(super) fn switched(&mut self) {
        self.completed = false;
        self.waking = None;
    }
}

impl<R: FnMut(Update)> Session<R> {
    pub(crate) fn enable_idle(&mut self) {
        let set = std::env::var(MINUTES_ENV).ok();
        // Clients may change it unless the environment fixes it, where this
        // platform can tell what an agent still runs.
        self.transcript.idle_sleep =
            (cfg!(target_os = "linux") && set.is_none()).then_some(DEFAULT_MINUTES);
        let minutes = set.map_or(u64::from(DEFAULT_MINUTES), |s| s.parse().unwrap_or(0));
        self.configure_idle(if cfg!(target_os = "linux") {
            minutes
        } else {
            0
        });
    }

    pub(super) fn idle_command(&mut self, command: &Command) -> Result<(), Rejection> {
        match command {
            Command::Wake => self.wake(),
            Command::SetIdleSleep { minutes } => self.set_idle_sleep(*minutes),
            _ => return Err(Rejection::Unsupported),
        }
        Ok(())
    }

    /// Takes a client's setting, counted from when the chat was last used.
    pub(super) fn set_idle_sleep(&mut self, minutes: u32) {
        if self
            .transcript
            .idle_sleep
            .is_none_or(|known| known == minutes)
        {
            return;
        }
        self.emit(Change::IdleSleep { minutes });
        let interval = (minutes > 0).then(|| Duration::from_secs(u64::from(minutes) * 60));
        self.idle.interval = interval;
        self.idle.sleep = self
            .idle
            .last_used
            .and_then(|used| self.idle.next_sleep(used));
    }

    pub(super) fn configure_idle(&mut self, minutes: u64) {
        self.idle.enabled = true;
        self.idle.interval = minutes
            .checked_mul(60)
            .filter(|s| *s > 0)
            .map(Duration::from_secs);
        self.idle.used(Instant::now());
    }

    /// Whether the chat went unused long enough to let go of what it can
    /// read back.
    pub(super) fn rests(&self) -> bool {
        // A running command writes to its entry, over and over.
        !self.runs.any() && (self.transcript.asleep || (self.idle.trimmed() && self.quiet()))
    }

    /// An update was installed: the chat sleeps sooner, unless it never does.
    pub(crate) fn update_waits(&mut self, now: Instant) {
        if self.idle.enabled && !self.idle.updating && !self.transcript.asleep {
            self.idle.updating = true;
            let soon = self.idle.next_sleep(now);
            self.idle.sleep = self.idle.sleep.min(soon);
        }
    }

    /// Whether the agent is stopped until the next prompt, and gone.
    pub(super) fn asleep(&self) -> bool {
        self.transcript.asleep && self.idle.retiring.is_none()
    }

    /// The chat goes on with its agent asleep, as the program before this
    /// one left it.
    pub(super) fn stay_asleep(&mut self) {
        self.emit(Change::Asleep { on: true });
        self.idle.sleep = None;
        // Only a completed turn let it sleep: woken and not used, it may again.
        self.idle.completed = true;
        self.shelve_later(Instant::now());
    }

    pub(super) fn quiet(&self) -> bool {
        self.transcript.status == Status::Idle
            && self.turn.is_none()
            && self.transcript.turn.is_none()
            && self.transcript.still_running() == 0
            && self.asked.is_empty()
            && self.transcript.permissions.is_empty()
            && self.transcript.queued.is_empty()
            && self.pending.is_empty()
            && self.steering.is_empty()
            && self.pending_switch.is_none()
            && self.once.is_none()
            && self.auth_runner.is_none()
            && !self.runs.any()
            && self.transcript.auth.is_none()
            && !self.carrying()
    }

    /// Lets go of image copies the conversation or its thread still has.
    /// Only the conversation tells which, so not while it is away: they went
    /// as it left, along with those made for a client that only attached.
    pub(super) fn release_images(&mut self) {
        if !self.shelf.holds() {
            self.media.release_cached_images(
                &self.transcript,
                self.keep.as_ref().is_some_and(super::keep::Keep::kept),
            );
        }
    }

    /// Returns true only when the caller should retire its current child.
    pub(crate) fn idle_at(
        &mut self,
        now: Instant,
        saved_and_quiet: impl FnOnce(Agent, &str) -> bool,
    ) -> bool {
        self.shelve_at(now);
        if self.idle.deadline().is_none_or(|at| now < at) {
            return false;
        }
        if !self.quiet() {
            self.idle.used(now);
            return false;
        }
        // Reconnecting clients can always obtain a snapshot or delta. Keep
        // entry sequence numbers, media locations and command deduplication.
        self.release_images();
        self.log = Default::default();
        self.log_bytes = 0;
        self.idle.trim = None;
        self.shelve_later(now);
        crate::memory::release();
        if self.idle.sleep.is_none_or(|at| now < at) {
            return false;
        }
        self.idle.sleep = self.idle.next_sleep(now);
        let (Some(agent @ (Agent::Codex | Agent::Claude)), Some(session)) =
            (self.config.harness, self.acp_session.as_ref())
        else {
            return false;
        };
        if !self.ready
            || !self.restarts()
            || !self.can_load_session
            || !self.idle.completed
            || self.temporary.deadline().is_some()
            || !matches!(self.config.given, crate::mcp::Given::Launched { .. })
            || self
                .transcript
                .draft
                .as_ref()
                .is_some_and(|d| !d.text.trim().is_empty())
            || !sheprd_chat_protocol::restore::session_id_is_plain(&session.0)
            || !saved_and_quiet(agent, &session.0)
        {
            return false;
        }
        let session = session.0.to_string();
        // Not before: a chat that cannot sleep would read it back each time.
        self.unshelve();
        self.config.load = Some(session);
        self.config.require_load = true;
        self.save_history(true);
        self.keep_entries();
        self.idle.retiring = Some(self.harness);
        self.harness = HarnessId(self.harness.0 + 1);
        self.idle.sleep = None;
        self.ready = false;
        self.emit(Change::Asleep { on: true });
        self.shelve_later(now);
        // `completed` stands: waking continues this very session, or fails.
        // A chat only looked at must be able to sleep again.
        true
    }

    /// Attaching to a sleeping chat is free. The person returning to it, a
    /// prompt, a draft, or an agent setting starts the handshake; prompts
    /// then follow the normal startup queue and deferred picks.
    pub(super) fn wake(&mut self) {
        if !self.transcript.asleep {
            return;
        }
        let Some(agent) = self.config.harness else {
            return;
        };
        self.emit(Change::Asleep { on: false });
        // Auto-accept remains in the live transcript and may change even
        // during launch. Do not restore an old value over a newer choice.
        let mut settings = Settings::of(agent, &self.transcript);
        settings.auto_accept = false;
        self.idle.waking = Some(settings);
        self.auth_attempted = false;
        self.auth_methods.clear();
        self.can_load_session = false;
        self.hook_steer.reset(false);
        self.status(Status::Starting);
        self.launch = Some(agent);
    }
}
