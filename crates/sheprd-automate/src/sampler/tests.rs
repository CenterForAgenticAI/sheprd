use super::*;
use crate::testing::Fixture;

#[test]
fn only_a_closed_pane_ends_an_agent_not_a_failed_read() {
    let fixture = Fixture::new();
    let store = fixture.store();
    for (position, pane) in [(1, "w1p1"), (2, "gone"), (3, "flaky")] {
        store
            .add_agent(&AgentRow {
                run: 1,
                position,
                path: "script".to_owned(),
                harness: "claude".to_owned(),
                pane: pane.to_owned(),
                cwd: "/tmp".to_owned(),
                started_at: now(),
                ..AgentRow::default()
            })
            .unwrap();
    }
    let home = fixture.root();
    Sampler::default()
        .sample(&store, std::slice::from_ref(&fixture.drive), &home)
        .unwrap();
    let live = store
        .agents(true)
        .unwrap()
        .into_iter()
        .map(|agent| agent.pane)
        .collect::<Vec<_>>();
    assert!(live.contains(&"w1p1".to_owned()), "{live:?}");
    assert!(
        live.contains(&"flaky".to_owned()),
        "a failed read is not an exit: {live:?}"
    );
    assert!(!live.contains(&"gone".to_owned()), "{live:?}");
}

#[test]
fn a_herdr_1_agent_still_ends_after_the_host_moves_to_tmux() {
    let fixture = Fixture::new();
    let store = fixture.store();
    for (position, pane) in [(1, "w1p1"), (2, "gone")] {
        store
            .add_agent(&AgentRow {
                run: 1,
                position,
                path: "script".to_owned(),
                harness: "claude".to_owned(),
                pane: pane.to_owned(),
                cwd: "/tmp".to_owned(),
                started_at: now(),
                ..AgentRow::default()
            })
            .unwrap();
    }
    // The daemon drove Herdr 1, then tmux: the earlier drive stays for its
    // agents, so a closed pane no longer counts toward max_agents.
    let drives = [fixture.drive.clone(), Drive::Tmux(TmuxDrive::new())];
    Sampler::default()
        .sample(&store, &drives, &fixture.root())
        .unwrap();
    let live = store
        .agents(true)
        .unwrap()
        .into_iter()
        .map(|agent| agent.pane)
        .collect::<Vec<_>>();
    assert_eq!(live, ["w1p1"]);
}

fn core_terminal(address: &str, state: &str, status: Option<&str>) -> Terminal {
    let status = status.map(|state| serde_json::json!({"app": "claude-code", "state": state}));
    serde_json::from_value(serde_json::json!({
        "address": address, "state": state, "pid": 42, "status": status,
    }))
    .unwrap()
}

#[test]
fn a_core_terminal_gone_or_finished_ends_its_agent() {
    let terminals = [
        core_terminal("t1", "live", Some("working")),
        core_terminal("t2", "finished", None),
        core_terminal("t3", "live", Some("idle")),
    ];
    let working = look_core(&terminals, "t1");
    assert!(!working.gone && !working.quiet);
    assert_eq!(working.root, Some(42));
    assert!(look_core(&terminals, "t2").gone);
    assert!(look_core(&terminals, "t3").quiet);
    assert!(look_core(&terminals, "t9").gone, "removed is gone");
}

#[test]
fn a_kept_core_terminal_whose_agent_was_lost_ends_its_agent() {
    let lost: Terminal = serde_json::from_value(serde_json::json!({
        "address": "t1", "state": "live", "reason": "the program was killed",
    }))
    .unwrap();
    assert!(look_core(&[lost], "t1").gone);
}

