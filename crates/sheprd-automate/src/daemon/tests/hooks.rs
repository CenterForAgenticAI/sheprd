//! `on_webhook`: an approved, active trigger's token reaches the hooks
//! thread, and a delivery it takes starts a run that sees its values.
use super::schedule::daemon;
use super::*;
use crate::{
    hooks::{Fired, Gate},
    store::{AgentRow, Switch},
};
use sheprd_automation::{HookValues, webhook};
use sheprd_remote_control::hooks::Delivery;

const SCRIPT: &str = r#"sheprd.on_webhook({ name = "main-ci", verify = "none" }, function(fire)
  notify("ci " .. fire.hook.name .. " {hook.body.sha}")
end)
"#;

#[test]
fn an_approved_hook_takes_deliveries_and_runs_with_their_values() {
    let fixture = Fixture::new();
    let repo = fixture.repo();
    let script = fixture.script(&repo, "ci", SCRIPT);
    let (mut daemon, finished) = daemon(&fixture);
    let (fire, fired) = mpsc::sync_channel(crate::hooks::QUEUE);
    daemon.hooks.fired = fired;
    daemon.store.add_repo(&repo.to_string_lossy(), 1).unwrap();
    let path = script.to_string_lossy().into_owned();
    daemon.refresh(1_000).unwrap();

    // Not approved: no token answers.
    daemon.sync_hooks(false, 1_000);
    assert!(daemon.store.hooks().unwrap().is_empty());

    let hash = Source::read(&script).unwrap().hash;
    daemon.store.approve(&path, &hash, "test", 1_001).unwrap();
    daemon.sync_hooks(false, 1_002);
    let hooks = daemon.store.hooks().unwrap();
    assert_eq!(hooks.len(), 1);
    assert_eq!(hooks[0].name, "main-ci");
    assert_eq!(hooks[0].token.len(), 43);
    // The same token across syncs, so the URL given to GitHub keeps working.
    daemon.sync_hooks(false, 1_003);
    assert_eq!(daemon.store.hooks().unwrap(), hooks);

    let mut gate = Gate::new(daemon.hooks.registry.clone());
    let delivery = Delivery {
        token: hooks[0].token.clone(),
        headers: vec![("Content-Type".into(), "application/json".into())],
        query: None,
        sender: None,
        received_at: 1_004,
    };
    let crate::hooks::gate::Outcome::Fire(one) = gate.decide(&delivery, br#"{"sha":"abc"}"#) else {
        panic!("the delivery did not fire");
    };
    fire.send(*one).unwrap();
    daemon.take_hooks(1_004);
    assert!(daemon.live.contains_key(&path), "the run did not start");
    let (_, run, ended) = finished.recv_timeout(Duration::from_secs(20)).unwrap();
    daemon.live.remove(&path);
    daemon.finish(&path, run, ended).unwrap();
    let row = daemon.store.run(run).unwrap().unwrap();
    assert_eq!(row.reason, Reason::Webhook);
    assert_eq!(row.state, RunState::Completed, "{:?}", row.detail);
    let steps = daemon.store.steps(run).unwrap();
    assert!(
        steps[0]
            .summary
            .contains("ci main-ci <webhook-data name=\"body.sha\" untrusted>abc"),
        "{}",
        steps[0].summary
    );

    // Paused: its token stops answering.
    daemon.sync_hooks(true, 1_005);
    assert!(matches!(
        gate.decide(&delivery, b"{}"),
        crate::hooks::gate::Outcome::Answer(404)
    ));
}

#[test]
fn a_delivery_waits_for_the_scripts_running_run() {
    let fixture = Fixture::new();
    let repo = fixture.repo();
    let script = fixture.script(&repo, "ci", SCRIPT);
    let (mut daemon, _finished) = daemon(&fixture);
    let (fire, fired) = mpsc::sync_channel(crate::hooks::QUEUE);
    daemon.hooks.fired = fired;
    let path = script.to_string_lossy().into_owned();
    daemon.store.add_repo(&repo.to_string_lossy(), 1).unwrap();
    daemon.refresh(1_000).unwrap();
    let hash = Source::read(&script).unwrap().hash;
    daemon.live.insert(
        path.clone(),
        Live {
            run: 99,
            stop: Arc::default(),
        },
    );
    fire.send(Fired {
        path: path.clone(),
        approved: hash.clone(),
        trigger: 0,
        slot: Default::default(),
        about: Default::default(),
        hook: HookValues {
            name: "main-ci".into(),
            ..HookValues::default()
        },
    })
    .unwrap();
    daemon.take_hooks(1_004);
    assert_eq!(daemon.hooks.waiting.len(), 1);
    assert_eq!(daemon.live[&path].run, 99);
}

