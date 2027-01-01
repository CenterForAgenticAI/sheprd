//! A time limit the person sets ("go for one hour, then stop"), kept by this
//! program rather than trusted to the agent. When it ends, the running turn
//! is cancelled, waiting prompts are held, and the agent's process is ended
//! with every tool it started. Nothing but the person starts it again.

use std::{
    collections::HashSet,
    path::PathBuf,
    time::{Duration, Instant},
};

use sheprd_chat_protocol::{
    Change, Command, CommandId, NoticeLevel, Origin, Rejection, SlashCommand, Status, Transcript,
    restore,
    time_limit::{self, MAX_SECONDS, MIN_SECONDS, TimeLimit},
};

use super::{ConnId, HarnessId, Session, Speaker, ThreadStart, Update, now_ms};

/// How long the agent may take to end its turn before its process is.
const GRACE: Duration = Duration::from_secs(5);
/// How long an agent started once the time was up may take to open its session.
const OPENING: Duration = Duration::from_secs(30);
/// How often the wall clock is looked at: a computer that slept past the end
/// wakes with its monotonic clock behind.
const CHECK: Duration = Duration::from_secs(5);
const MAX_FILE: u64 = 1024;
const HELP: &str =
    "/timer [1h | 45m | 1h30m] [PROMPT] sets when Sheprd stops this chat, /timer off lifts it.";

/// Where stopping the agent is, once the time is up.
#[derive(Clone, Copy, Debug, Default)]
enum Stopping {
    #[default]
    No,
    /// It started with the time already up, as when the program did, and ends
    /// once its session is open, which the next one then continues.
    Opening(Instant),
    /// Its turn was cancelled; its process ends then, or as the turn does.
    Asked(Instant),
    /// The program must end the process.
    Kill,
    /// The process is ending.
    Killed,
}

impl Stopping {
    /// Whether the agent is on its way out, whatever the person does next.
    fn ends_agent(self) -> bool {
        match self {
            Self::No | Self::Opening(_) => false,
            Self::Asked(_) | Self::Kill | Self::Killed => true,
        }
    }
}

/// Whose word a command is, which decides what it may do to the limit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Word {
    /// The person's own, who may do anything.
    Person,
    /// An agent's, a script's, or unknown: it may only shorten the time.
    Other,
}

#[derive(Debug, Default)]
pub(super) struct State {
    /// Connections of the chat's own agent, whatever they say they are.
    agents: HashSet<ConnId>,
    /// Where the limit is kept, for a chat that is a thread.
    file: Option<PathBuf>,
    /// The end by the monotonic clock, which setting the time cannot move.
    until: Option<Instant>,
    checked: Option<Instant>,
    stopping: Stopping,
}

impl State {
    /// Takes up the limit the chat had when it last ran.
    pub(super) fn open(start: Option<&ThreadStart>, transcript: &mut Transcript) -> Self {
        let file = start.map(|start| {
            let dir = start.dir.join("time-limits-v1");
            dir.join(format!("{}.json", start.id))
        });
        let mut state = Self {
            file,
            ..Self::default()
        };
        if let Some(limit) = state.read() {
            transcript.time_limit = Some(limit);
            state.count(limit, Instant::now());
        }
        state
    }

