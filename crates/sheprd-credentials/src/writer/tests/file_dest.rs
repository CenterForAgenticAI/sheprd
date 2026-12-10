//! `file:REL`: the whole value as a private file confined to the worktree.
use super::*;

#[test]
fn a_file_destination_holds_the_whole_value_privately() {
    let workspace = tempfile::tempdir().unwrap();
    let creds = tempfile::tempdir().unwrap();
    let roots = roots(workspace.path(), creds.path(), None);
    let dest = parse_destination("file:.secrets/deploy_key").unwrap();
    let key = SecretValue::new("-----BEGIN EXAMPLE-----\nnot real\n".to_owned()).unwrap();
    let receipt = write(&roots, "DEPLOY_KEY", &dest, &key).unwrap();
    assert_eq!(
        receipt.summary,
        "Wrote DEPLOY_KEY (33 bytes) to .secrets/deploy_key (mode 0600; redacted from chat)"
    );
    let path = workspace.path().join(".secrets/deploy_key");
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "-----BEGIN EXAMPLE-----\nnot real\n"
    );
    #[cfg(unix)]
    assert_eq!(mode(&path), 0o600);
    // A second write replaces it whole; no temporary file is left behind.
    write(&roots, "DEPLOY_KEY", &dest, &secret()).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), SECRET);
    let names: Vec<_> = std::fs::read_dir(workspace.path().join(".secrets"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, vec![std::ffi::OsString::from("deploy_key")]);

    assert!(remove(&roots, "DEPLOY_KEY", &dest).unwrap());
    assert!(!path.exists());
    assert!(!remove(&roots, "DEPLOY_KEY", &dest).unwrap());
}

#[test]
fn a_file_destination_refuses_escapes_and_directories() {
    let workspace = tempfile::tempdir().unwrap();
    let creds = tempfile::tempdir().unwrap();
    let roots = roots(workspace.path(), creds.path(), None);
    // A relative path that climbs out never parses, and a crafted one is
    // refused by the writer too.
    assert!(matches!(
        parse_destination("file:../outside"),
        Err(Error::PathEscapesRoot)
    ));
    assert!(matches!(
        parse_destination("file:/tmp/outside"),
        Err(Error::PathEscapesRoot)
    ));
    let crafted = Destination::File("../outside".into());
    assert!(matches!(
        write(&roots, "KEY", &crafted, &secret()),
        Err(Error::PathEscapesRoot)
    ));
    std::fs::create_dir(workspace.path().join("dir")).unwrap();
    let dir = parse_destination("file:dir").unwrap();
    assert!(matches!(
        write(&roots, "KEY", &dir, &secret()),
        Err(Error::NotFile { .. })
    ));
    assert!(matches!(
        remove(&roots, "KEY", &dir),
        Err(Error::NotFile { .. })
    ));
}

#[cfg(unix)]
#[test]
fn a_file_destination_refuses_symlinks_anywhere_on_its_path() {
    use std::os::unix::fs::symlink;
    let workspace = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let creds = tempfile::tempdir().unwrap();
    let roots = roots(workspace.path(), creds.path(), None);

    // A directory that links outside the worktree.
    symlink(outside.path(), workspace.path().join("linked")).unwrap();
    let through = parse_destination("file:linked/key").unwrap();
    assert!(matches!(
        write(&roots, "KEY", &through, &secret()),
        Err(Error::SymlinkRefused { .. })
    ));
    assert!(std::fs::read_dir(outside.path()).unwrap().next().is_none());

    // The file itself a link to one outside.
    let target = outside.path().join("victim");
    std::fs::write(&target, "keep").unwrap();
    symlink(&target, workspace.path().join("key")).unwrap();
    let link = parse_destination("file:key").unwrap();
    assert!(matches!(
        write(&roots, "KEY", &link, &secret()),
        Err(Error::SymlinkRefused { .. })
    ));
    assert!(matches!(
        remove(&roots, "KEY", &link),
        Err(Error::SymlinkRefused { .. })
    ));
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "keep");

    // The root itself a link.
    let root_link = outside.path().join("root");
    symlink(workspace.path(), &root_link).unwrap();
    let linked_root = Roots {
        workspace: Some(&root_link),
        ..roots
    };
    let plain = parse_destination("file:plain").unwrap();
    assert!(matches!(
        write(&linked_root, "KEY", &plain, &secret()),
        Err(Error::SymlinkRefused { .. })
    ));
}

/// Somebody swaps the checked directory for a link while a write runs.
#[cfg(unix)]
#[test]
fn a_directory_swapped_for_a_link_meanwhile_redirects_nothing() {
    use super::confined::Place;
    let workspace = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let place = Place::open(workspace.path(), Path::new("a/b/key"), true)
        .unwrap()
        .unwrap();
    std::fs::rename(workspace.path().join("a"), workspace.path().join("moved")).unwrap();
    std::fs::create_dir(outside.path().join("b")).unwrap();
    std::os::unix::fs::symlink(outside.path(), workspace.path().join("a")).unwrap();

    place.replace(SECRET.as_bytes()).unwrap();
    assert!(!outside.path().join("b/key").exists());
    assert_eq!(
        std::fs::read_to_string(workspace.path().join("moved/b/key")).unwrap(),
        SECRET
    );
    // The next write walks the path again and meets the link.
    assert!(matches!(
        Place::open(workspace.path(), Path::new("a/b/key"), true),
        Err(Error::SymlinkRefused { .. })
    ));
}
