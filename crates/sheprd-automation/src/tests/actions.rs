use super::*;
use crate::report::{InputKind, ItemRef, RunInput};

#[test]
fn action_binds_to_one_or_more_schedules_without_duplicating_the_handler() {
    let body = r#"
local gate = sheprd.action({
  name = "pr-gate",
  title = "PR Gate",
  accepts = "pr",
}, function(fire)
  if not pr_check("ci_passed", { check = false }).ok then
    prompt_agent { target = fire.pr.agent, prompt = "Fix {pr_number}" }
  end
end)

sheprd.every("30m", { action = gate })
sheprd.at("09:00", { name = "morning-gate", action = "pr-gate" })
"#;
    let built = plan(body);
    assert_eq!(built.triggers.len(), 2);
    let first = &built.triggers[0];
    assert_eq!(first.name.as_deref(), Some("pr-gate"));
    assert_eq!(first.title.as_deref(), Some("PR Gate"));
    assert_eq!(first.for_each, Some(InputKind::Pr));
    assert!(!first.batch);
    assert_eq!(first.schedule, Schedule::Every { seconds: 1_800 });

    let second = &built.triggers[1];
    assert_eq!(second.name.as_deref(), Some("morning-gate"));
    assert_eq!(second.title.as_deref(), Some("PR Gate"));
    assert_eq!(second.for_each, Some(InputKind::Pr));
    assert!(matches!(second.schedule, Schedule::At { .. }));
    assert_eq!(first.steps, second.steps);
}

#[test]
fn named_first_schedule_preserves_action_lookup_name_for_later_schedules() {
    let body = r#"
sheprd.action({ name = "review", accepts = "space" }, function(fire)
  notify("Review " .. fire.space.name)
end)
sheprd.at("02:00", { name = "nightly", action = "review" })
sheprd.at("12:00", { name = "midday", action = "review" })
"#;
    let built = plan(body);
    assert_eq!(built.triggers.len(), 2);
    assert_eq!(built.triggers[0].name.as_deref(), Some("nightly"));
    assert_eq!(built.triggers[1].name.as_deref(), Some("midday"));
    assert_eq!(built.triggers[0].steps, built.triggers[1].steps);
}

#[test]
fn action_without_schedule_is_manual_and_supports_all_six_input_kinds() {
    for (name, kind, field, token) in [
        ("space", InputKind::Space, "fire.space.path", "{space_path}"),
        ("pane", InputKind::Pane, "fire.pane.id", "{pane_id}"),
        ("pr", InputKind::Pr, "fire.pr.base", "{pr_base}"),
        (
            "issue",
            InputKind::Issue,
            "fire.issue.title",
            "{issue_title}",
        ),
        ("repo", InputKind::Repo, "fire.repo.slug", "{repo_slug}"),
        (
            "file",
            InputKind::File,
            "fire.file.rel_path",
            "{file_rel_path}",
        ),
    ] {
        let body = format!(
            r#"sheprd.action({{ name = "a", accepts = "{name}" }}, function(fire) notify({field}) end)"#
        );
        let built = plan(&body);
        assert_eq!(built.triggers[0].schedule, Schedule::Manual);
        assert_eq!(built.triggers[0].for_each, Some(kind));
        let (calls, end) = record(&body, 0);
        assert_eq!(end, End::Completed);
        assert_eq!(
            calls[0].step,
            Step::Notify {
                text: token.to_owned()
            }
        );
    }
}

#[test]
fn batch_action_populates_fire_batch_and_quotes_untrusted_shell_tokens() {
    let body = r#"
sheprd.action({
  name = "compare",
  title = "Compare spaces",
  accepts = "space",
  batch = true,
}, function(fire)
  agent {
    harness = "claude",
    mode = "chat",
    prompt = "Compare " .. fire.batch.count .. " (" .. fire.batch.kind .. "):\n" .. fire.batch.items,
  }
  sh("echo {batch_count} {batch_kind} {batch_paths}")
end)
"#;
    let built = plan(body);
    assert!(built.triggers[0].batch);
    assert_eq!(built.triggers[0].for_each, Some(InputKind::Space));
    assert!(built.to_string().contains("batch of spaces"), "{built}");

    let (calls, end) = record(body, 0);
    assert_eq!(end, End::Completed);
    let batch = BatchValues {
        count: 3,
        kind: "space".to_owned(),
        items: "- a\n- b\n- c".to_owned(),
        ids: "w1\nw2\nw3".to_owned(),
        paths: "/tmp/a\n/tmp/b $(rm)".to_owned(),
        json: "[{\"id\":\"w1\"}]".to_owned(),
    };
    let resolved_agent = calls[0].resolve(&Values {
        batch: Some(&batch),
        ..Values::default()
    });
    let Step::Agent { prompt, .. } = resolved_agent.call.step else {
        panic!("expected agent");
    };
    assert_eq!(prompt, "Compare 3 (space):\n- a\n- b\n- c");

    let resolved_sh = calls[1].resolve(&Values {
        batch: Some(&batch),
        ..Values::default()
    });
    let Step::Sh { command } = resolved_sh.call.step else {
        panic!("expected sh");
    };
    assert_eq!(command, "echo 3 space \"$SHEPRD_BATCH_PATHS\"");
    assert_eq!(
        resolved_sh.env,
        [(
            "SHEPRD_BATCH_PATHS".to_owned(),
            "/tmp/a\n/tmp/b $(rm)".to_owned()
        )]
    );
}