#[test]
fn deliveries_with_one_key_run_once_with_the_newest_after_the_window() {
    let fixture = Fixture::new();
    let repo = fixture.repo();
    let script = fixture.script(
        &repo,
        "ci",
        r#"sheprd.on_webhook({ name = "ci", verify = "none",
  coalesce = { key = "body.sha", window = "2m" } }, function(fire)
  notify("ci {hook.body.n}")
end)
"#,
    );
    let (mut daemon, finished) = daemon(&fixture);
    let (fire, fired) = mpsc::sync_channel(crate::hooks::QUEUE);
    daemon.hooks.fired = fired;
    let path = script.to_string_lossy().into_owned();
    daemon.store.add_repo(&repo.to_string_lossy(), 1).unwrap();
    daemon.refresh(1_000).unwrap();
    let hash = Source::read(&script).unwrap().hash;
    daemon.store.approve(&path, &hash, "test", 1_001).unwrap();
    let send = |sha: &str, n: u32| {
        let data = webhook::delivery_data(Some(serde_json::json!({ "sha": sha, "n": n })), &[], "");
        fire.send(Fired {
            path: path.clone(),
            approved: hash.clone(),
            trigger: 0,
            slot: Default::default(),
            about: Default::default(),
            hook: HookValues {
                name: "ci".into(),
                data,
                ..HookValues::default()
            },
        })
        .unwrap();
    };
    send("a", 1);
    send("a", 2);
    send("b", 3);
    daemon.take_hooks(1_000);
    assert!(daemon.live.is_empty(), "ran before its window ended");
    assert_eq!(daemon.hooks.coalescing.len(), 2);
    send("a", 4);
    daemon.take_hooks(1_119);
    assert!(daemon.live.is_empty());
    daemon.take_hooks(1_120);
    // Both windows ended: one runs, the other waits for it.
    assert!(daemon.live.contains_key(&path));
    assert_eq!(daemon.hooks.waiting.len(), 1);
    let (_, run, ended) = finished.recv_timeout(Duration::from_secs(20)).unwrap();
    daemon.live.remove(&path);
    daemon.finish(&path, run, ended).unwrap();
    daemon.take_hooks(1_121);
    let (_, second, ended) = finished.recv_timeout(Duration::from_secs(20)).unwrap();
    daemon.live.remove(&path);
    daemon.finish(&path, second, ended).unwrap();
    let mut texts = [run, second].map(|run| daemon.store.steps(run).unwrap()[0].summary.clone());
    texts.sort();
    // "a" ran once, with its newest delivery (4); "b" with its only one (3).
    assert!(texts[0].contains(">3<"), "{texts:?}");
    assert!(texts[1].contains(">4<"), "{texts:?}");
}

#[test]
fn ended_windows_wait_for_room_in_the_queue() {
    use crate::hooks::QUEUE;
    let fixture = Fixture::new();
    let repo = fixture.repo();
    let script = fixture.script(
        &repo,
        "ci",
        r#"sheprd.on_webhook({ name = "ci", verify = "none",
  coalesce = { key = "body.sha", window = "2m" } }, function(fire)
  notify("ci {hook.body.sha}")
end)
"#,
    );
    let (mut daemon, _finished) = daemon(&fixture);
    let (fire, fired) = mpsc::sync_channel(QUEUE);
    daemon.hooks.fired = fired;
    let path = script.to_string_lossy().into_owned();
    daemon.store.add_repo(&repo.to_string_lossy(), 1).unwrap();
    daemon.refresh(1_000).unwrap();
    let hash = Source::read(&script).unwrap().hash;
    daemon.live.insert(
        path.clone(),
        Live {
            run: 99,
            stop: Arc::default(),
        },
    );
    // The script stays busy while three full rounds of windows open and end.
    for round in 0..3 {
        let now = 1_000 + round * 200;
        for n in 0..QUEUE {
            let sha = format!("{round}-{n}");
            let data = webhook::delivery_data(Some(serde_json::json!({ "sha": sha })), &[], "");
            fire.send(Fired {
                path: path.clone(),
                approved: hash.clone(),
                trigger: 0,
                slot: Default::default(),
                about: Default::default(),
                hook: HookValues {
                    name: "ci".into(),
                    data,
                    ..HookValues::default()
                },
            })
            .unwrap();
        }
        daemon.take_hooks(now);
        daemon.take_hooks(now + 120);
        assert_eq!(daemon.hooks.waiting.len(), QUEUE);
        assert!(daemon.hooks.coalescing.len() <= QUEUE);
    }
    // The second round's windows are held, not dropped, and move up as
    // the queue drains.
    assert_eq!(daemon.hooks.coalescing.len(), QUEUE);
    daemon.hooks.waiting.pop_front();
    daemon.take_hooks(2_000);
    assert_eq!(daemon.hooks.waiting.len(), QUEUE);
    assert_eq!(daemon.hooks.coalescing.len(), QUEUE - 1);
}

