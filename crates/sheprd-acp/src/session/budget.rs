//! A kept thread and the delegated threads it starts share a task budget.
//! Admission is independent of how the queue is stored.
pub(super) mod plan;
mod policy;
mod store;

use super::{Session, Update};
use plan::{Plan, View};
use policy::{Account, BudgetPolicy, Caps, Edit, Limits};
use sheprd_chat_protocol::{
    Agent, CommandId, EndpointId, NoticeLevel, Rejection, SlashCommand, TurnSummary,
    thread::{self, ThreadId},
};
use store::{Error, Store};

const HELP: &str = "/budget [set|extend turns=N tokens=N seconds=N plan=N% session=N% weekly=N% | pause | resume | off]. Use any positive limits. Plan limits count everything your account used. Set replaces them, extend raises totals. Held prompts need Send Now.";

#[derive(Default)]
pub(super) struct State {
    store: Option<Store>,
    active: Option<Reservation>,
    pub(super) plan: Plan,
}

struct Reservation {
    root: ThreadId,
    _lease: thread::Lock,
    started_ms: u64,
    before_usd: Option<u64>,
}

fn current(store: &Store) -> Result<Account, Error> {
    let root = store.root()?;
    match store.load(root)? {
        Some(a) => Ok(a),
        None if root == store.member => Ok(Account::new(root)),
        None => Err(Error::Invalid),
    }
}

pub(crate) fn show(id: ThreadId, json: bool) -> anyhow::Result<()> {
    let dir = thread::threads_dir().ok_or(Error::Invalid)?;
    let account = current(&Store::new(&dir, id))?;
    // What a chat read last; this command asks no service itself.
    let plan = thread::Record::read(&thread::record_path(&dir, &id))
        .ok()
        .and_then(|record| plan::provider(record.thread.current()?.agent))
        .and_then(sheprd_usage::recent::last)
        .map_or(View::Unread, View::Known);
    let caps = Caps { plan };
    if json {
        println!(
            "{}",
            serde_json::json!({"budget":account.summary(), "pause_reason":caps.pause_reason(&account)})
        );
    } else {
        println!("{}", account.report(&caps));
    }
    Ok(())
}

impl State {
    pub(super) fn new(start: Option<&super::ThreadStart>) -> Self {
        Self {
            store: start.map(|s| Store::new(&s.dir, s.id)),
            active: None,
            plan: Plan::default(),
        }
    }

    pub(super) fn deadline(&self) -> Option<std::time::Instant> {
        self.plan.deadline()
    }

    fn account(&self) -> Option<Account> {
        current(self.store.as_ref()?).ok()
    }

    fn caps(&self, agent: Option<Agent>) -> Caps {
        Caps {
            plan: self.plan.view(agent),
        }
    }

    fn admit(
        &mut self,
        endpoint: Option<&EndpointId>,
        before_usd: Option<u64>,
        caps: &Caps,
    ) -> Result<Option<Account>, Error> {
        let Some(store) = &self.store else {
            return Ok(None);
        };
        let account = current(store)?;
        if !account.enabled() {
            return Ok(None);
        }
        let root = account.thread;
        let (account, reservation) = store.update(root, false, |a| {
            if caps.pause_reason(a).is_some() {
                return Ok(None);
            }
            if a.pending().len() >= 64 {
                return Err(Error::Full);
            }
            let lease = store.lease()?;
            let started_ms = super::now_ms();
            if let Some(chat) = endpoint {
                store.publish(chat, started_ms, root)?;
            }
            a.reserve(store.member);
            Ok(Some(Reservation {
                root,
                _lease: lease,
                started_ms,
                before_usd,
            }))
        })?;
        self.active = reservation;
        Ok(self.active.is_none().then_some(account))
    }
}

impl<R: FnMut(Update)> Session<R> {
    fn usd(&self) -> Option<u64> {
        let cost = self.transcript.usage.as_ref()?.cost.as_ref()?;
        cost.currency
            .eq_ignore_ascii_case("USD")
            .then_some(cost.micros)
    }

    pub(super) fn add_budget_command(&self, commands: &mut Vec<SlashCommand>) {
        if self.budget.store.is_some() && !commands.iter().any(|c| c.name == "budget") {
            commands.push(SlashCommand {
                name: "budget".into(),
                description: "View or limit task turns, tokens, time and plan use".into(),
                hint: Some("set | extend | pause | resume | off".into()),
            });
        }
    }

    pub(super) fn budget_command(&mut self, id: CommandId, text: &str) -> bool {
        let mut words = text.split_whitespace();
        if words.next() != Some("/budget") {
            return false;
        }
        if self.budget.store.is_none() {
            self.notice(
                NoticeLevel::Warning,
                "Task budgets need a kept chat thread.".into(),
            );
            return true;
        }
        let words: Vec<_> = words.take(8).collect();
        let edit = match words.as_slice() {
            [] => None,
            ["pause"] => Some(Edit::Pause),
            ["resume"] => Some(Edit::Resume),
            ["off"] => Some(Edit::Off),
            [op @ ("set" | "extend"), rest @ ..] if let Some(caps) = Limits::parse(rest) => {
                Some(if *op == "set" {
                    Edit::Set(caps)
                } else {
                    Edit::Extend(caps)
                })
            }
            _ => {
                self.notice(NoticeLevel::Info, HELP.into());
                return true;
            }
        };
        let reads = match &edit {
            Some(Edit::Set(caps) | Edit::Extend(caps)) => caps.plan(),
            None => self.budget.account().is_some_and(|a| a.limits_plan()),
            Some(Edit::Pause | Edit::Resume | Edit::Off) => false,
        };
        if self.budget.plan.waiting.is_some() {
            self.notice(
                NoticeLevel::Info,
                "Still reading your plan usage. Try again in a moment.".into(),
            );
        } else if reads && self.budget.plan.ask(self.config.harness) {
            self.budget.plan.waiting = Some((id, edit));
            self.notice(
                NoticeLevel::Info,
                format!("Reading your {} plan usage…", self.config.agent),
            );
        } else {
            self.change_budget(id, edit);
        }
        true
    }

