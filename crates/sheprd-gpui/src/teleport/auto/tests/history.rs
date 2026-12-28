use super::*;
use std::time::Instant;

fn at(dir: &tempfile::TempDir) -> History {
    History::at(Some(dir.path().join("automatic-moves.json")))
}

#[test]
fn moves_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut history = at(&dir);
    assert_eq!(history.moves(), Some(&[][..]), "no file yet: none made");
    let made = moved("feat", "local", "a", 0);
    assert!(history.record(made.clone()));
    history.finish();
    assert_eq!(at(&dir).moves(), Some(&[made][..]));
}

#[test]
fn an_unreadable_history_is_not_an_empty_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("automatic-moves.json");
    for damaged in [
        "",
        "{}",
        r#"{"moves":[{"worktree":{"repo":"","branch":"b"},"from":"a","to":"b","at":1}]}"#,
    ] {
        std::fs::write(&path, damaged).unwrap();
        let mut history = at(&dir);
        assert!(history.moves().is_none(), "{damaged:?}");
        assert!(!history.record(moved("feat", "local", "a", 0)));
        drop(history);
        // Kept as it was, for the person to look at.
        assert_eq!(std::fs::read_to_string(&path).unwrap(), damaged);
    }
    assert!(History::at(None).moves().is_none(), "no state folder");
}

/// Asks as a window's tick does, a second later each time, until it says so.
fn saves(history: &mut History, now: &mut Instant) -> bool {
    (0..100).any(|_| {
        std::thread::sleep(Duration::from_millis(5));
        *now += Duration::from_secs(1);
        history.saved(*now)
    })
}

#[test]
fn a_failed_save_is_counted_tried_again_and_told_apart() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    let path = state.join("automatic-moves.json");
    let mut history = History::at(Some(path.clone()));
    // A file where the folder goes makes every save fail.
    std::fs::write(&state, "").unwrap();
    let made = moved("feat", "local", "a", 0);
    let mut now = Instant::now();
    assert!(history.record(made.clone()));
    assert!(!saves(&mut history, &mut now));
    assert_eq!(history.moves(), Some(&[made.clone()][..]));
    // The disk is back, and so are automatic moves, without a restart.
    std::fs::remove_file(&state).unwrap();
    assert!(saves(&mut history, &mut now));
    assert_eq!(History::at(Some(path.clone())).moves().unwrap().len(), 1);
    history.withdraw(&made);
    history.finish();
    assert_eq!(History::at(Some(path)).moves(), Some(&[][..]));
}

/// Teleport finds a fork by any remote, so the limits know it by any.
#[test]
fn a_fork_is_the_same_worktree_by_any_shared_remote() {
    let with = |name: &str, remotes: &[(&str, &str)]| {
        let remotes = remotes
            .iter()
            .map(|(name, url)| ((*name).to_owned(), RemoteId::parse(url).unwrap()))
            .collect();
        let name = name.into();
        Worktree::new(&RepoIdentity { name, remotes }, "feat").unwrap()
    };
    let mine = "git@github.com:me/app.git";
    let theirs = "https://github.com/them/project";
    let fork = with("app", &[("upstream", theirs), ("origin", mine)]);
    assert!(fork.same(&with("project", &[("origin", theirs)])));
    assert!(with("project", &[("origin", theirs)]).same(&fork));
    assert!(fork.same(&with("work", &[("origin", mine)])));
    assert!(!fork.same(&with("work", &[("origin", "git@github.com:me/other.git")])));

    // Bounded, with `origin` always among them.
    let urls: Vec<_> = (0..40).map(|at| format!("git@h.example:o/{at}")).collect();
    let mut many: Vec<_> = urls.iter().map(|url| ("other", url.as_str())).collect();
    many.push(("origin", mine));
    assert!(with("big", &many).same(&with("work", &[("origin", mine)])));
    let dir = tempfile::tempdir().unwrap();
    let mut history = at(&dir);
    let made = Move {
        worktree: with("big", &many),
        ..moved("feat", "local", "a", 0)
    };
    assert!(history.record(made.clone()));
    history.finish();
    assert_eq!(at(&dir).moves(), Some(&[made][..]));
}

#[test]
fn a_file_from_before_machines_and_forks_still_counts() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("automatic-moves.json"),
        r#"{"moves":[{"worktree":{"remote":"github.com/me/app","repo":"old","branch":"feat"},"from":"local","to":"a","at":1}]}"#,
    )
    .unwrap();
    let history = at(&dir);
    let [made] = history.moves().unwrap() else {
        panic!("one move was saved");
    };
    assert!(made.worktree.same(&worktree("feat")));
    assert_eq!(made.to_machine, None);
}

/// The longest names, all escaped, still make a file that loads.
#[test]
fn a_full_history_of_long_names_loads() {
    let dir = tempfile::tempdir().unwrap();
    let mut history = at(&dir);
    let long = "\u{1}".repeat(512);
    let made = Move {
        worktree: Worktree::new(&repository(&long, None), &long).unwrap(),
        from_machine: Some(long.clone()),
        to_machine: Some(long.clone()),
        ..moved("feat", &long, &long, 0)
    };
    for _ in 0..512 {
        assert!(history.record(made.clone()));
    }
    history.finish();
    assert_eq!(at(&dir).moves().unwrap().len(), 512);
}

#[test]
fn the_history_is_bounded_and_forgets_yesterday() {
    let dir = tempfile::tempdir().unwrap();
    let mut history = at(&dir);
    assert!(history.record(moved("old", "local", "a", 24 * HOUR)));
    for index in 0..600 {
        assert!(history.record(moved(&format!("b{index}"), "local", "a", 0)));
    }
    let moves = history.moves().unwrap();
    assert_eq!(moves.len(), 512);
    assert_eq!(moves[511].worktree, worktree("b599"));
    history.finish();
    assert_eq!(at(&dir).moves().unwrap().len(), 512);
}

#[test]
fn a_worktree_is_the_same_on_every_host() {
    let here = worktree("feat");
    let new = |name: &str, origin: Option<&str>, branch: &str| {
        Worktree::new(&repository(name, origin), branch).unwrap()
    };
    // Another folder name, another spelling of the remote.
    assert!(here.same(&new("work", Some("https://github.com/me/app"), "feat")));
    // A host that knows the repository by name alone.
    assert!(here.same(&new("app", None, "feat")));
    assert!(!here.same(&new("app", None, "other")));
    assert!(!here.same(&new("site", Some("git@github.com:me/site.git"), "feat")));
    assert!(!new("app", None, "feat").same(&new("site", None, "feat")));
}

#[test]
fn a_worktree_that_cannot_be_recognised_has_no_key() {
    assert!(Worktree::new(&repository("app", None), "").is_none());
    assert!(Worktree::new(&repository("", None), "feat").is_none());
    assert!(Worktree::new(&repository("app", None), &"b".repeat(513)).is_none());
}