    /// The kept limit. One that cannot be read counts as reached: the chat
    /// then waits for the person rather than run without its limit.
    fn read(&self) -> Option<TimeLimit> {
        use std::io::Read as _;
        let mut bytes = Vec::new();
        let read = match std::fs::File::open(self.file.as_ref()?) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
            file => file.and_then(|file| file.take(MAX_FILE).read_to_end(&mut bytes)),
        };
        let limit = read.ok().and_then(|_| serde_json::from_slice(&bytes).ok());
        Some(limit.unwrap_or(TimeLimit {
            ends_ms: now_ms(),
            reached: true,
        }))
    }

    fn write(&self, limit: Option<TimeLimit>) -> anyhow::Result<()> {
        let Some((file, dir)) = self
            .file
            .as_ref()
            .and_then(|file| Some((file, file.parent()?)))
        else {
            return Ok(());
        };
        match limit {
            Some(limit) => restore::write_private(dir, file, &serde_json::to_vec(&limit)?)?,
            None => match std::fs::remove_file(file) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(error.into());
                }
                _ => {}
            },
        }
        Ok(())
    }

    fn count(&mut self, limit: TimeLimit, now: Instant) {
        let left = Duration::from_millis(limit.ends_ms.saturating_sub(now_ms()));
        self.until = (!limit.reached).then(|| now + left);
        self.checked = Some(now);
    }

    /// `conn` attached. It counts as `speaker`'s until it is closed, even
    /// once the chat no longer tells it anything.
    pub(super) fn heard(&mut self, conn: ConnId, speaker: Speaker) {
        if speaker == Speaker::Agent {
            self.agents.insert(conn);
        }
    }

    pub(super) fn left(&mut self, conn: ConnId) {
        self.agents.remove(&conn);
    }

    /// Whose word `command` from `conn` is.
    pub(super) fn word(&self, conn: ConnId, command: &Command) -> Word {
        let person = match command {
            _ if self.agents.contains(&conn) => false,
            Command::SetTimeLimit { loosen, .. } => *loosen,
            Command::ExtendTimeLimit { .. } | Command::Restart => true,
            Command::Prompt { origin, .. }
            | Command::PromptOnce {
                origin,
                relayed: false,
                ..
            } => origin.as_ref().is_some_and(Origin::is_person),
            Command::DeliverPrompt { origin, .. } => origin.is_person(),
            // Only clients with a button for it send it.
            Command::SendNow { .. } => true,
            _ => false,
        };
        if person { Word::Person } else { Word::Other }
    }

    /// The agent the limit stopped is no longer the chat's.
    pub(super) fn agent_gone(&mut self) -> bool {
        std::mem::take(&mut self.stopping).ends_agent()
    }

    /// The time left of `limit`, by whichever clock leaves less: setting the
    /// computer's back gives none.
    fn remaining(&self, limit: TimeLimit) -> Duration {
        let wall = Duration::from_millis(limit.ends_ms.saturating_sub(now_ms()));
        self.until.map_or(wall, |until| {
            wall.min(until.saturating_duration_since(Instant::now()))
        })
    }
}

impl<R: FnMut(Update)> Session<R> {
    /// Whether the time is up: no prompt goes until the person writes.
    pub(super) fn time_is_up(&self) -> bool {
        self.transcript
            .time_limit
            .is_some_and(|limit| limit.reached)
    }

    /// Whether [`Self::tick`] at `now` is the one that stops the chat.
    pub(crate) fn time_ends(&self, now: Instant) -> bool {
        self.ends_at(now, now_ms()).is_some()
    }

    /// The limit, when either clock says it ended.
    fn ends_at(&self, now: Instant, wall: u64) -> Option<TimeLimit> {
        let (limit, until) = (self.transcript.time_limit?, self.time_limit.until?);
        (now >= until || wall >= limit.ends_ms).then_some(limit)
    }

    /// Whether the agent is on its way out, so a prompt waits for the next.
    pub(crate) fn stopping_agent(&self) -> bool {
        self.time_limit.stopping.ends_agent()
    }

    pub(super) fn time_limit_deadline(&self) -> Option<Instant> {
        let state = &self.time_limit;
        match state.stopping {
            Stopping::Opening(_) if self.ready => Some(Instant::now()),
            Stopping::Opening(at) => Some(at),
            Stopping::Asked(_) if self.turn.is_none() => Some(Instant::now()),
            Stopping::Asked(at) => Some(at),
            // `take_kill` follows the tick that chose it.
            Stopping::Kill => Some(Instant::now()),
            Stopping::No | Stopping::Killed => {
                let until = state.until?;
                Some(until.min(state.checked.map_or(until, |at| at + CHECK)))
            }
        }
    }

    pub(super) fn poll_time_limit(&mut self, now: Instant) {
        self.poll_time_limit_at(now, now_ms());
    }

    pub(super) fn poll_time_limit_at(&mut self, now: Instant, wall: u64) {
        let due = match self.time_limit.stopping {
            Stopping::Opening(at) => self.ready || now >= at,
            Stopping::Asked(at) => self.turn.is_none() || now >= at,
            Stopping::No | Stopping::Kill | Stopping::Killed => false,
        };
        if due {
            self.time_limit.stopping = Stopping::Kill;
        }
        self.time_limit.checked = Some(now);
        if let Some(limit) = self.ends_at(now, wall) {
            self.stop_for_time(limit, now);
        }
    }

    /// An agent starts. With the time up, also if it ended while no program
    /// ran, it only opens its session. Where the chat could not start it again,
    /// it stays instead, without prompts, for the person to go on with.
    pub(super) fn agent_starts(&mut self) {
        let now = Instant::now();
        if let Some(limit) = self.ends_at(now, now_ms()) {
            self.stop_for_time(limit, now);
        }
        if self.time_is_up() {
            self.time_limit.stopping = match self.restarts() {
                true => Stopping::Opening(now + OPENING),
                false => Stopping::No,
            };
        }
    }

