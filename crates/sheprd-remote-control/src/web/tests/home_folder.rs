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

#[test]
fn no_folder_holding_the_home_folder_is_a_project_root() {
    let dir = tempfile::tempdir().unwrap();
    let users = dir.path().join("Users");
    for name in ["me", "other"] {
        std::fs::create_dir_all(users.join(name)).unwrap();
    }
    let path = |name: &str| users.join(name).to_str().unwrap().to_owned();
    let layout = Layout {
        workspaces: vec![
            // The home folder named with a trailing slash, and another
            // user's home: neither makes a root of the folder holding both.
            workspace("w1", &format!("{}/", path("me"))),
            workspace("w2", &path("other")),
        ],
        ..Layout::default()
    };
    let folders = folders_in(&layout, Some(path("me")));
    assert!(folders.roots.is_empty(), "{:?}", folders.roots);
}

#[test]
fn the_usual_project_folders_in_home_are_roots_even_when_empty() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("me");
    for name in ["code", "Projects/app", "notes"] {
        std::fs::create_dir_all(home.join(name)).unwrap();
    }
    let path = |name: &str| home.join(name).to_str().unwrap().to_owned();
    let layout = Layout {
        workspaces: vec![workspace("w1", &path("Projects/app"))],
        ..Layout::default()
    };
    let folders = folders_in(&layout, Some(home.to_str().unwrap().to_owned()));
    let roots: Vec<&str> = folders
        .roots
        .iter()
        .map(|(root, _)| root.as_str())
        .collect();
    assert_eq!(roots, [path("Projects"), path("code")], "listed once each");
}