#[test]
fn a_herdr_1_agent_outlives_a_switch_to_herdr_core_until_its_day_ends() {
    let fixture = Fixture::new();
    let store = fixture.store();
    let agent = |position, started_at| AgentRow {
        run: 1,
        position,
        path: "script".to_owned(),
        harness: "claude".to_owned(),
        pane: "w1p1".to_owned(),
        cwd: "/tmp".to_owned(),
        started_at,
        ..AgentRow::default()
    };
    store.add_agent(&agent(1, now())).unwrap();
    store.add_agent(&agent(2, now() - AT_MOST)).unwrap();
    // Herdr 1's panes cannot be seen through a core, so nothing ends but
    // the agent past its day.
    let drive = Drive::HerdrCore(HerdrCore::new(None));
    Sampler::default()
        .sample(&store, std::slice::from_ref(&drive), &fixture.root())
        .unwrap();
    let live: Vec<u32> = store
        .agents(true)
        .unwrap()
        .into_iter()
        .map(|agent| agent.position)
        .collect();
    assert_eq!(live, [1]);
}

#[test]
fn existing_agent_counts_only_new_tokens_and_never_double_counts_overlapping_steps() {
    if std::env::var_os("CLAUDE_CONFIG_DIR").is_some() {
        return;
    }
    let fixture = Fixture::new();
    let store = fixture.store();
    let home = fixture.root();
    let cwd = "/work/existing-pr";
    let session_dir = home
        .join(".claude/projects")
        .join(usage::claude_project_dir(cwd));
    std::fs::create_dir_all(&session_dir).unwrap();
    let session_file = session_dir.join("session.jsonl");
    let line = |id: &str, input: u64, output: u64| {
        serde_json::json!({
            "type": "assistant",
            "message": {
                "id": id,
                "usage": { "input_tokens": input, "output_tokens": output }
            }
        })
        .to_string()
    };

    // Pre-existing user conversation already spent 500,000 tokens before any automation.
    std::fs::write(
        &session_file,
        format!("{}\n", line("prior", 400_000, 100_000)),
    )
    .unwrap();
    let started = now();
    let today = start_of_day();

    // Step 1 prompts the existing pane; baseline captures the 500,000 prior tokens.
    let base1 = usage::tokens("claude", cwd, usage::existing_window(started), None, &home);
    assert_eq!(base1.unwrap().total(), 500_000);
    store
        .track_existing_agent(
            &AgentRow {
                run: 1,
                position: 1,
                path: "/repo/.herdr/automations/pr.luau".to_owned(),
                harness: "claude".to_owned(),
                pane: "w1p1".to_owned(),
                cwd: cwd.to_owned(),
                started_at: started,
                existing: true,
                base_tokens: base1.unwrap(),
                ..AgentRow::default()
            },
            base1,
            today,
        )
        .unwrap();

    // The agent spends 300 new tokens handling Step 1.
    std::fs::write(
        &session_file,
        format!(
            "{}\n{}\n",
            line("prior", 400_000, 100_000),
            line("step1", 200, 100),
        ),
    )
    .unwrap();

    // Step 2 targets the SAME pane while Step 1's row is still live: Step 1 is
    // handed off with 300 tokens and closed, and Step 2 starts at the 500,300 baseline.
    let base2 = usage::tokens("claude", cwd, usage::existing_window(started), None, &home);
    assert_eq!(base2.unwrap().total(), 500_300);
    store
        .track_existing_agent(
            &AgentRow {
                run: 1,
                position: 2,
                path: "/repo/.herdr/automations/pr.luau".to_owned(),
                harness: "claude".to_owned(),
                pane: "w1p1".to_owned(),
                cwd: cwd.to_owned(),
                started_at: started + 1,
                existing: true,
                base_tokens: base2.unwrap(),
                ..AgentRow::default()
            },
            base2,
            today,
        )
        .unwrap();

    // Only Step 2 remains live, so the sampler never samples the same pane twice.
    let live = store.agents(true).unwrap();
    assert_eq!(live.len(), 1);
    assert_eq!(live[0].position, 2);

    // The agent spends 700 new tokens handling Step 2.
    std::fs::write(
        &session_file,
        format!(
            "{}\n{}\n{}\n",
            line("prior", 400_000, 100_000),
            line("step1", 200, 100),
            line("step2", 500, 200),
        ),
    )
    .unwrap();

    Sampler::default()
        .sample(&store, std::slice::from_ref(&fixture.drive), &home)
        .unwrap();

    let all = store.run_agents(1).unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].tokens.unwrap().total(), 300);
    assert!(all[0].done_at.is_some());
    assert_eq!(all[1].tokens.unwrap().total(), 700);
    // Daily total is 300 + 700 = 1,000 — neither the 500,000 prior tokens nor
    // double-counted overlapping session work.
    assert_eq!(
        store.tokens_on(None, today).unwrap().unwrap().total(),
        1_000
    );
}