    fn stop_for_time(&mut self, limit: TimeLimit, now: Instant) {
        self.unshelve();
        // First, so nothing the stop sets off sends another prompt.
        self.change_time_limit(Some(TimeLimit {
            reached: true,
            ..limit
        }));
        self.pending_switch = None;
        self.hold_queue();
        // Its failure ends nothing: the process goes either way.
        let _ = self.stop_turn();
        self.notice(
            NoticeLevel::Info,
            "Time is up: Sheprd stopped this chat. Send a message to go on.".into(),
        );
        // Asleep or exited, there is no process, and none starts by itself.
        if !self.transcript.asleep && !matches!(self.transcript.status, Status::Exited { .. }) {
            self.time_limit.stopping = Stopping::Asked(now + GRACE);
        }
    }

    /// Whether the program must end the agent's process and its tools now.
    pub(crate) fn take_kill(&mut self) -> bool {
        let kill = matches!(self.time_limit.stopping, Stopping::Kill);
        if kill {
            self.time_limit.stopping = Stopping::Killed;
        }
        kill
    }

    /// There was no process to end, as while one was still to start.
    pub(crate) fn nothing_to_kill(&mut self) {
        if self.stopping_agent() && matches!(self.transcript.status, Status::Starting) {
            // Its launch may still wait for the agent before it to end, and
            // is not for the chat's agent any more once that changes.
            self.harness = HarnessId(self.harness.0 + 1);
            self.exited(None, &[]);
            return;
        }
        if self.time_limit.agent_gone() {
            self.next_queued();
        }
    }

    fn change_time_limit(&mut self, limit: Option<TimeLimit>) {
        if let Err(error) = self.time_limit.write(limit) {
            let said = match limit {
                Some(_) => "The time limit holds, but not if this chat's program restarts",
                None => "The time limit is off, but returns if this chat's program restarts",
            };
            self.notice(NoticeLevel::Warning, format!("{said}: {error}"));
        }
        self.time_limit.until = None;
        // The person goes on before an agent still opening was ended.
        if let Stopping::Opening(_) = self.time_limit.stopping
            && limit.is_none_or(|limit| !limit.reached)
        {
            self.time_limit.stopping = Stopping::No;
        }
        if let Some(limit) = limit {
            self.time_limit.count(limit, Instant::now());
        }
        if self.transcript.time_limit != limit {
            self.emit(Change::TimeLimit { limit });
        }
    }

    /// Sets, moves, or lifts the limit. Only the person's word gives more
    /// time than was left.
    pub(super) fn set_time_limit(
        &mut self,
        seconds: Option<u32>,
        word: Word,
    ) -> Result<(), Rejection> {
        if seconds.is_some_and(|seconds| !(MIN_SECONDS..=MAX_SECONDS).contains(&seconds)) {
            return Err(Rejection::Other);
        }
        let limit = seconds.map(|seconds| TimeLimit {
            ends_ms: now_ms().saturating_add(u64::from(seconds) * 1000),
            reached: false,
        });
        if word == Word::Other
            && let Some(current) = self.transcript.time_limit
            && (current.reached
                || seconds.is_none_or(|seconds| {
                    Duration::from_secs(seconds.into()) > self.time_limit.remaining(current)
                }))
        {
            return Err(Rejection::TimeLimit);
        }
        self.change_time_limit(limit);
        Ok(())
    }

    /// Moves the end of a running limit `seconds` later, at most
    /// [`MAX_SECONDS`] from now. Counted from the end itself, so the clock of
    /// the device that asks does not matter.
    pub(super) fn extend_time_limit(&mut self, seconds: u32, word: Word) -> Result<(), Rejection> {
        if !(1..=MAX_SECONDS).contains(&seconds) {
            return Err(Rejection::Other);
        }
        let limit = self.transcript.time_limit.ok_or(Rejection::Other)?;
        if word == Word::Other || limit.reached {
            return Err(Rejection::TimeLimit);
        }
        let more = Duration::from_secs(seconds.into());
        let left =
            (self.time_limit.remaining(limit) + more).min(Duration::from_secs(MAX_SECONDS.into()));
        let left = u64::try_from(left.as_millis()).unwrap_or(u64::MAX);
        self.change_time_limit(Some(TimeLimit {
            ends_ms: now_ms().saturating_add(left),
            ..limit
        }));
        Ok(())
    }