#[test]
fn batch_refuses_missing_accepts_and_pr_check() {
    let no_kind = load(r#"sheprd.action({ batch = true }, function() end)"#);
    assert!(refusal(no_kind).to_string().contains("`batch` must be"));

    let pr_batch =
        r#"sheprd.action({ accepts = "pr", batch = true }, function() pr_check("ci_passed") end)"#;
    let error = load(pr_batch)
        .unwrap()
        .run::<Infallible>(0, |_| Verdict::Succeeded);
    assert_eq!(refusal(error), Refusal::StepOutsidePr("pr_check"));
}

#[test]
fn agent_cwd_works_with_space_and_refuses_worktree() {
    let ok_body = r#"
sheprd.action({ accepts = "space" }, function(fire)
  agent {
    harness = "claude",
    mode = "chat",
    space = fire.space.id,
    cwd = fire.space.path,
    prompt = "Review {space_name}",
  }
end)
"#;
    let (calls, end) = record(ok_body, 0);
    assert_eq!(end, End::Completed);
    let space = SpaceValues {
        id: "s1".to_owned(),
        name: "green-harbor".to_owned(),
        path: "/code/green-harbor".to_owned(),
        branch: "main".to_owned(),
        repo: "/code/sheprd".to_owned(),
        keeper: "herdr-core".to_owned(),
        ..SpaceValues::default()
    };
    let resolved = calls[0].resolve(&Values {
        space: Some(&space),
        ..Values::default()
    });
    let Step::Agent {
        space: resolved_space,
        cwd,
        ..
    } = resolved.call.step
    else {
        panic!("expected agent");
    };
    assert_eq!(resolved_space.as_deref(), Some("s1"));
    assert_eq!(cwd.as_deref(), Some("/code/green-harbor"));

    let bad_body = r#"sheprd.manual(function()
      agent { harness = "claude", cwd = "/tmp/x", worktree = "w", prompt = "p" }
    end)"#;
    let error = load(bad_body)
        .unwrap()
        .run::<Infallible>(0, |_| Verdict::Succeeded);
    assert!(refusal(error).to_string().contains("`cwd` must be"));
}

#[test]
fn run_input_deserializes_legacy_and_current_wire_formats() {
    let legacy_pane: RunInput = serde_json::from_str(r#"{"pane":"w1-p2"}"#).unwrap();
    assert_eq!(legacy_pane, RunInput::pr_pane("w1-p2"));
    assert_eq!(legacy_pane.single_pane_id(), Some("w1-p2"));

    let legacy_spaces: RunInput = serde_json::from_str(r#"{"spaces":["w1","w2"]}"#).unwrap();
    assert_eq!(
        legacy_spaces,
        RunInput::spaces(["w1".to_owned(), "w2".to_owned()])
    );

    let current = RunInput::new(
        InputKind::Issue,
        vec![ItemRef::Issue {
            repo: Some("org/app".to_owned()),
            number: 42,
        }],
    );
    let json = serde_json::to_string(&current).unwrap();
    let roundtrip: RunInput = serde_json::from_str(&json).unwrap();
    assert_eq!(roundtrip, current);
}

#[test]
fn plan_uses_run_detects_direct_and_branched_run_steps() {
    let with_run = plan(
        r#"sheprd.manual(function()
      local s = sh("true", { check = false })
      if not s.ok then run("setup") end
    end)"#,
    );
    assert!(with_run.uses_run());

    let without_run = plan(r#"sheprd.manual(function() sh("true") end)"#);
    assert!(!without_run.uses_run());
}
