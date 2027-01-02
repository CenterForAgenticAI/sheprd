//! How much of the agent's plan is used, for budgets that stop at a share of
//! it. The service is asked on a thread of its own. Until it answers, prompts
//! wait in the queue, as they do while an agent starts.

use super::{Session, Update, policy::Edit};
use sheprd_chat_protocol::{Agent, CommandId, NoticeLevel, Rejection};
use sheprd_usage::{Provider, recent::Reading, registry};
use std::{
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant, SystemTime},
};

/// How long the last reading stands in for one that cannot be made.
const STALE: Duration = Duration::from_secs(15 * 60);
/// How long a failure stands before the service is asked again.
const RETRY: Duration = sheprd_usage::recent::RETRY;
/// How long an answer settles what waited on it, however old it says it is,
/// so a prompt never sets off one read after another.
const SETTLED: Duration = Duration::from_secs(10);
/// How often an answer under way is looked for.
const CHECK: Duration = Duration::from_millis(100);
/// How long an answer may take, so no prompt waits on one forever.
const PATIENCE: Duration = Duration::from_secs(30);

/// How a plan is read: [`read`] outside tests.
pub(in crate::session) type Read =
    Arc<dyn Fn(Agent, Provider) -> Result<Reading, String> + Send + Sync>;

/// What is known of the plan when a budget is judged.
#[derive(Clone, Debug)]
pub(super) enum View {
    Known(Reading),
    /// The plan cannot be read, and why.
    Unknown(String),
    /// It has to be read before a prompt goes.
    Unread,
}

struct Asking {
    provider: Provider,
    answer: Receiver<Result<Reading, String>>,
    next: Instant,
    until: Instant,
}

pub(in crate::session) struct Plan {
    pub(in crate::session) read: Read,
    /// When the last answer came.
    pub(in crate::session) answered: Option<Instant>,
    asking: Option<Asking>,
    failed: Option<(Provider, Instant, String)>,
    pub(in crate::session) last: Option<Reading>,
    /// A `/budget` command that needs the reading under way.
    pub(super) waiting: Option<(CommandId, Option<Edit>)>,
    /// Queued prompts to send now once the plan is read, each after the
    /// command that asked. Holding or recovering the queue forgets them.
    pub(in crate::session) sending: Vec<(CommandId, CommandId)>,
}

impl Default for Plan {
    fn default() -> Self {
        Self {
            read: Arc::new(read),
            answered: None,
            asking: None,
            failed: None,
            last: None,
            waiting: None,
            sending: Vec::new(),
        }
    }
}

/// The service whose plan `agent` spends. OMP, OpenCode and Pi run models of many
/// providers, so none of them is theirs to judge by.
pub(in crate::session) fn provider(agent: Agent) -> Option<Provider> {
    match agent {
        Agent::Moltis | Agent::Omp | Agent::Opencode | Agent::Pi => None,
        Agent::Antigravity
        | Agent::Claude
        | Agent::Codex
        | Agent::Copilot
        | Agent::Gemini
        | Agent::Kimi
        | Agent::Muse => registry::find(agent.name()),
    }
}

fn read(agent: Agent, provider: Provider) -> Result<Reading, String> {
    // Claude Code prefers a key to its sign-in, whose plan it then spends
    // nothing of.
    const KEY: &str = "ANTHROPIC_API_KEY";
    if agent == Agent::Claude
        && (std::env::var_os(KEY).is_some_and(|key| !key.is_empty())
            || crate::agent_auth::saved_env(agent)
                .iter()
                .any(|(name, _)| name == KEY))
    {
        return Err("it runs on an API key, which has no plan limits".into());
    }
    sheprd_usage::recent::read(provider).map_err(|error| error.to_string())
}

impl Plan {
    pub(super) fn view(&self, agent: Option<Agent>) -> View {
        let Some(provider) = agent.and_then(provider) else {
            return View::Unknown("this agent has no plan that can be read".into());
        };
        if self.due(provider) {
            return View::Unread;
        }
        let now = SystemTime::now();
        match (&self.last, &self.failed) {
            (Some(last), _) if last.provider == provider && last.within(STALE, now) => {
                View::Known(last.clone())
            }
            (_, Some((failed, _, why))) if *failed == provider => View::Unknown(why.clone()),
            _ => View::Unread,
        }
    }

