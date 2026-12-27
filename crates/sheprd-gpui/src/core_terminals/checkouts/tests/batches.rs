use super::*;
use sheprd_vcs::git::Identity;

#[test]
fn a_failed_batch_does_not_skip_later_worktrees() {
    let mut folders = vec![Answer {
        cwd: "/main".into(),
        identity: Lookup::Ready(Some(Identity {
            key: "/main/.git".into(),
            label: "main".into(),
            branch: None,
            root: "/main".into(),
            linked: false,
        })),
        upstream: None,
    }];
    folders.extend((0..BATCH_SIZE + 2).map(|i| Answer {
        cwd: format!("/trees/{i}"),
        identity: Lookup::Unavailable,
        upstream: None,
    }));
    // The first is in the batch that fails, the second is checked and missed.
    let known = ["/trees/0".to_owned(), format!("/trees/{BATCH_SIZE}")]
        .map(|cwd| (cwd, FolderCheckout::default()))
        .into();
    let mut calls = 0;
    let found = resolve_with(&folders, None, &known, |input| {
        calls += 1;
        if calls == 1 {
            return None;
        }
        let last = BATCH_SIZE + 1;
        assert_eq!(
            input,
            format!("/main/.git\n\n/trees/{BATCH_SIZE}\n\n\n/trees/{last}\n\n\n").as_bytes()
        );
        Some("\n/main/.git\n".into())
    });
    assert_eq!(calls, 2);
    assert_eq!(found.len(), 2);
    assert_eq!(found.get("/trees/0"), known.get("/trees/0"));
    assert!(found.contains_key(&format!("/trees/{}", BATCH_SIZE + 1)));
    for reply in ["/main/.git\n", "\n/main/.git", "/other/.git\n\n"] {
        assert!(
            resolve_with(&folders[..3], None, &HashMap::new(), |_| Some(reply.into())).is_empty()
        );
    }
}

#[test]
fn a_recovery_stands_until_git_names_another_repository() {
    let mut kept = FolderCheckout::default();
    kept.tree.key = "/main/.git".into();
    let git = |key: &str| {
        Lookup::Ready(Some(Identity {
            key: key.into(),
            label: String::new(),
            branch: None,
            root: String::new(),
            linked: true,
        }))
    };
    assert!(stands(&kept, &Lookup::Unavailable));
    assert!(stands(&kept, &git("/main/.git")));
    assert!(!stands(&kept, &git("/other/.git")));
    assert!(!stands(&kept, &Lookup::Ready(None)));
}