    /// Makes the change, or none, and says how the budget stands. A plan cap
    /// that cannot be judged is refused rather than kept.
    fn change_budget(&mut self, id: CommandId, edit: Option<Edit>) {
        let caps = self.budget.caps(self.config.harness);
        if let Some(Edit::Set(limits) | Edit::Extend(limits)) = &edit
            && limits.plan()
            && let Some(why) = limits.unreadable(&caps.plan)
        {
            self.notice(
                NoticeLevel::Warning,
                format!("Budget unchanged. Your plan usage cannot be limited: {why}."),
            );
            return;
        }
        let Some(store) = &self.budget.store else {
            return;
        };
        let result = current(store).and_then(|account| {
            if let Some(edit) = edit {
                if account.thread != store.member {
                    return Err(Error::Inherited(account.thread));
                }
                return store
                    .update(account.thread, true, |a| {
                        a.edit(id, edit).then_some(()).ok_or(Error::Extend)
                    })
                    .map(|(a, _)| a);
            }
            Ok(account)
        });
        match result {
            Ok(a) => {
                if caps.pause_reason(&a).is_some() {
                    self.hold_queue();
                }
                self.notice(NoticeLevel::Info, format!("{}\n{HELP}", a.report(&caps)));
            }
            Err(error) => self.notice(NoticeLevel::Warning, error.to_string()),
        }
    }

    pub(super) fn inherit_budget(&mut self) -> bool {
        if let (Some(store), Some(task)) = (&self.budget.store, &self.transcript.delegation)
            && let Err(error) = store.inherit(&task.parent)
        {
            self.notice(
                NoticeLevel::Error,
                format!("Delegated brief withheld: {error}"),
            );
            return false;
        }
        true
    }

    pub(super) fn check_budget(&mut self) -> Result<(), Rejection> {
        if self.time_is_up() {
            return Err(Rejection::TimeLimit);
        }
        let Some(store) = &self.budget.store else {
            return Ok(());
        };
        let caps = self.budget.caps(self.config.harness);
        let result = current(store).map(|a| caps.pause_reason(&a).map(|_| a));
        self.budget_result(result, &caps)
    }

    /// Whether the budget or the time limit takes no prompt now, without a word of it to the
    /// person.
    pub(super) fn budget_paused(&self) -> bool {
        if self.time_is_up() {
            return true;
        }
        let caps = self.budget.caps(self.config.harness);
        self.budget.store.as_ref().is_some_and(|store| {
            current(store).map_or(true, |account| caps.pause_reason(&account).is_some())
        })
    }

    pub(super) fn reserve_budget(&mut self) -> Result<(), Rejection> {
        if self.time_is_up() {
            return Err(Rejection::TimeLimit);
        }
        let caps = self.budget.caps(self.config.harness);
        let usd = self.usd();
        let result = self.budget.admit(self.pod_chat.as_ref(), usd, &caps);
        self.budget_result(result, &caps)
    }

    fn budget_result(
        &mut self,
        result: Result<Option<Account>, Error>,
        caps: &Caps,
    ) -> Result<(), Rejection> {
        let text = match result {
            Ok(None) => return Ok(()),
            Ok(Some(a)) => a.report(caps),
            Err(error) => format!("Dispatch paused: {error}"),
        };
        self.hold_queue();
        self.notice(NoticeLevel::Warning, text);
        Err(Rejection::NotReady)
    }

    pub(super) fn budget_start(&self) -> u64 {
        self.budget
            .active
            .as_ref()
            .map_or_else(super::now_ms, |r| r.started_ms)
    }

    /// Only before a prompt can have reached a provider. Ambiguous transport
    /// loss keeps the reservation and records unknown usage instead.
    pub(super) fn refund_budget(&mut self) {
        let (Some(active), Some(store)) = (self.budget.active.take(), &self.budget.store) else {
            return;
        };
        if let Err(error) = store.update(active.root, false, |a| {
            a.refund(store.member);
            Ok(())
        }) {
            self.notice(
                NoticeLevel::Error,
                format!("Could not return reserved turn: {error}"),
            );
        }
    }

    pub(super) fn finish_budget(&mut self, summary: Option<&TurnSummary>) {
        let (Some(active), Some(store)) = (self.budget.active.take(), &self.budget.store) else {
            return;
        };
        let usd = active
            .before_usd
            .and_then(|before| self.usd()?.checked_sub(before))
            .filter(|d| *d > 0);
        let caps = self.budget.caps(self.config.harness);
        let result = store
            .update(active.root, false, |a| {
                a.finish(store.member, summary, usd);
                Ok(())
            })
            .map(|(a, _)| caps.pause_reason(&a).map(|_| a));
        if self.budget_result(result, &caps).is_ok() {
            // Reads what this turn used, so a cap it reached shows now.
            self.waits_for_plan();
        }
    }
}
