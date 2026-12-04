use super::*;

fn workspace(id: &str, label: &str, key: Option<&str>) -> Workspace {
    Workspace {
        id: id.to_owned(),
        label: label.to_owned(),
        path: None,
        repo_key: key.map(str::to_owned),
    }
}

fn ids(spaces: &Spaces) -> Vec<&str> {
    spaces
        .passes
        .iter()
        .map(|space| space.id.as_str())
        .collect()
}

#[test]
fn named_spaces_keep_their_order_and_missing_ones_are_reported() {
    let open = vec![
        workspace("w1", "app", None),
        workspace("w2", "", None),
        workspace("w3", "docs", None),
    ];
    let wanted = ["w3".to_owned(), "gone".to_owned(), "w2".to_owned()];
    let spaces = choose(open, None, Some(&wanted));
    assert_eq!(ids(&spaces), ["w3", "w2"]);
    assert_eq!(spaces.missing, ["gone"]);
    // A space without a label is named by its id.
    assert_eq!(spaces.passes[1].name, "w2");
}

#[cfg(unix)]
#[test]
fn without_names_a_repository_script_takes_its_own_spaces() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("app");
    crate::testing::git(dir.path(), &["init", "-q", repo.to_str().unwrap()]);
    let key = repo.join(".git");
    let open = vec![
        workspace("w1", "app", key.to_str()),
        workspace("w2", "other", Some("/elsewhere/.git")),
        workspace("w3", "app-feature", key.to_str()),
    ];
    let spaces = choose(open.clone(), Some(&repo), None);
    assert_eq!(ids(&spaces), ["w1", "w3"]);
    // A personal script takes every space.
    assert_eq!(ids(&choose(open, None, None)), ["w1", "w2", "w3"]);
}

#[test]
fn at_most_sixteen_spaces_run() {
    let open = (0..20)
        .map(|n| workspace(&format!("w{n}"), "s", None))
        .collect();
    let spaces = choose(open, None, None);
    assert_eq!(spaces.passes.len(), MAX_PASSES);
    // The rest are named, so the run can say which it left out.
    assert_eq!(spaces.over_limit, ["w16", "w17", "w18", "w19"]);
}

#[test]
fn workspace_list_results_parse() {
    let result = serde_json::json!({ "type": "workspace_list", "workspaces": [
        { "workspace_id": "w4Y", "label": "moonframe",
          "worktree": { "checkout_path": "/code/moonframe", "repo_key": "/code/moonframe/.git" } },
        { "workspace_id": "w9", "label": "scratch" },
        { "label": "no id" }
    ] });
    let parsed = crate::herdr::parse_workspaces(&result);
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].path.as_deref(), Some("/code/moonframe"));
    assert_eq!(parsed[0].repo_key.as_deref(), Some("/code/moonframe/.git"));
    assert_eq!(parsed[1].path, None);
}
