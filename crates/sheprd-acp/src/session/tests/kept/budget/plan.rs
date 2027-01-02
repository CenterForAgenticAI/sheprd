//! Budgets that stop at a share of the agent's plan.

use super::*;
use sheprd_usage::{
    Provider, Text,
    model::{Kind, SESSION, Window},
    recent::Reading,
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};

/// What the service answers, and how often it was asked.
#[derive(Clone)]
struct Service {
    answer: Arc<Mutex<Result<Vec<Window>, String>>>,
    asked: Arc<AtomicUsize>,
}

fn window(kind: Kind, used: f64) -> Window {
    let resets = SystemTime::now() + Duration::from_secs(3_600);
    Window::new(kind, used, Some(resets), Some(SESSION))
}

fn usage(session: f64, weekly: f64) -> Result<Vec<Window>, String> {
    Ok(vec![
        window(Kind::Session, session),
        window(Kind::Weekly, weekly),
    ])
}

impl Service {
    fn new(answer: Result<Vec<Window>, String>) -> Self {
        Self {
            answer: Arc::new(Mutex::new(answer)),
            asked: Arc::default(),
        }
    }

    fn give(&self, h: &mut Harness) {
        let service = self.clone();
        h.session.budget.plan.read = Arc::new(move |_, provider: Provider| {
            service.asked.fetch_add(1, Ordering::SeqCst);
            let windows = service.answer.lock().unwrap().clone()?;
            Ok(Reading {
                provider,
                read_at: SystemTime::now(),
                windows,
            })
        });
    }

