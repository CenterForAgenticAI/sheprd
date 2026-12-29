//! End-to-end tests for Phase 1 write-once actions: personal scripts inheriting
//! repository context per pass, `batch = true` aggregation and multi-repo guard,
//! and blocking `run(...)` in personal scripts.

use super::*;
use crate::{
    approve::{self, Mode, Panes},
    drive::Drive,
    herdr::Herdr,
    scan,
};
use sheprd_automation::report::{InputKind, ItemRef, RunInput};
use std::fs;

fn run_personal(
    fixture: &Fixture,
    name: &str,
    body: &str,
    input: Option<RunInput>,
) -> (i64, Ended) {
    let dir = fixture.paths.personal();
    fs::create_dir_all(&dir).unwrap();
    let script = dir.join(format!("{name}.luau"));
    fs::write(&script, body).unwrap();
    let source = Source::read(&script).unwrap();
    let path = script.to_string_lossy().into_owned();
    let run = fixture
        .store()
        .start_run(&NewRun {
            path: path.clone(),
            name: source.name.clone(),
            trigger: 0,
            trigger_name: None,
            reason: Reason::Manual,
            scheduled: None,
            hash: source.hash.clone(),
            started_at: now(),
            input: input.clone(),
        })
        .unwrap()
        .unwrap();
    let job = Job {
        on_pr: false,
        by_hand: false,
        hook: None,
        run,
        path,
        repo: None,
        source,
        worktree: None,
        trigger: 0,
        date: "2026-12-04".to_owned(),
        time: "11:00".to_owned(),
        input,
        stop: Arc::new(AtomicBool::new(false)),
    };
    let drive = Drive::Herdr(Herdr::new(None, None));
    let ended = execute(
        &fixture.paths,
        &fixture.settings(),
        &drive,
        &Arc::default(),
        &job,
    )
    .unwrap();
    (run, ended)
}

#[test]
fn personal_file_action_inherits_repo_and_passes_quoted_env_tokens() {
    let fixture = Fixture::new();
    let repo = fixture.repo();
    let f1 = repo.join("src/a.txt");
    let f2 = repo.join("src/b space.txt");
    fs::create_dir_all(repo.join("src")).unwrap();
    fs::write(&f1, "one").unwrap();
    fs::write(&f2, "two").unwrap();
    let out = fixture.root().join("file-passes.txt");
    let body = format!(
        r#"sheprd.caps {{ agents_per_run = 0, tokens_per_day = 0, wall_time = "5m" }}
sheprd.action({{ name = "audit", title = "Audit File", accepts = "file" }}, function(fire)
  sh("printf '%s|%s|%s\\n' \"$PWD\" {{file_rel_path}} {{file_name}} >> '{out}'")
end)
"#,
        out = out.display()
    );
    let input = RunInput::new(
        InputKind::File,
        vec![
            ItemRef::File {
                path: f1.to_string_lossy().into_owned(),
            },
            ItemRef::File {
                path: f2.to_string_lossy().into_owned(),
            },
        ],
    );
    let (run, ended) = run_personal(&fixture, "audit", &body, Some(input));
    assert_eq!(ended.state, RunState::Completed, "{:?}", ended.detail);
    let steps = fixture.store().steps(run).unwrap();
    assert_eq!(steps.len(), 2);
    assert!(steps[0].summary.starts_with("src/a.txt · "));
    assert!(steps[1].summary.starts_with("src/b space.txt · "));
    let recorded = fs::read_to_string(&out).unwrap();
    let lines: Vec<&str> = recorded.lines().collect();
    assert_eq!(lines.len(), 2, "{recorded}");
    let canon_repo = fs::canonicalize(&repo).unwrap();
    assert_eq!(
        lines[0],
        format!("{}|src/a.txt|a.txt", canon_repo.display())
    );
    assert_eq!(
        lines[1],
        format!("{}|src/b space.txt|b space.txt", canon_repo.display())
    );
}

