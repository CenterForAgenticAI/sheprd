use super::*;

#[test]
fn automatic_names_use_the_repository_before_the_current_subfolder() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("project");
    let repo = gix::init(&root).unwrap();
    drop(repo);
    let child = root.join("src");
    std::fs::create_dir(&child).unwrap();
    assert_eq!(Names::default().name(child.to_str().unwrap()), "project");
    assert_eq!(Names::default().name(""), "~");
    let plain = dir.path().join("plain");
    std::fs::create_dir(&plain).unwrap();
    assert_eq!(Names::default().name(plain.to_str().unwrap()), "plain");
}