#[test]
fn pausing_drops_held_deliveries() {
    let fixture = Fixture::new();
    let repo = fixture.repo();
    let script = fixture.script(
        &repo,
        "ci",
        r#"sheprd.on_webhook({ name = "ci", verify = "none",
  coalesce = { key = "body.sha", window = "2m" } }, function(fire)
  notify("ci {hook.body.sha}")
end)
"#,
    );
    let (mut daemon, _finished) = daemon(&fixture);
    let path = script.to_string_lossy().into_owned();
    daemon.store.add_repo(&repo.to_string_lossy(), 1).unwrap();
    daemon.refresh(1_000).unwrap();
    let hash = Source::read(&script).unwrap().hash;
    daemon.store.approve(&path, &hash, "test", 1_001).unwrap();
    let held = Fired {
        path: path.clone(),
        approved: hash.clone(),
        trigger: 0,
        slot: Default::default(),
        about: Default::default(),
        hook: HookValues {
            name: "ci".into(),
            ..HookValues::default()
        },
    };
    let slot = (path.clone(), 0, "a".to_owned());
    for all in [false, true] {
        daemon.hooks.waiting.push_back(held.clone());
        daemon
            .hooks
            .coalescing
            .insert(slot.clone(), (9_000, held.clone()));
        let switch = |paused| Switch {
            paused,
            ..Switch::default()
        };
        if all {
            daemon.store.set_paused_all(true).unwrap();
        } else {
            daemon.store.set_switch(&path, &switch(true)).unwrap();
        }
        daemon.take_hooks(1_010);
        assert!(daemon.hooks.waiting.is_empty());
        assert!(daemon.hooks.coalescing.is_empty());
        // Resuming starts nothing that came before the pause.
        daemon.store.set_switch(&path, &switch(false)).unwrap();
        daemon.store.set_paused_all(false).unwrap();
        daemon.take_hooks(9_001);
        assert!(daemon.live.is_empty());
    }
}