    /// Sets a reached limit aside while `command` runs, when the person
    /// writes, sends a held prompt, or restarts the agent: they are back. What an
    /// automation, an agent, a guest, or Auto sends lifts nothing.
    /// [`Self::settle_lift`] must follow with the limit returned.
    pub(super) fn begin_lift(&mut self, command: &Command, word: Word) -> Option<TimeLimit> {
        if word == Word::Other || !self.time_is_up() {
            return None;
        }
        let writes = match command {
            Command::Prompt { text, .. } | Command::DeliverPrompt { text, .. } => {
                !matches!(text.split_whitespace().next(), Some("/timer" | "/budget"))
            }
            Command::PromptOnce { .. } | Command::SendNow { .. } | Command::Restart => true,
            _ => false,
        };
        if writes {
            self.transcript.time_limit.take()
        } else {
            None
        }
    }

    /// Lifts the limit [`Self::begin_lift`] set aside if the command was
    /// accepted, and otherwise puts it back as it was.
    pub(super) fn settle_lift(&mut self, limit: Option<TimeLimit>, accepted: bool) {
        if limit.is_none() {
            return;
        }
        self.transcript.time_limit = limit;
        if !accepted {
            return;
        }
        self.change_time_limit(None);
        // A held prompt, unlike a new one, does not start the agent.
        if matches!(self.transcript.status, Status::Exited { .. }) && self.restarts() {
            self.restart();
        }
    }

    pub(super) fn add_timer_command(&self, commands: &mut Vec<SlashCommand>) {
        if !commands.iter().any(|command| command.name == "timer") {
            commands.push(SlashCommand {
                name: "timer".into(),
                description: "Have Sheprd stop this chat after a time, whatever it does".into(),
                hint: Some("1h [prompt] | off".into()),
            });
        }
    }

    /// Runs `/timer`, and returns the prompt to send: what follows the time,
    /// or `text` itself when it is no such command; `None` for nothing. Files
    /// sent along (`attached`) go as a prompt even with no words.
    pub(super) fn timer_command(
        &mut self,
        text: String,
        origin: Option<&Origin>,
        word: Word,
        attached: bool,
    ) -> Result<Option<String>, Rejection> {
        if origin.is_some_and(|origin| origin.guest.is_some()) {
            return Ok(Some(text));
        }
        let mut parts = text.trim_start().splitn(3, char::is_whitespace);
        if parts.next() != Some("/timer") {
            return Ok(Some(text));
        }
        let (time, rest) = (
            parts.next().unwrap_or(""),
            parts.next().unwrap_or("").trim(),
        );
        let seconds = match time {
            "off" if rest.is_empty() => None,
            time => match time_limit::parse(time) {
                Some(seconds) => Some(seconds),
                None => {
                    let left = self.transcript.time_limit.map(|limit| match limit.reached {
                        true => "Time is up. ".to_owned(),
                        false => {
                            let left = time_limit::clock(limit.left(now_ms()));
                            format!("Sheprd stops this chat in {left}. ")
                        }
                    });
                    let text = format!("{}{HELP}", left.unwrap_or_default());
                    self.notice(NoticeLevel::Info, text);
                    // Refused, the sender still has the files.
                    return if attached {
                        Err(Rejection::Other)
                    } else {
                        Ok(None)
                    };
                }
            },
        };
        self.set_time_limit(seconds, word)?;
        let said = match seconds {
            None => "Time limit lifted.".into(),
            Some(seconds) => {
                let left = time_limit::clock(u64::from(seconds));
                format!("Sheprd stops this chat in {left}, whatever it is doing.")
            }
        };
        self.notice(NoticeLevel::Info, said);
        Ok((attached || !rest.is_empty()).then(|| rest.to_owned()))
    }

    /// The prompts the person sent while the agent was being stopped, which
    /// the next one gets.
    pub(super) fn sent_meanwhile(&self) -> Vec<CommandId> {
        let queued = self.transcript.queued.iter();
        queued.filter(|row| !row.held).map(|row| row.id).collect()
    }

    /// Starts the agent again for prompts `sent` while it was stopped.
    pub(super) fn go_on_with(&mut self, sent: &[CommandId]) {
        let mut queued = self.transcript.queued.clone();
        let mut any = false;
        for row in queued.iter_mut().filter(|row| sent.contains(&row.id)) {
            row.held = false;
            any = true;
        }
        if any && self.restarts() {
            self.update_queue(queued);
            self.restart();
        }
    }
}
