//! `on_webhook`: an approved, active trigger's token reaches the hooks
//! thread, and a delivery it takes starts a run that sees its values.
use super::schedule::daemon;
use super::*;
use crate::{
    hooks::{Fired, Gate},
    store::Switch,
};
use sheprd_automation::HookValues;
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
        let data = sheprd_automation::webhook::delivery_data(
            Some(serde_json::json!({ "sha": sha, "n": n })),
            &[],
            "",
        );
        fire.send(Fired {
            path: path.clone(),
            approved: hash.clone(),
            trigger: 0,
            slot: Default::default(),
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
            let data = sheprd_automation::webhook::delivery_data(
                Some(serde_json::json!({ "sha": sha })),
                &[],
                "",
            );
            fire.send(Fired {
                path: path.clone(),
                approved: hash.clone(),
                trigger: 0,
                slot: Default::default(),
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
