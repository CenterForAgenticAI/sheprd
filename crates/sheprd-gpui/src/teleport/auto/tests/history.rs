use super::*;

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

#[test]
fn a_history_that_cannot_be_saved_stops_moves() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    let mut history = History::at(Some(state.join("automatic-moves.json")));
    // A file where the folder goes makes every save fail.
    std::fs::write(&state, "").unwrap();
    assert!(history.record(moved("feat", "local", "a", 0)));
    for _ in 0..500 {
        if history.moves().is_none() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the failed save went unnoticed");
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