#[test]
fn the_status_tells_what_each_delivery_did_and_the_run_it_started() {
    use crate::hooks::gate::{Outcome, Sent};
    use hmac::{Hmac, KeyInit as _, Mac as _};
    let sign = |secret: &str, body: &str| {
        let mut mac = Hmac::<sha2::Sha256>::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(body.as_bytes());
        let hex = mac
            .finalize()
            .into_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        format!("sha256={hex}")
    };
    let fixture = Fixture::new();
    let repo = fixture.repo();
    let script = fixture.script(
        &repo,
        "ci",
        r#"sheprd.on_webhook({ name = "main-ci",
  filter = { { "body.workflow_run.conclusion", "equals", "failure" } } }, function(fire)
  notify("ci")
end)
"#,
    );
    let (mut daemon, finished) = daemon(&fixture);
    let (fire, fired) = mpsc::sync_channel(crate::hooks::QUEUE);
    daemon.hooks.fired = fired;
    let path = script.to_string_lossy().into_owned();
    daemon.store.add_repo(&repo.to_string_lossy(), 1).unwrap();
    daemon.refresh(1_000).unwrap();
    let hash = Source::read(&script).unwrap().hash;
    daemon.store.approve(&path, &hash, "test", 1_001).unwrap();
    daemon.sync_hooks(false, 1_002);
    let row = daemon.store.hooks().unwrap().remove(0);
    let token = row.token;
    // Catching up asked GitHub for the failed one again.
    daemon
        .store
        .record_delivery(
            &path,
            "main-ci",
            &crate::store::hooks::DeliveryRow {
                delivery: "d-2".into(),
                event: "workflow_run".into(),
                size: 0,
                received_at: 1_002,
                status: 0,
                outcome: "requested".into(),
                about: Default::default(),
            },
        )
        .unwrap();

    let mut gate = Gate::new(daemon.hooks.registry.clone()).with_store(fixture.store());
    let deliver = |gate: &mut Gate, id: &str, conclusion: &str, at: u64| {
        let body = serde_json::json!({
            "action": "completed",
            "workflow_run": { "conclusion": conclusion, "head_branch": "main" },
            "repository": { "full_name": "o/r" },
        })
        .to_string();
        let delivery = Delivery {
            token: token.clone(),
            headers: vec![
                ("Content-Type".into(), "application/json".into()),
                ("X-GitHub-Event".into(), "workflow_run".into()),
                ("X-GitHub-Delivery".into(), id.into()),
                ("X-Hub-Signature-256".into(), sign(&row.secret, &body)),
            ],
            query: None,
            sender: None,
            received_at: at,
        };
        gate.decide(&delivery, body.as_bytes())
    };
    assert!(matches!(
        deliver(&mut gate, "d-1", "success", 1_003),
        Outcome::Answer(_)
    ));
    let Outcome::Fire(one) = deliver(&mut gate, "d-2", "failure", 1_004) else {
        panic!("the delivery did not fire");
    };
    gate.fired(Sent::of(&one, 0), 202);
    fire.send(*one).unwrap();
    daemon.take_hooks(1_004);
    let (_, run, ended) = finished.recv_timeout(Duration::from_secs(20)).unwrap();
    daemon.live.remove(&path);
    daemon.finish(&path, run, ended).unwrap();

    let status =
        crate::report::status(&fixture.paths, &daemon.store, &Settings::default(), 1_010).unwrap();
    let [hook] = status.webhooks.as_slice() else {
        panic!("{:?}", status.webhooks);
    };
    assert_eq!(hook.script.as_deref(), Some(path.as_str()));
    assert_eq!(hook.trigger, "main-ci");
    // The request itself is not a second row.
    let [fired, skipped] = hook.deliveries.as_slice() else {
        panic!("{:?}", hook.deliveries);
    };
    assert_eq!(
        (fired.outcome.as_str(), fired.run, fired.late),
        ("fired", Some(run), true)
    );
    assert_eq!(
        (fired.about.action.as_str(), fired.about.branch.as_str()),
        ("failure", "main")
    );
    assert_eq!((skipped.run, skipped.late), (None, false));
    assert_eq!(
        (
            skipped.about.missed.as_deref(),
            skipped.about.found.as_deref()
        ),
        (Some("body.workflow_run.conclusion"), Some("success"))
    );
    let summary = crate::report::summary(&daemon.store, &daemon.store.run(run).unwrap().unwrap());
    let started_for = summary.unwrap().hook.unwrap();
    assert_eq!(started_for.repo, "o/r");
    assert_eq!(started_for.delivery, "d-2");
    assert!(started_for.late);
    // Neither the URL's token nor the secret is in a report.
    assert!(!serde_json::to_string(&status).unwrap().contains(&token));
}

