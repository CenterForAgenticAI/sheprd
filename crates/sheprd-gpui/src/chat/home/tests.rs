#![allow(clippy::unwrap_used)]

use super::*;

#[test]
fn the_latest_branch_handoff_beats_repo_notes_and_other_branches_are_private() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private/memory.sqlite3");
    assert!(handoff(&path, Some("topic")).is_none());
    assert!(!path.exists());
    let mut db = Memory::open(&path).unwrap();
    for (at, branch, text) in [
        (1, Some("topic"), "Old plan"),
        (2, Some("topic"), "Updated plan"),
        (3, None, "Shared plan"),
        (4, Some("other"), "Unrelated plan"),
    ] {
        db.add(
            &sheprd_memory::New {
                branch,
                text,
                kind: Kind::Handoff,
                ..Default::default()
            },
            at,
        )
        .unwrap();
    }
    assert_eq!(handoff(&path, Some("topic")).unwrap().1, "Updated plan");
    assert_eq!(handoff(&path, Some("new")).unwrap().1, "Shared plan");
    assert_eq!(handoff(&path, None).unwrap().1, "Shared plan");
}

#[test]
fn a_shared_read_starts_once_and_never_evicts_work_in_flight() {
    let mut cache = HashMap::<PathBuf, Read<Vec<Resumable>>>::new();
    let repo = Path::new("repo");
    assert!(begin(&mut cache, repo));
    assert!(!begin(&mut cache, repo));
    for index in 0..32 {
        begin(&mut cache, Path::new(&index.to_string()));
    }
    assert!(!begin(&mut cache, Path::new("extra")));
    cache.get_mut(repo).unwrap().updated = Some(Instant::now());
    assert!(!begin(&mut cache, repo));
    assert!(begin(&mut cache, Path::new("extra")));
    assert!(!cache.contains_key(repo));
}

#[test]
fn a_task_is_named_by_its_first_line_and_fits_the_environment() {
    assert_eq!(
        launch::task("\n Fix\0 the relay \nand test it"),
        "Fix the relay"
    );
}

/// A start that failed in another project leaves its workspace, which the
/// next try takes over instead of making one more.
#[gpui::test]
fn a_start_tried_again_in_another_project_uses_the_same_workspace(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
    view.update(cx, |view, cx| {
        view.config.features.acp_chats = true;
        view.chats.program = crate::chat::Program::Found("/opt/sheprd-acp".into());
        let mut start = |made: Option<String>| {
            view.launch_in_folder(
                "/src/shop".into(),
                made,
                sheprd_chat_protocol::Agent::Claude,
                &sheprd_chat_protocol::Settings::default(),
                "Fix it",
                cx,
            )
            .unwrap()
            .workspace
        };
        let first = start(None);
        assert!(first.is_some());
        assert_eq!(start(first.clone()), first);
        let gone = start(Some("gone".into()));
        assert!(gone.is_some() && gone != first);
    });
}

#[test]
fn a_project_is_the_nearest_repository_not_one_around_it() {
    let dir = tempfile::tempdir().unwrap();
    let outer = dir.path().join("outer");
    let inner = outer.join("inner");
    std::fs::create_dir_all(inner.join("src")).unwrap();
    for repo in [&outer, &inner] {
        let made = sheprd_client::new_command("git")
            .args(["init", "-q"])
            .arg(repo)
            .status()
            .unwrap();
        assert!(made.success());
    }
    assert_eq!(project(&inner.join("src")).unwrap().top, inner);
    assert_eq!(project(&outer).unwrap().top, outer);
}
