use super::*;
use sheprd_chat_protocol::{
    RailSource,
    worktree_rail::{list_in, resolve_worktree_root},
};

#[test]
fn rail_panel_persists_after_run_and_rail_remove_deletes_it() {
    let fixture = Fixture::new();
    let repo = fixture.repo();
    let script = fixture.script(
        &repo,
        "security",
        r#"
sheprd.manual(function(fire)
  rail_panel {
    id = "findings",
    title = "Security Findings (" .. fire.date .. ")",
    badge = { text = "1 finding", tone = "danger" },
    below_header = { label = "Completed", value = 2, max = 2, tone = "success" },
    body = {
      { type = "list", items = {
        { title = "Hardcoded secret in config.rs", dot = "danger" },
      }},
    },
  }
  rail_panel {
    id = "temp-progress",
    title = "Temp Progress",
    body = { { type = "text", text = "Working" } },
  }
  rail_remove("temp-progress")
end)
"#,
    );
    let (run, ended) = run_script(&fixture, &script, &repo, false);
    assert_eq!(ended.state, RunState::Completed, "{:?}", ended.detail);

    let base = fixture.paths.worktree_rail.as_deref().unwrap();
    let root = resolve_worktree_root(&repo);
    let panels = list_in(base, &root).unwrap();
    assert_eq!(panels.len(), 1);
    assert_eq!(panels[0].panel.id, "findings");
    assert_eq!(panels[0].panel.title, "Security Findings (2026-10-22)");
    assert_eq!(panels[0].source, RailSource::Automation);
    assert_eq!(panels[0].owner.as_deref(), Some("security"));
    assert_eq!(panels[0].run_id, Some(run));
}

#[test]
fn running_automation_shows_progress_bar_while_running_and_cleans_up_on_finish() {
    let fixture = Fixture::new();
    let repo = fixture.repo();
    let base = fixture
        .paths
        .worktree_rail
        .as_deref()
        .unwrap()
        .to_path_buf();
    let root = resolve_worktree_root(&repo);
    let wt_dir = sheprd_chat_protocol::worktree_rail::worktree_dir(&base, &root);
    let snapshot_file = fixture.root().join("seen-during-run.json");

    // Step 2 inspects the worktree rail directory while the automation is running
    // and copies the automatic progress panel file so we can assert its contents.
    let cmd = format!(
        "cp \"{}/automation-run-\"*.json \"{}\"",
        wt_dir.display(),
        snapshot_file.display()
    );
    let script = fixture.script(
        &repo,
        "audit",
        &format!(
            r#"
sheprd.manual({{ name = "security-audit" }}, function()
  sh("true")
  sh('{cmd}')
end)
"#
        ),
    );
    let (run, ended) = run_script(&fixture, &script, &repo, false);
    assert_eq!(ended.state, RunState::Completed, "{:?}", ended.detail);

    // During step 2, the automatic progress panel existed with real step progress.
    let raw = std::fs::read_to_string(&snapshot_file).unwrap();
    let seen: sheprd_chat_protocol::WorktreeRailPanel = serde_json::from_str(&raw).unwrap();
    assert_eq!(seen.panel.id, format!("automation-run-{run}"));
    assert_eq!(seen.source, RailSource::Automation);
    assert_eq!(seen.run_id, Some(run));
    let progress = seen.panel.below_header.as_ref().unwrap();
    assert_eq!(progress.value, Some(1));
    assert_eq!(progress.max, 2);
    assert_eq!(progress.caption.as_deref(), Some("Step 2 of 2"));

    // Once finished, the transient progress panel is automatically removed.
    assert!(list_in(&base, &root).unwrap().is_empty());
}

#[test]
fn explicit_rail_panel_suppresses_duplicate_auto_progress_panel() {
    let fixture = Fixture::new();
    let repo = fixture.repo();
    let base = fixture
        .paths
        .worktree_rail
        .as_deref()
        .unwrap()
        .to_path_buf();
    let root = resolve_worktree_root(&repo);
    let wt_dir = sheprd_chat_protocol::worktree_rail::worktree_dir(&base, &root);
    let list_file = fixture.root().join("files-during-run.txt");

    let cmd = format!("ls \"{}\" > \"{}\"", wt_dir.display(), list_file.display());
    let script = fixture.script(
        &repo,
        "custom-progress",
        &format!(
            r#"
sheprd.manual(function()
  rail_panel {{
    id = "custom-sec",
    title = "Custom Security",
    below_header = {{ label = "Step 1", value = 1, max = 2, tone = "accent" }},
    body = {{ {{ type = "text", text = "Scanning" }} }},
  }}
  sh('{cmd}')
end)
"#
        ),
    );
    let (_, ended) = run_script(&fixture, &script, &repo, false);
    assert_eq!(ended.state, RunState::Completed, "{:?}", ended.detail);

    let files = std::fs::read_to_string(&list_file).unwrap();
    assert!(files.contains("custom-sec.json"), "{files}");
    assert!(!files.contains("automation-run-"), "{files}");
}