#[test]
fn an_idle_chat_a_webhook_opened_stays_until_its_pane_closes() {
    use crate::store::NewRun;
    use sheprd_automation::report::{Reason, RunHook};
    let fixture = Fixture::new();
    let store = fixture.store();
    let mut runs = Vec::new();
    for pane in ["w1p1", "gone", "flaky"] {
        let run = store
            .start_run(&NewRun {
                path: "/s/ci.luau".into(),
                name: "ci".into(),
                trigger: 0,
                trigger_name: None,
                reason: Reason::Webhook,
                scheduled: None,
                hash: "abc".into(),
                started_at: now(),
                input: None,
            })
            .unwrap()
            .unwrap();
        store.set_run_hook(run, &RunHook::default()).unwrap();
        let mut agent = AgentRow {
            run,
            pane: pane.into(),
            started_at: now(),
            ..AgentRow::default()
        };
        store.add_agent(&agent).unwrap();
        // Done for being idle ten minutes, say.
        agent.done_at = Some(now());
        assert!(store.update_agent(&agent).unwrap());
        runs.push(run);
    }
    Sampler::default()
        .sample(
            &store,
            std::slice::from_ref(&fixture.drive),
            &fixture.root(),
        )
        .unwrap();
    let still = |run: i64| !store.opened_panes(run).unwrap().is_empty();
    assert_eq!(
        runs.into_iter().map(still).collect::<Vec<_>>(),
        [true, false, true]
    );
}

#[test]
fn idle_chats_past_one_looks_worth_have_their_turn() {
    use crate::store::NewRun;
    use sheprd_automation::report::{Reason, RunHook, WEBHOOK_CHATS};
    let fixture = Fixture::new();
    let store = fixture.store();
    let run = store
        .start_run(&NewRun {
            path: "/s/ci.luau".into(),
            name: "ci".into(),
            trigger: 0,
            trigger_name: None,
            reason: Reason::Webhook,
            scheduled: None,
            hash: "abc".into(),
            started_at: now(),
            input: None,
        })
        .unwrap()
        .unwrap();
    store.set_run_hook(run, &RunHook::default()).unwrap();
    // The one that closed is the last to be looked at, after a full look's
    // worth whose panes cannot be read and so stay.
    for position in 0..=u32::try_from(WEBHOOK_CHATS).unwrap() {
        let mut agent = AgentRow {
            run,
            position,
            pane: if position == 0 { "gone" } else { "flaky" }.into(),
            started_at: now(),
            ..AgentRow::default()
        };
        store.add_agent(&agent).unwrap();
        agent.done_at = Some(now());
        assert!(store.update_agent(&agent).unwrap());
    }
    let mut sampler = Sampler::default();
    let mut look = || {
        sampler
            .sample(
                &store,
                std::slice::from_ref(&fixture.drive),
                &fixture.root(),
            )
            .unwrap();
        let mut panes = store.opened_panes(run).unwrap();
        panes.sort();
        panes
    };
    assert_eq!(look(), ["flaky", "gone"]);
    assert_eq!(look(), ["flaky"]);
}
