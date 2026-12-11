use super::*;
use sheprd_chat_protocol::{RailComponent, RailTone};

#[test]
fn rail_panel_and_rail_remove_parse_plan_and_resolve_tokens() {
    let body = r#"
sheprd.action({ name = "sec", accepts = "space" }, function(fire)
  rail_panel {
    id = "security-scan",
    title = "Security Scan ({space_branch})",
    cwd = fire.space.path,
    pinned = true,
    badge = { text = "Running", tone = "accent" },
    below_header = { label = "Scanning {space_name}", value = 1, max = 3, tone = "accent" },
    body = {
      { type = "progress", label = "Phase 1", value = 33, max = 100, tone = "accent" },
      { type = "checklist", items = {
        { id = "deps", label = "Audit deps on {space_branch}", checked = true },
        { id = "agent", label = "Agent review", checked = false },
      }},
      { type = "actions", buttons = {
        { label = "Fix", tone = "danger", action = { kind = "draft", prompt = "Fix findings on {space_branch}" } },
      }},
    },
  }
  rail_remove("security-scan", { cwd = fire.space.path })
  rail_remove { id = "other-panel", cwd = fire.space.path, check = false }
end)
"#;
    let built = plan(body);
    let rendered = built.to_string();
    assert!(
        rendered.contains(
            r#"rail_panel security-scan "Security Scan ({space_branch})" in {space_path}"#
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains("rail_remove security-scan in {space_path}"),
        "{rendered}"
    );
    assert!(
        rendered.contains("rail_remove other-panel in {space_path}"),
        "{rendered}"
    );

    let (calls, _) = record(body, 0);
    assert_eq!(calls.len(), 3);

    let space = SpaceValues {
        id: "ws_1".to_owned(),
        name: "auth-fix".to_owned(),
        path: "/tmp/wt/auth-fix".to_owned(),
        branch: "feat/auth".to_owned(),
        repo: "/tmp/repo".to_owned(),
        keeper: "herdr-core".to_owned(),
        ..SpaceValues::default()
    };
    let values = Values {
        date: "2026-12-08",
        time: "11:00",
        space: Some(&space),
        ..Values::default()
    };
    let resolved = calls[0].resolve(&values);
    let Step::RailPanel { cwd, panel } = resolved.call.step else {
        panic!("expected RailPanel step");
    };
    assert_eq!(cwd.as_deref(), Some("/tmp/wt/auth-fix"));
    assert_eq!(panel.title, "Security Scan (feat/auth)");
    assert_eq!(
        panel.below_header.as_ref().unwrap().label.as_deref(),
        Some("Scanning auth-fix")
    );
    assert_eq!(panel.body.len(), 3);
    match &panel.body[0] {
        RailComponent::Progress(p) => {
            assert_eq!(p.value, Some(33));
            assert_eq!(p.max, 100);
            assert_eq!(p.tone, RailTone::Accent);
        }
        other => panic!("expected Progress, got {other:?}"),
    }
    panel.validate().unwrap();

    let resolved_remove = calls[1].resolve(&values);
    assert_eq!(
        resolved_remove.call.step,
        Step::RailRemove {
            id: "security-scan".to_owned(),
            cwd: Some("/tmp/wt/auth-fix".to_owned()),
        }
    );
}

#[test]
fn rail_panel_and_remove_reject_invalid_shapes_and_ids() {
    let bad_scripts = [
        r#"rail_panel("not-a-table")"#,
        r#"rail_panel { id = "bad id!", title = "T", body = {} }"#,
        r#"rail_panel { id = "ok", title = "T", unknown_field = true, body = {} }"#,
        r#"rail_panel { id = "ok", title = "T", body = { { type = "actions", buttons = { { label = "Go", action = { kind = "open_url", url = "javascript:alert(1)" } } } } } }"#,
        r#"rail_remove("bad id!")"#,
        r#"rail_remove { id = "" }"#,
    ];
    for script in bad_scripts {
        let wrapped = format!("sheprd.manual(function()\n  {script}\nend)\n");
        let err = Plan::build(&source(&wrapped), Limits::default());
        assert!(err.is_err(), "expected refusal for `{script}`");
    }
}

#[test]
fn approval_plan_surfaces_rail_panel_actions_and_links() {
    let body = r#"
sheprd.manual(function()
  rail_panel {
    id = "sec-actions",
    title = "Security",
    body = {
      { type = "actions", buttons = {
        { label = "Auto-fix", action = { kind = "send", prompt = "Fix the SSRF in proxy.rs" } },
        { label = "Advisory", action = { kind = "open_url", url = "https://example.com/advisory/1" } },
      }},
      { type = "kv", rows = {
        { key = "Docs", value = "Runbook", url = "https://example.com/runbook" },
      }},
    },
  }
end)
"#;
    let rendered = plan(body).to_string();
    assert!(
        rendered.contains("send action:") && rendered.contains("Fix the SSRF in proxy.rs"),
        "{rendered}"
    );
    assert!(
        rendered.contains("open url:") && rendered.contains("https://example.com/advisory/1"),
        "{rendered}"
    );
    assert!(
        rendered.contains("link:") && rendered.contains("https://example.com/runbook"),
        "{rendered}"
    );
}
