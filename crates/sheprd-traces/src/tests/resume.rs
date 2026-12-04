use super::*;

fn indexed() -> (tempfile::TempDir, Store) {
    let home = tempfile::tempdir().unwrap();
    write(&claude_file(home.path()), fixtures::CLAUDE);
    let mut store = Store::in_memory().unwrap();
    index(&mut store, &host(), &roots(home.path()), &redactor(), NOW).unwrap();
    (home, store)
}

#[test]
fn sessions_under_a_folder_are_read_from_the_whole_index() {
    let (_home, store) = indexed();
    let id = host().id;
    let under = |folders: &[&str]| -> Vec<String> {
        store
            .sessions_under(&id, folders, 10)
            .unwrap()
            .into_iter()
            .map(|session| session.native_id)
            .collect()
    };
    assert_eq!(under(&["/home/me/code/app"]), ["0b5c7d1e"]);
    assert_eq!(under(&["/elsewhere", "/home/me/code"]), ["0b5c7d1e"]);
    assert_eq!(under(&["/home/me/code/app/"]), ["0b5c7d1e"]);
    // A folder whose name only starts the same is another folder.
    assert!(under(&["/home/me/code/ap"]).is_empty());
    assert!(under(&["/home/me/code/a%"]).is_empty());
    assert!(under(&[]).is_empty());
    assert!(
        store
            .sessions_under("another-host", &["/home/me/code/app"], 10)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_session_is_found_by_its_agents_own_id() {
    let (_home, store) = indexed();
    let id = host().id;
    // What the app reads the local host by.
    assert_eq!(store.local_host_id().unwrap(), Some(id.clone()));
    let found = store.sessions_named(&id, "0b5c7d1e").unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].cwd.as_deref(), Some("/home/me/code/app"));
    assert!(store.sessions_named(&id, "missing").unwrap().is_empty());
    assert!(
        store
            .sessions_named("another-host", "0b5c7d1e")
            .unwrap()
            .is_empty()
    );
}
