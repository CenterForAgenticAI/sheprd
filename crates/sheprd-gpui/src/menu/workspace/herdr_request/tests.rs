use super::*;

fn target(branch: &str, linked: bool) -> WorkspaceTarget {
    let mut target = WorkspaceTarget::kept(&sheprd_session::Workspace {
        ahead_behind: None,
        branch: Some(branch.into()),
        cwd: "/work/repo-wt".into(),
        custom_label: false,
        id: "w1".into(),
        keeper: sheprd_session::Keeper::Herdr1,
        label: "repo".into(),
        status: sheprd_backend::AgentStatus::Idle,
        tabs: Vec::new(),
        tokens: Vec::new(),
        worktree: Some(sheprd_session::Worktree {
            key: "/work/repo/.git".into(),
            label: "repo".into(),
            linked,
        }),
    });
    target.boot_id = "boot".into();
    target
}

#[test]
fn a_main_checkout_branches_in_its_own_folder_in_the_background() {
    let sent = params(&target("main", false), "/work/repo", "feat/new", None).unwrap();
    assert_eq!(sent["cwd"], "/work/repo");
    assert_eq!(sent["base"], "HEAD");
    assert_eq!(sent["branch"], "feat/new");
    assert_eq!(
        sent["focus"], false,
        "the person's workspace stays in front"
    );
    assert_eq!(sent["trust_repository"], false);
}

#[test]
fn a_linked_checkout_asks_its_main_checkout_from_its_own_branch() {
    let sent = params(
        &target("feat/busy", true),
        "/work/repo-wt",
        "feat/new",
        None,
    )
    .unwrap();
    assert_eq!(sent["cwd"], "/work/repo", "Herdr refuses a linked source");
    assert_eq!(sent["base"], "refs/heads/feat/busy");
    let sent = params(
        &target("feat/busy", true),
        "/work/repo-wt",
        "x",
        Some("HEAD"),
    )
    .unwrap();
    assert_eq!(
        sent["base"], "refs/heads/feat/busy",
        "its own HEAD, not the main checkout's"
    );
    let mut detached = target("feat/busy", true);
    detached.branch = None;
    assert!(params(&detached, "/work/repo-wt", "x", Some("HEAD")).is_err());
    let sent = params(
        &target("feat/busy", true),
        "/work/repo-wt",
        "x",
        Some("main"),
    )
    .unwrap();
    assert_eq!(sent["base"], "refs/heads/main");
}

#[test]
fn an_invalid_branch_or_base_is_refused_before_anything_is_sent() {
    assert!(params(&target("main", false), "/work/repo", "bad..name", None).is_err());
    assert!(
        params(
            &target("main", false),
            "/work/repo",
            "ok",
            Some("bad..base")
        )
        .is_err()
    );
}