#[test]
fn a_held_delivery_never_runs_in_an_edited_script() {
    let source = |branch: &str| {
        format!(
            r#"sheprd.on_webhook({{ name = "ci", verify = "none",
  filter = {{ {{ "body.branch", "equals", "{branch}" }} }} }}, function(fire)
  notify("ci {{hook.body.branch}}")
end)
"#
        )
    };
    let fixture = Fixture::new();
    let repo = fixture.repo();
    let script = fixture.script(&repo, "ci", &source("develop"));
    let (mut daemon, _finished) = daemon(&fixture);
    let (fire, fired) = mpsc::sync_channel(crate::hooks::QUEUE);
    daemon.hooks.fired = fired;
    let path = script.to_string_lossy().into_owned();
    daemon.store.add_repo(&repo.to_string_lossy(), 1).unwrap();
    daemon.refresh(1_000).unwrap();
    let old = Source::read(&script).unwrap().hash;
    daemon.store.approve(&path, &old, "test", 1_001).unwrap();
    daemon.sync_hooks(false, 1_002);
    let mut gate = Gate::new(daemon.hooks.registry.clone());
    let delivery = Delivery {
        token: daemon.store.hooks().unwrap()[0].token.clone(),
        headers: vec![("Content-Type".into(), "application/json".into())],
        query: None,
        sender: None,
        received_at: 1_003,
    };
    let mut take = |body: &[u8]| match gate.decide(&delivery, body) {
        crate::hooks::gate::Outcome::Fire(one) => *one,
        other => panic!("the delivery did not fire: {other:?}"),
    };
    let held = take(br#"{"branch":"develop"}"#);
    let late = held.clone();
    daemon.live.insert(
        path.clone(),
        Live {
            run: 99,
            stop: Arc::default(),
        },
    );
    fire.send(held).unwrap();
    daemon.take_hooks(1_004);
    assert_eq!(daemon.hooks.waiting.len(), 1);

    // The same trigger name now takes only `main`, and is approved.
    fixture.script(&repo, "ci", &source("main"));
    daemon.refresh(1_005).unwrap();
    let new = Source::read(&script).unwrap().hash;
    assert_ne!(old, new);
    daemon.store.approve(&path, &new, "test", 1_006).unwrap();
    daemon.sync_hooks(false, 1_007);
    daemon.live.remove(&path);
    // One the old version took but handed over late goes too.
    fire.send(late).unwrap();
    daemon.take_hooks(1_008);
    assert!(daemon.live.is_empty(), "the edited script ran it");
    assert!(daemon.hooks.waiting.is_empty());

    fire.send(take(br#"{"branch":"main"}"#)).unwrap();
    daemon.take_hooks(1_009);
    assert!(daemon.live.contains_key(&path));
}

#[test]
fn a_chat_keeps_the_webhook_it_came_from_past_the_recent_runs() {
    use sheprd_automation::report::{RECENT_RUNS, RunHook};
    let fixture = Fixture::new();
    let store = fixture.store();
    let start = || {
        let run = NewRun {
            path: "/s/ci.luau".into(),
            name: "ci".into(),
            trigger: 0,
            trigger_name: Some("main-ci".into()),
            reason: Reason::Webhook,
            scheduled: None,
            hash: "abc".into(),
            started_at: 100,
            input: None,
        };
        store.start_run(&run).unwrap().unwrap()
    };
    let hooked = |pane: Option<&str>| {
        let run = start();
        store.set_run_hook(run, &RunHook::default()).unwrap();
        if let Some(pane) = pane {
            store
                .add_agent(&AgentRow {
                    run,
                    pane: pane.into(),
                    ..AgentRow::default()
                })
                .unwrap();
        }
        run
    };
    let report = || crate::report::status(&fixture.paths, &store, &Settings::default(), 200);
    let chat = hooked(Some("t1"));
    // One that opened no chat has none to tell.
    hooked(None);
    assert!(report().unwrap().webhook_chats.is_empty(), "still recent");
    for _ in 0..RECENT_RUNS {
        start();
    }
    let status = report().unwrap();
    assert!(status.runs.iter().all(|run| run.id != chat));
    let [older] = status.webhook_chats.as_slice() else {
        panic!("{:?}", status.webhook_chats);
    };
    assert_eq!(older.id, chat);
    assert_eq!(older.hook.as_ref().unwrap().panes, ["t1"]);
}

#[test]
fn a_host_receives_only_with_a_webhook_a_daemon_and_an_address() {
    use sheprd_automation::report::{Daemon, Status, WebhookStatus};
    let host = |running, hooks: usize| Status {
        daemon: Daemon {
            running,
            ..Daemon::default()
        },
        webhooks: vec![WebhookStatus::default(); hooks],
        ..Status::default()
    };
    let receives =
        |status, reachable| crate::report::with_receiving(status, || reachable).receiving;
    assert!(receives(host(true, 1), true));
    assert!(!receives(host(true, 1), false));
    assert!(!receives(host(false, 1), true));
    // Remote control is not even asked for a host without one.
    let asked = crate::report::with_receiving(host(true, 0), || unreachable!());
    assert!(!asked.receiving);
}

#[test]
fn only_the_run_that_opened_a_chat_still_there_is_told_as_its_source() {
    use sheprd_automation::report::RunHook;
    let fixture = Fixture::new();
    let store = fixture.store();
    let run = |pane: &str, existing: bool| {
        let run = NewRun {
            path: "/s/ci.luau".into(),
            name: "ci".into(),
            trigger: 0,
            trigger_name: Some("main-ci".into()),
            reason: Reason::Webhook,
            scheduled: None,
            hash: "abc".into(),
            started_at: 100,
            input: None,
        };
        let run = store.start_run(&run).unwrap().unwrap();
        store.set_run_hook(run, &RunHook::default()).unwrap();
        let agent = AgentRow {
            run,
            pane: pane.into(),
            existing,
            started_at: 100,
            ..AgentRow::default()
        };
        if existing {
            store.track_existing_agent(&agent, None, 0).unwrap();
        } else {
            store.add_agent(&agent).unwrap();
        }
        (run, agent)
    };
    let (first, _) = run("p1", false);
    // `reuse = true` prompts it again; the chat is still the first run's.
    let (_, mut last) = run("p1", true);
    let panes = |run| store.opened_panes(run).unwrap();
    assert_eq!(panes(first), ["p1"]);
    assert!(panes(last.run).is_empty());
    // A person's own chat a script only prompts.
    let (prompted, _) = run("mine", true);
    assert!(panes(prompted).is_empty());
    let chats = |before| store.webhook_chats(before, 10).unwrap();
    assert_eq!(
        chats(i64::MAX).iter().map(|run| run.id).collect::<Vec<_>>(),
        [first]
    );
    // Idle for long, it no longer counts as running but is still there.
    last.done_at = Some(200);
    assert!(store.update_agent(&last).unwrap());
    assert_eq!(panes(first), ["p1"]);
    let idle = store.idle_webhook_chats(None, 10).unwrap();
    assert_eq!(idle.iter().map(|one| one.run).collect::<Vec<_>>(), [first]);
    // Closed: Herdr may give its id to another pane.
    store.close_agent(first, 0).unwrap();
    assert!(store.idle_webhook_chats(None, 10).unwrap().is_empty());
    assert!(panes(first).is_empty());
    assert!(chats(i64::MAX).is_empty());
    let (again, _) = run("p1", false);
    assert!(panes(first).is_empty());
    assert_eq!(panes(again), ["p1"]);
}

#[test]
fn a_renamed_triggers_webhook_is_unused_and_goes_once_off_github() {
    let fixture = Fixture::new();
    let repo = fixture.repo();
    let source = |name: &str| {
        format!(
            "sheprd.on_webhook({{ name = \"{name}\", verify = \"none\" }}, function(fire)\n  notify(\"ci\")\nend)\n"
        )
    };
    let script = fixture.script(&repo, "ci", &source("before"));
    let (mut daemon, _finished) = daemon(&fixture);
    let path = script.to_string_lossy().into_owned();
    daemon.store.add_repo(&repo.to_string_lossy(), 1).unwrap();
    daemon.refresh(1_000).unwrap();
    daemon.store.hook(&path, "before", 1_000).unwrap();
    daemon
        .store
        .set_hook_github(&path, "before", Some(("o/r", 9)))
        .unwrap();
    let shown = |daemon: &Daemon<'_>| {
        crate::report::status(&fixture.paths, &daemon.store, &Settings::default(), 1_010)
            .unwrap()
            .webhooks
            .into_iter()
            .map(|hook| (hook.trigger, hook.unused))
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(&daemon), [("before".to_owned(), false)]);
    fixture.script(&repo, "ci", &source("after"));
    daemon.refresh(1_005).unwrap();
    daemon.store.hook(&path, "after", 1_005).unwrap();
    assert_eq!(
        shown(&daemon),
        [("after".to_owned(), false), ("before".to_owned(), true)]
    );
    daemon.store.set_hook_github(&path, "before", None).unwrap();
    assert_eq!(shown(&daemon), [("after".to_owned(), false)]);
    // With the script deleted, nothing is left to run its webhook.
    daemon
        .store
        .set_hook_github(&path, "after", Some(("o/r", 10)))
        .unwrap();
    std::fs::remove_file(&script).unwrap();
    daemon.refresh(1_010).unwrap();
    assert!(daemon.store.script(&path).unwrap().is_none());
    assert_eq!(shown(&daemon), [("after".to_owned(), true)]);
}