#[test]
fn batch_action_runs_once_with_bounded_batch_tokens_and_shared_repo() {
    let fixture = Fixture::new();
    let repo = fixture.repo();
    let f1 = repo.join("alpha.rs");
    let f2 = repo.join("beta.rs");
    fs::write(&f1, "fn a() {}").unwrap();
    fs::write(&f2, "fn b() {}").unwrap();
    let out = fixture.root().join("batch-out.txt");
    let body = format!(
        r#"sheprd.caps {{ agents_per_run = 0, tokens_per_day = 0, wall_time = "5m" }}
sheprd.action({{ name = "audit-batch", accepts = "file", batch = true }}, function(fire)
  sh("printf 'count={{batch_count}} kind={{batch_kind}} pwd=%s\\nids=%s\\n' \"$PWD\" {{batch_ids}} > '{out}'")
end)
"#,
        out = out.display()
    );
    let input = RunInput::new(
        InputKind::File,
        vec![
            ItemRef::File {
                path: f1.to_string_lossy().into_owned(),
            },
            ItemRef::File {
                path: f2.to_string_lossy().into_owned(),
            },
        ],
    );
    let (run, ended) = run_personal(&fixture, "audit-batch", &body, Some(input));
    assert_eq!(ended.state, RunState::Completed, "{:?}", ended.detail);
    let steps = fixture.store().steps(run).unwrap();
    assert_eq!(steps.len(), 1);
    assert!(steps[0].summary.starts_with("batch (2 files) · "));
    let recorded = fs::read_to_string(&out).unwrap();
    let canon_repo = fs::canonicalize(&repo).unwrap();
    assert!(
        recorded.contains(&format!("count=2 kind=file pwd={}", canon_repo.display())),
        "{recorded}"
    );
    assert!(recorded.contains("alpha.rs\nbeta.rs"), "{recorded}");
}

#[test]
fn multi_repo_batch_clears_effective_repo_for_single_repo_steps() {
    let fixture = Fixture::new();
    let r1 = fixture.repo();
    let r2 = fixture.root().join("repo-two");
    fs::create_dir_all(&r2).unwrap();
    git(&r2, &["init", "-q", "-b", "main"]);
    let body = r#"sheprd.caps { agents_per_run = 0, tokens_per_day = 0, wall_time = "5m" }
sheprd.action({ name = "pull-all", accepts = "repo", batch = true }, function(fire)
  pull("main")
end)
"#;
    let input = RunInput::new(
        InputKind::Repo,
        vec![
            ItemRef::Repo {
                path: r1.to_string_lossy().into_owned(),
            },
            ItemRef::Repo {
                path: r2.to_string_lossy().into_owned(),
            },
        ],
    );
    let (run, ended) = run_personal(&fixture, "pull-all", body, Some(input));
    assert_eq!(ended.state, RunState::Stopped);
    let steps = fixture.store().steps(run).unwrap();
    assert_eq!(steps[0].state, StepState::Failed);
    assert!(
        steps[0].log_tail.contains("has no repository"),
        "{}",
        steps[0].log_tail
    );
}

#[test]
fn personal_script_cannot_call_run_and_plan_shows_personal_scope() {
    let fixture = Fixture::new();
    let dir = fixture.paths.personal();
    fs::create_dir_all(&dir).unwrap();

    let with_run = dir.join("bad.luau");
    fs::write(
        &with_run,
        "sheprd.caps { agents_per_run = 0, tokens_per_day = 0, wall_time = \"5m\" }\n\
         sheprd.action({ accepts = \"repo\" }, function() run(\"setup\") end)\n",
    )
    .unwrap();
    let source = Source::read(&with_run).unwrap();
    let row = scan::plan_row(&source, with_run.to_string_lossy().into_owned(), None, 1);
    assert!(
        row.error
            .as_deref()
            .is_some_and(|e| e.contains("personal script cannot call run()")),
        "{:?}",
        row.error
    );
    let err = approve::approve(
        &fixture.paths,
        &fixture.store(),
        &Herdr::new(None, None),
        &with_run,
        Mode::Hash(&source.hash),
        Panes::default(),
        |_| Ok(None),
    );
    assert!(matches!(err, Err(crate::Error::PersonalCannotRun)));

    let good = dir.join("good.luau");
    fs::write(
        &good,
        "sheprd.caps { agents_per_run = 0, tokens_per_day = 0, wall_time = \"5m\" }\n\
         sheprd.action({ accepts = \"repo\" }, function() sh(\"true\") end)\n",
    )
    .unwrap();
    let good_source = Source::read(&good).unwrap();
    let good_row = scan::plan_row(&good_source, good.to_string_lossy().into_owned(), None, 1);
    assert!(
        good_row
            .plan
            .as_deref()
            .is_some_and(|p| p.contains("scope: personal (uses the repository of each input item)")),
        "{:?}",
        good_row.plan
    );
}

