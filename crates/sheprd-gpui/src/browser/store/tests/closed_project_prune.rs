use super::*;
use closed_projects::workspace;

#[test]
fn removed_linked_worktrees_are_forgotten_and_others_kept() {
    let scope = Scope::local("/tmp/herdr.sock".as_ref());
    let other = Scope::local("/tmp/other.sock".as_ref());
    let base = std::env::temp_dir().join("Chrome");
    let path = |name: &str| base.join(name).to_string_lossy().into_owned();
    let mut store = Store::default();
    store.remember_closed_project(&scope, "boot", &workspace(&path("merged"), "merged"), None);
    store.remember_closed_project(&scope, "boot", &workspace(&path("kept"), "kept"), None);
    let mut main = workspace(&path("main"), "main");
    main.worktree.as_mut().unwrap().linked = false;
    store.remember_closed_project(&scope, "boot", &main, None);
    store.remember_closed_project(&other, "boot", &workspace(&path("merged"), "merged"), None);

    assert_eq!(
        store.closed_linked_worktree_paths(&scope),
        vec![
            (path("merged"), "/work/repo/.git".to_owned()),
            (path("kept"), "/work/repo/.git".to_owned()),
        ],
        "a main checkout is never offered for pruning"
    );
    // The main checkout's folder is named, but only linked worktrees go.
    assert!(store.forget_removed_closed_worktrees(&scope, &[path("merged"), path("main")]));
    let left: Vec<_> = store
        .closed_projects(&scope)
        .map(|project| project.cwd.clone())
        .collect();
    assert_eq!(left, vec![path("kept"), path("main")]);
    assert_eq!(
        store.closed_projects(&other).count(),
        1,
        "other scopes stay"
    );
    assert!(!store.forget_removed_closed_worktrees(&scope, &[path("merged")]));
}
