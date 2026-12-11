use super::*;
use sheprd_session::{Keeper, Workspace, Worktree};

fn workspace(id: &str, key: &str, keeper: Keeper, linked: bool) -> Workspace {
    Workspace {
        ahead_behind: None,
        branch: None,
        cwd: format!("/{key}/{id}"),
        custom_label: false,
        id: id.to_owned(),
        keeper,
        label: id.to_owned(),
        status: sheprd_client::protocol::AgentStatus::Unknown,
        tabs: Vec::new(),
        tokens: Vec::new(),
        worktree: Some(Worktree {
            key: key.to_owned(),
            label: key.to_owned(),
            linked,
        }),
    }
}

#[test]
fn only_repositories_both_keepers_hold_worktrees_of_are_read() {
    let herdr_1 = Session {
        workspaces: vec![
            workspace("main", "shared", Keeper::Herdr1, false),
            workspace("a", "shared", Keeper::Herdr1, true),
            workspace("b", "alone", Keeper::Herdr1, true),
        ],
        ..Session::default()
    };
    let core = Session {
        workspaces: vec![
            workspace("kept", "shared", Keeper::App, true),
            workspace("c", "theirs", Keeper::App, true),
        ],
        ..Session::default()
    };
    assert_eq!(
        folders(Some(&herdr_1), &core),
        ["/shared/a", "/shared/kept"]
    );
    assert!(folders(None, &core).is_empty());
}

#[test]
fn a_linked_worktrees_git_file_dates_it_and_a_main_checkout_has_none() {
    let root = tempfile::tempdir().unwrap();
    let main = root.path().join("main");
    std::fs::create_dir_all(main.join(".git")).unwrap();
    std::fs::create_dir_all(main.join("src")).unwrap();
    let linked = root.path().join("linked");
    std::fs::create_dir_all(linked.join("nested")).unwrap();
    std::fs::write(linked.join(".git"), "gitdir: /elsewhere\n").unwrap();
    assert!(born(&main.join("src")).is_none());
    let made = born(&linked).expect("a linked worktree is dated");
    assert_eq!(born(&linked.join("nested")), Some(made), "from a subfolder");
}

#[test]
fn the_poller_reads_each_folder_once_and_forgets_closed_ones() {
    let root = tempfile::tempdir().unwrap();
    let linked = root.path().join("linked");
    std::fs::create_dir_all(&linked).unwrap();
    std::fs::write(linked.join(".git"), "gitdir: /elsewhere\n").unwrap();
    let folder = linked.to_string_lossy().into_owned();
    let mut poller = Poller::default();
    assert!(!poller.poll(vec![folder.clone()]), "asked, not answered");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !poller.poll(vec![folder.clone()]) {
        assert!(std::time::Instant::now() < deadline, "answered in time");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(poller.births().knows(&folder));
    assert!(poller.asking.is_none(), "nothing left to ask");
    assert!(poller.poll(Vec::new()), "a closed worktree is forgotten");
    assert!(!poller.births().knows(&folder));
}
