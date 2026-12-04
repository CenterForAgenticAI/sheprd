//! The home folder in the new workspace form: offered on its own, for a
//! chat in no project, but never a project, so its parent is no root.

use super::*;
use crate::hub::Workspace;
use crate::web::fragments::folders_in;

fn workspace(id: &str, cwd: &str) -> Workspace {
    Workspace {
        id: id.into(),
        label: id.into(),
        branch: None,
        cwd: cwd.into(),
        worktree: None,
        session: None,
        chats: Vec::new(),
        terminals: Vec::new(),
    }
}

#[test]
fn a_workspace_in_the_home_folder_makes_no_project_root_of_its_parent() {
    let dir = tempfile::tempdir().unwrap();
    let users = dir.path().join("Users");
    for name in ["me", "other", "me/code/app", "me/code/lib"] {
        std::fs::create_dir_all(users.join(name)).unwrap();
    }
    let path = |name: &str| users.join(name).to_str().unwrap().to_owned();
    let layout = Layout {
        workspaces: vec![
            workspace("w1", &path("me")),
            workspace("w2", &path("me/code/app")),
        ],
        ..Layout::default()
    };
    let folders = folders_in(&layout, Some(path("me")));
    let roots: Vec<&str> = folders
        .roots
        .iter()
        .map(|(root, _)| root.as_str())
        .collect();
    assert_eq!(
        roots,
        [path("me/code")],
        "another user's home is no project"
    );
    assert!(folders.offers(&path("me")));
    assert!(folders.offers(&path("me/code/lib")));
    assert!(!folders.offers(&path("other")));
}