    /// Whether the provider has to be asked before its plan can be judged.
    fn due(&self, provider: Provider) -> bool {
        let settled = self.answered.is_some_and(|at| at.elapsed() < SETTLED);
        let known = self.last.as_ref().is_some_and(|last| {
            last.provider == provider && (settled || last.fresh(SystemTime::now()))
        });
        let failed = self
            .failed
            .as_ref()
            .is_some_and(|(failed, at, _)| *failed == provider && at.elapsed() < RETRY);
        !known && !failed
    }

    /// Asks for `agent`'s plan unless what is known will do; whether an
    /// answer is on its way.
    pub(super) fn ask(&mut self, agent: Option<Agent>) -> bool {
        let Some((agent, provider)) = agent.and_then(|agent| Some((agent, provider(agent)?)))
        else {
            return false;
        };
        if self
            .asking
            .as_ref()
            .is_some_and(|asking| asking.provider == provider)
        {
            return true;
        }
        if !self.due(provider) {
            return false;
        }
        let (sender, answer) = mpsc::channel();
        let read = Arc::clone(&self.read);
        let started = std::thread::Builder::new()
            .name("acp-plan-usage".into())
            .spawn(move || {
                let _ = sender.send(read(agent, provider));
            });
        let now = Instant::now();
        if let Err(error) = started {
            self.failed = Some((provider, now, error.to_string()));
            return false;
        }
        self.asking = Some(Asking {
            provider,
            answer,
            next: now + CHECK,
            until: now + PATIENCE,
        });
        true
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.asking.as_ref().map(|asking| asking.next)
    }

    /// Takes the answer under way; whether it came, or was given up on.
    fn poll(&mut self, now: Instant) -> bool {
        let Some(asking) = &mut self.asking else {
            return false;
        };
        let answer = match asking.answer.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Disconnected) => Err("the read ended without an answer".into()),
            Err(TryRecvError::Empty) if now >= asking.until => {
                Err("the service took too long to answer".into())
            }
            Err(TryRecvError::Empty) => {
                asking.next = now + CHECK;
                return false;
            }
        };
        let provider = asking.provider;
        self.asking = None;
        match answer {
            Ok(reading) => {
                self.answered = Some(now);
                self.failed = None;
                self.last = Some(reading);
            }
            Err(why) => self.failed = Some((provider, now, why)),
        }
        true
    }

    /// Whether queued prompt `id` goes once the plan is read.
    pub(in crate::session) fn sends(&self, id: CommandId) -> bool {
        self.sending.iter().any(|(_, waiting)| *waiting == id)
    }
}

impl<R: FnMut(Update)> Session<R> {
    /// Whether a prompt has to wait until the plan its budget limits is
    /// read, which this asks for. The answer sends what waited, or holds it.
    pub(in crate::session) fn waits_for_plan(&mut self) -> bool {
        if self.budget.plan.waiting.is_some() {
            return true;
        }
        let limited = self
            .budget
            .account()
            .is_some_and(|account| account.limits_plan());
        limited && self.budget.plan.ask(self.config.harness)
    }

    /// Sends queued prompt `id` now, as asked during a turn, once the plan
    /// is read. The receipt is saved first: once acknowledged, the command
    /// never releases the prompt again, even when a restart comes before the
    /// reading and recovers it held.
    pub(in crate::session) fn send_after_plan(
        &mut self,
        receipt: CommandId,
        id: CommandId,
    ) -> Result<(), Rejection> {
        self.save_queue(&self.transcript.queued.clone(), Some(receipt))?;
        if self.budget.plan.sends(id) {
            return Ok(());
        }
        self.budget.plan.sending.push((receipt, id));
        self.notice(
            NoticeLevel::Info,
            format!(
                "Reading your {} plan usage before sending…",
                self.config.agent
            ),
        );
        Ok(())
    }

    pub(in crate::session) fn poll_plan(&mut self, now: Instant) {
        if !self.budget.plan.poll(now) {
            return;
        }
        let command = self.budget.plan.waiting.take();
        let answered = command.is_some();
        let sending = std::mem::take(&mut self.budget.plan.sending);
        if let Some((id, edit)) = command {
            self.change_budget(id, edit);
        }
        // A chat handed to another computer since sends nothing here.
        let sending = sending.into_iter().filter(|_| !self.transcript.read_only);
        for (receipt, id) in sending.collect::<Vec<_>>() {
            // The turn's end may have sent it already, and one held at the
            // cap says so itself, for all of them.
            if self.send_now(receipt, id) == Err(Rejection::NotReady) {
                break;
            }
        }
        // A running turn finishes; its end judges the plan. The command's
        // own answer already says when the budget is used up.
        if self.turn.is_some() || (!answered && self.check_budget().is_err()) {
            return;
        }
        self.next_queued();
    }
}