#[test]
fn mixed_file_batch_with_non_repo_file_clears_effective_repo() {
    let fixture = Fixture::new();
    let repo = fixture.repo();
    let in_repo = repo.join("a.txt");
    fs::write(&in_repo, "in repo\n").unwrap();
    let outside = fixture.root().join("outside.txt");
    fs::write(&outside, "outside\n").unwrap();

    let body = r#"
sheprd.caps { agents_per_run = 0, tokens_per_day = 0, wall_time = "5m" }
sheprd.action({ name = "pull-mixed", accepts = "file", batch = true }, function(fire)
  pull("main")
end)
"#;
    let input = RunInput::new(
        InputKind::File,
        vec![
            ItemRef::File {
                path: in_repo.to_string_lossy().into_owned(),
            },
            ItemRef::File {
                path: outside.to_string_lossy().into_owned(),
            },
        ],
    );
    let (run, ended) = run_personal(&fixture, "pull-mixed", body, Some(input));
    assert_eq!(ended.state, RunState::Stopped);
    let steps = fixture.store().steps(run).unwrap();
    assert_eq!(steps[0].state, StepState::Failed);
    assert!(
        steps[0].log_tail.contains("has no repository"),
        "{}",
        steps[0].log_tail
    );
}

#[test]
fn large_batch_json_remains_valid_json_and_default_branch_ignores_feature_head() {
    use crate::runner::passes::Pass;
    use sheprd_automation::IssueValues;

    // 16 issues with 8 KiB bodies each would exceed 32 KiB if truncated blindly.
    let big_body = "x".repeat(8 * 1024);
    let passes: Vec<Pass> = (1..=16)
        .map(|n| {
            Pass::Issue(IssueValues {
                number: n,
                title: format!("Issue #{n}"),
                body: big_body.clone(),
                url: format!("https://github.com/org/repo/issues/{n}"),
                labels: "bug".to_owned(),
                repo: "/tmp/repo".to_owned(),
            })
        })
        .collect();
    let folded = passes::fold_batch_for_test(InputKind::Issue, passes);
    let Pass::Batch { values, .. } = folded else {
        panic!("expected Pass::Batch");
    };
    assert!(values.json.len() <= 32 * 1024);
    let parsed: Vec<serde_json::Value> = serde_json::from_str(&values.json).unwrap();
    assert!(!parsed.is_empty());

    // Default branch resolves `main` even when HEAD is checked out on `feature/x`.
    let fixture = Fixture::new();
    let repo = fixture.repo();
    git(&repo, &["checkout", "-q", "-b", "feature/x"]);
    assert_eq!(
        crate::agents::git_branch(&repo).as_deref(),
        Some("feature/x")
    );
    assert_eq!(
        crate::agents::git_default_branch(&repo).as_deref(),
        Some("main")
    );
}

#[test]
fn repository_script_keeps_its_own_repo_even_with_another_repo_input() {
    let fixture = Fixture::new();
    let repo_a = fixture.repo();
    let repo_b = fixture.root().join("repo-b");
    fs::create_dir_all(&repo_b).unwrap();
    git(&repo_b, &["init", "-q", "-b", "main"]);
    let out_file = fixture.root().join("pwd.txt");

    let dir = repo_a.join(".herdr/automations");
    fs::create_dir_all(&dir).unwrap();
    let script = dir.join("pinned.luau");
    let body = format!(
        "sheprd.caps {{ agents_per_run = 0, tokens_per_day = 0, wall_time = \"5m\" }}\n\
         sheprd.action({{ name = \"check\", accepts = \"repo\" }}, function(fire)\n\
           sh(\"pwd > {}\")\n\
         end)\n",
        out_file.display()
    );
    fs::write(&script, &body).unwrap();
    let source = Source::read(&script).unwrap();
    let path = script.to_string_lossy().into_owned();
    let input = RunInput::new(
        InputKind::Repo,
        vec![ItemRef::Repo {
            path: repo_b.to_string_lossy().into_owned(),
        }],
    );
    let run = fixture
        .store()
        .start_run(&NewRun {
            path: path.clone(),
            name: source.name.clone(),
            trigger: 0,
            trigger_name: Some("check".to_owned()),
            reason: Reason::Manual,
            scheduled: None,
            hash: source.hash.clone(),
            started_at: now(),
            input: Some(input.clone()),
        })
        .unwrap()
        .unwrap();
    let job = Job {
        on_pr: false,
        by_hand: false,
        hook: None,
        run,
        path,
        repo: Some(repo_a.clone()),
        source,
        worktree: None,
        trigger: 0,
        date: "2026-04-16".to_owned(),
        time: "09:00".to_owned(),
        input: Some(input),
        stop: Arc::new(AtomicBool::new(false)),
    };
    let ended = execute(
        &fixture.paths,
        &fixture.settings(),
        &Drive::Herdr(Herdr::new(None, None)),
        &Arc::default(),
        &job,
    )
    .unwrap();
    assert_eq!(ended.state, RunState::Completed);
    let recorded = fs::read_to_string(&out_file).unwrap();
    let canon_a = fs::canonicalize(&repo_a).unwrap();
    assert_eq!(recorded.trim(), canon_a.to_string_lossy());
}