    fn says(&self, answer: Result<Vec<Window>, String>) {
        *self.answer.lock().unwrap() = answer;
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

/// Lets `minutes` go by for what the chat last read.
fn pass(h: &mut Harness, minutes: u64) {
    let plan = &mut h.session.budget.plan;
    plan.answered = None;
    plan.last.as_mut().unwrap().read_at -= Duration::from_secs(minutes * 60);
}

/// Runs the session's timer until the answer under way came.
fn settle(h: &mut Harness) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while h.session.budget.deadline().is_some() {
        assert!(Instant::now() < deadline, "no answer");
        std::thread::sleep(Duration::from_millis(1));
        h.session.tick(Instant::now());
    }
}

fn chat(service: &Service) -> (tempfile::TempDir, Harness) {
    let dir = tempfile::tempdir().unwrap();
    let mut h = kept(dir.path(), ThreadId::random(), None);
    service.give(&mut h);
    (dir, h)
}

fn last(h: &mut Harness) -> String {
    h.notices().pop().unwrap().1
}

fn request(h: &mut Harness) -> i64 {
    h.last_request("session/prompt")["id"].as_i64().unwrap()
}

#[test]
fn a_cap_holds_work_once_the_plan_reaches_it_and_never_stops_a_turn() {
    let service = Service::new(usage(40., 20.));
    let (_dir, mut h) = chat(&service);
    send(&mut h, "/budget set plan=80%");
    assert!(last(&mut h).contains("Reading your"));
    // Sent before the cap stands, so it must not slip past it.
    send(&mut h, "one");
    assert!(h.prompts.borrow().is_empty());
    assert_eq!(h.transcript().queued.len(), 1);
    settle(&mut h);
    let notices = h.notices();
    assert!(
        notices
            .iter()
            .any(|n| n.1.contains("Plan used: Session 40% / 80%, resets in")
                && n.1.contains("Weekly 20% / 80%")),
        "{notices:?}"
    );
    assert_eq!(*h.prompts.borrow(), ["one"]);

    service.says(usage(82., 20.));
    let queued = send(&mut h, "two");
    assert_eq!(h.transcript().status, Status::Working);
    let turn = request(&mut h);
    pass(&mut h, 6);
    h.respond(turn, result(5));
    settle(&mut h);
    assert_eq!(*h.prompts.borrow(), ["one"]);
    assert!(h.transcript().queued[0].held);
    assert!(last(&mut h).contains("plan limit, Claude session at 82% of a 80% cap, resets in"));

    // Raising the cap sends nothing by itself, as for every other limit.
    send(&mut h, "/budget extend plan=90");
    settle(&mut h);
    assert_eq!(*h.prompts.borrow(), ["one"]);
    h.command(1, Command::SendNow { id: queued });
    settle(&mut h);
    assert_eq!(*h.prompts.borrow(), ["one", "two"]);
}

#[test]
fn reaching_the_cap_is_said_even_with_nothing_queued() {
    let service = Service::new(usage(40., 20.));
    let (_dir, mut h) = chat(&service);
    send(&mut h, "/budget set weekly=50");
    settle(&mut h);
    send(&mut h, "one");
    settle(&mut h);
    let turn = request(&mut h);
    service.says(usage(99., 50.));
    pass(&mut h, 6);
    h.respond(turn, result(5));
    settle(&mut h);
    // The session window has no cap of its own here.
    assert!(last(&mut h).contains("Claude weekly at 50% of a 50% cap"));
}

#[test]
fn a_fresh_reading_serves_several_prompts() {
    let service = Service::new(usage(10., 10.));
    let (_dir, mut h) = chat(&service);
    send(&mut h, "/budget set plan=80");
    settle(&mut h);
    for text in ["one", "two", "three"] {
        let turn = prompt(&mut h, 1, text);
        h.respond(turn, result(5));
    }
    assert_eq!(*h.prompts.borrow(), ["one", "two", "three"]);
    assert_eq!(service.asked(), 1);
}

#[test]
fn a_chat_without_a_plan_cap_never_asks() {
    let service = Service::new(usage(100., 100.));
    let (_dir, mut h) = chat(&service);
    send(&mut h, "/budget set turns=5");
    let turn = prompt(&mut h, 1, "one");
    h.respond(turn, result(5));
    assert!(!status(&mut h).contains("Plan used"));
    assert_eq!(service.asked(), 0);
}

#[test]
fn a_plan_that_cannot_be_read_refuses_the_cap_and_keeps_the_budget() {
    let service = Service::new(Err("no sign-in".into()));
    let (_dir, mut h) = chat(&service);
    send(&mut h, "/budget set turns=3");
    send(&mut h, "/budget set plan=80");
    settle(&mut h);
    let refused = last(&mut h);
    assert!(refused.contains("Budget unchanged"), "{refused}");
    assert!(refused.contains("no sign-in"), "{refused}");
    assert!(status(&mut h).contains("0 turns / 3"));

    // A plan with only a model's own limit has nothing to stop at.
    let opus = window(Kind::Named(Text::service("Opus")), 5.);
    let service = Service::new(Ok(vec![opus]));
    let (_dir, mut h) = chat(&service);
    send(&mut h, "/budget set session=80");
    settle(&mut h);
    assert!(last(&mut h).contains("Claude reports no plan limits"));
}

#[test]
fn a_session_that_has_not_started_counts_as_unused_until_it_is_reported() {
    let service = Service::new(Ok(vec![window(Kind::Weekly, 32.)]));
    let (_dir, mut h) = chat(&service);
    send(&mut h, "/budget set session=80");
    settle(&mut h);
    let report = last(&mut h);
    assert!(report.contains("Task budget active"), "{report}");
    assert!(report.contains("Session not reported / 80%"), "{report}");
    let turn = prompt(&mut h, 1, "one");
    assert_eq!(*h.prompts.borrow(), ["one"]);
    service.says(usage(80., 32.));
    pass(&mut h, 6);
    h.respond(turn, result(5));
    settle(&mut h);
    assert!(last(&mut h).contains("Claude session at 80% of a 80% cap"));
}

#[test]
fn the_last_reading_stands_in_for_a_while_then_work_waits() {
    let service = Service::new(usage(10., 10.));
    let (_dir, mut h) = chat(&service);
    send(&mut h, "/budget set plan=80");
    settle(&mut h);
    pass(&mut h, 14);
    service.says(Err("offline".into()));
    send(&mut h, "one");
    settle(&mut h);
    assert_eq!(*h.prompts.borrow(), ["one"]);
    let turn = request(&mut h);
    h.respond(turn, result(5));

    let service = Service::new(usage(10., 10.));
    let (_dir, mut h) = chat(&service);
    send(&mut h, "/budget set plan=80");
    settle(&mut h);
    pass(&mut h, 16);
    service.says(Err("offline".into()));
    send(&mut h, "one");
    settle(&mut h);
    assert!(h.prompts.borrow().is_empty());
    assert!(h.transcript().queued[0].held);
    assert!(last(&mut h).contains("plan usage unknown, offline"));
}

#[test]
fn a_window_that_reset_no_longer_holds_work() {
    let service = Service::new(usage(95., 10.));
    let (_dir, mut h) = chat(&service);
    send(&mut h, "/budget set plan=80");
    settle(&mut h);
    assert!(last(&mut h).contains("paused (plan limit"));
    send(&mut h, "refused");
    assert!(h.prompts.borrow().is_empty());
    assert!(h.transcript().queued.is_empty());

    // The reset passes, and the service cannot say how the new window stands.
    pass(&mut h, 1);
    let session = &mut h.session.budget.plan.last.as_mut().unwrap().windows[0];
    session.resets_at = Some(SystemTime::now() - Duration::from_secs(1));
    service.says(Err("offline".into()));
    send(&mut h, "after the reset");
    settle(&mut h);
    assert_eq!(*h.prompts.borrow(), ["after the reset"]);
    assert_eq!(service.asked(), 2);
}

#[test]
fn an_answer_already_old_does_not_ask_again_and_again() {
    let service = Service::new(usage(10., 10.));
    let (_dir, mut h) = chat(&service);
    let read = Arc::clone(&h.session.budget.plan.read);
    h.session.budget.plan.read = Arc::new(move |agent, provider| {
        let mut reading = read(agent, provider)?;
        reading.read_at -= Duration::from_secs(6 * 60);
        Ok(reading)
    });
    send(&mut h, "/budget set plan=80");
    send(&mut h, "one");
    settle(&mut h);
    assert_eq!(*h.prompts.borrow(), ["one"]);
    assert_eq!(service.asked(), 1);
}

#[test]
fn commands_wait_their_turn_and_bad_percentages_are_refused() {
    let service = Service::new(usage(10., 10.));
    let (_dir, mut h) = chat(&service);
    for bad in ["plan=0", "plan=101", "weekly=-1", "tokens=5%"] {
        send(&mut h, &format!("/budget set {bad}"));
        assert!(last(&mut h).starts_with("/budget ["), "{bad}");
    }
    assert_eq!(service.asked(), 0);
    send(
        &mut h,
        "/budget set plan=80 weekly=60 turns=9 tokens=900 seconds=90",
    );
    send(&mut h, "/budget off");
    assert!(last(&mut h).contains("Still reading"));
    settle(&mut h);
    let report = last(&mut h);
    assert!(report.contains("0 turns / 9"), "{report}");
    assert!(report.contains("Session 10% / 80%"), "{report}");
    assert!(report.contains("Weekly 10% / 60%"), "{report}");
    send(&mut h, "/budget extend plan=70");
    assert!(last(&mut h).contains("equal or higher"));
}

#[test]
fn a_worker_is_held_by_the_plan_cap_of_the_chat_that_started_it() {
    let service = Service::new(usage(10., 10.));
    let (dir, mut parent) = chat(&service);
    let endpoint = EndpointId::random();
    parent.session.pod_chat = Some(endpoint.clone());
    send(&mut parent, "/budget set plan=50");
    settle(&mut parent);
    prompt(&mut parent, 1, "delegate");
    let started_ms = parent.transcript().turn.unwrap().started_ms;
    let worker = |service: &Service| {
        let mut h = kept(dir.path(), ThreadId::random(), None);
        service.give(&mut h);
        let link = Delegation {
            endpoint: endpoint.clone(),
            started_ms,
        };
        h.session.transcript.delegation = Some(DelegatedTask::new(link, "brief"));
        h.session.brief(crate::briefs::Brief {
            from: Some(Agent::Claude),
            text: "brief".into(),
        });
        settle(&mut h);
        h
    };
    assert_eq!(*worker(&service).prompts.borrow(), ["brief"]);
    let mut held = worker(&Service::new(usage(50., 10.)));
    assert!(held.prompts.borrow().is_empty());
    assert!(held.transcript().queued[0].held);
    assert!(last(&mut held).contains("plan limit"));
}

#[test]
fn only_a_ledger_with_a_plan_cap_needs_a_version_that_knows_it() {
    let service = Service::new(usage(10., 10.));
    let (dir, mut h) = chat(&service);
    let ledger = || {
        let folder = std::fs::read_dir(dir.path().join("budgets-v1")).unwrap();
        let path = folder
            .map(|entry| entry.unwrap().path())
            .find(|path| path.extension().is_some_and(|e| e == "json"))
            .unwrap();
        std::fs::read_to_string(path).unwrap()
    };
    send(&mut h, "/budget set turns=5");
    assert!(!ledger().contains("plan") && !ledger().contains("weekly"));
    send(&mut h, "/budget set plan=80");
    settle(&mut h);
    assert!(ledger().contains("\"plan\":80"));
}

#[test]
fn agents_that_spend_many_plans_have_none_to_limit() {
    for agent in Agent::ALL {
        let found = crate::session::budget::plan::provider(*agent).is_some();
        assert_eq!(
            found,
            !matches!(
                agent,
                Agent::Moltis | Agent::Omp | Agent::Opencode | Agent::Pi
            ),
            "{agent:?}"
        );
    }
}

/// A turn running for longer than a reading lasts, with "two" queued.
fn long_turn(service: &Service) -> (tempfile::TempDir, Harness, CommandId) {
    let (dir, mut h) = chat(service);
    h.session.can_steer = true;
    send(&mut h, "/budget set plan=80");
    settle(&mut h);
    prompt(&mut h, 1, "one");
    let queued = send(&mut h, "two");
    pass(&mut h, 6);
    (dir, h, queued)
}

#[test]
fn a_non_interrupting_steer_never_schedules_a_send_now_after_a_plan_check() {
    let service = Service::new(usage(10., 10.));
    let (_dir, mut h, queued) = long_turn(&service);
    h.command(1, Command::SteerIfReady { id: queued });
    assert!(!h.session.budget.plan.sends(queued));
    h.session.can_steer = false;
    settle(&mut h);
    assert!(h.session.turn.is_some());
    assert!(h.sent().is_empty());
    let row = &h.transcript().queued[0];
    assert!(!row.held && !row.steered);
}

#[test]
fn send_now_during_a_long_turn_waits_for_a_reading_before_it_steers() {
    let service = Service::new(usage(10., 10.));
    let (_dir, mut h, queued) = long_turn(&service);
    h.command(1, Command::SendNow { id: queued });
    h.command(1, Command::SendNow { id: queued });
    assert!(!h.transcript().queued[0].steered);
    assert!(last(&mut h).contains("before sending"));
    settle(&mut h);
    assert!(h.transcript().queued[0].steered);
    assert_eq!(service.asked(), 2);
}

#[test]
fn send_now_at_the_cap_neither_steers_nor_stops_the_turn() {
    for steers in [true, false] {
        let service = Service::new(usage(10., 10.));
        let (_dir, mut h, queued) = long_turn(&service);
        h.session.can_steer = steers;
        service.says(usage(85., 10.));
        h.command(1, Command::SendNow { id: queued });
        settle(&mut h);
        let row = &h.transcript().queued[0];
        assert!(row.held && !row.steered);
        assert_eq!(h.transcript().status, Status::Working);
        assert!(h.session.turn.is_some());
        assert!(last(&mut h).contains("plan limit"));
    }
}

#[test]
fn stopping_the_turn_forgets_a_send_now_that_still_waits() {
    let service = Service::new(usage(10., 10.));
    let (_dir, mut h, queued) = long_turn(&service);
    h.command(1, Command::SendNow { id: queued });
    h.command(1, Command::Cancel);
    settle(&mut h);
    let row = &h.transcript().queued[0];
    assert!(row.held && !row.steered);
    assert_eq!(*h.prompts.borrow(), ["one"]);
}

#[test]
fn a_send_now_that_waits_for_a_reading_lifts_the_stop_unless_the_plan_is_spent() {
    for (used, stopped) in [(10., false), (85., true)] {
        let service = Service::new(usage(10., 10.));
        let (_dir, mut h, queued) = long_turn(&service);
        h.session.can_steer = false;
        send(&mut h, "three");
        h.command(1, Command::Cancel);
        assert!(h.transcript().queued.iter().all(|row| row.held));
        service.says(usage(used, 10.));
        h.command(1, Command::SendNow { id: queued });
        assert!(h.transcript().queued.iter().all(|row| row.held));
        settle(&mut h);
        assert!(h.transcript().queued.iter().any(|row| row.held));
        assert_eq!(h.session.holds_prompts(), stopped, "{used}");
    }
}

/// Sends command `id` again, as a client does that saw no answer to it.
fn retry(h: &mut Harness, id: CommandId, command: Command) {
    let messages = h.subscribe(17, true, None);
    h.input(Input::Command {
        conn: ConnId(17),
        id,
        command,
    });
    assert!(
        drain(&messages)
            .iter()
            .any(|m| matches!(m, ServerMessage::Ack { id: ack, rejected: None } if *ack == id))
    );
    h.input(Input::Detach(ConnId(17)));
}

#[test]
fn a_send_now_repeated_after_a_restart_releases_nothing() {
    // Restarted while the reading is under way, and once the prompt went.
    for answered in [false, true] {
        let service = Service::new(usage(10., 10.));
        let dir = tempfile::tempdir().unwrap();
        let id = ThreadId::random();
        let mut h = kept(dir.path(), id, None);
        service.give(&mut h);
        h.session.can_steer = true;
        send(&mut h, "/budget set plan=80");
        settle(&mut h);
        prompt(&mut h, 1, "one");
        let queued = send(&mut h, "two");
        pass(&mut h, 6);
        let first = h.command(1, Command::SendNow { id: queued });
        let second = h.command(1, Command::SendNow { id: queued });
        if answered {
            settle(&mut h);
            assert!(h.transcript().queued[0].steered);
        }
        drop(h);

        let mut h = kept(dir.path(), id, Some("s1"));
        service.give(&mut h);
        for receipt in [first, second] {
            retry(&mut h, receipt, Command::SendNow { id: queued });
        }
        settle(&mut h);
        assert!(h.prompts.borrow().is_empty());
        assert!(h.transcript().queued.iter().all(|row| row.held));
    }
}

#[test]
fn an_agent_that_exits_before_the_reading_keeps_its_prompts_held() {
    let service = Service::new(usage(10., 10.));
    let (_dir, mut h, queued) = long_turn(&service);
    h.command(1, Command::SendNow { id: queued });
    h.input(Input::AgentExited {
        harness: HarnessId::default(),
        code: Some(1),
        stderr: vec![],
    });
    settle(&mut h);
    assert_eq!(h.transcript().queued.len(), 2);
    assert!(h.transcript().queued.iter().all(|row| row.held));
    assert_eq!(*h.prompts.borrow(), ["one"]);
}

#[test]
fn a_chat_handed_off_before_the_reading_sends_nothing() {
    let service = Service::new(usage(10., 10.));
    let (_dir, mut h, queued) = long_turn(&service);
    h.command(1, Command::SendNow { id: queued });
    h.session.transcript.read_only = true;
    settle(&mut h);
    assert!(!h.transcript().queued[0].steered);
    assert_eq!(*h.prompts.borrow(), ["one"]);
}
