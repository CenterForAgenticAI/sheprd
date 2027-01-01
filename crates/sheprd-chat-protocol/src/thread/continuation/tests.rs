use super::*;

#[test]
fn launch_is_consumed_once() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let id = ThreadId::random();
    let start = Launch {
        fork: None,
        agent: Agent::Claude,
        cwd: dir.path().into(),
        parent: None,
        quote: "prior text".into(),
    };
    start.write(dir.path(), id)?;
    assert_eq!(Launch::take(dir.path(), id)?.quote, start.quote);
    assert!(Launch::take(dir.path(), id).is_err());
    Ok(())
}

#[test]
fn sweep_leaves_recent_and_unrelated_files_alone() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let old = ThreadId::random();
    let new = ThreadId::random();
    let other = dir.path().join("manual.continuation");
    let old_path = Launch::path(dir.path(), old);
    let new_path = Launch::path(dir.path(), new);
    for path in [&old_path, &new_path, &other] {
        let f = std::fs::File::create(path)?;
        if path != &new_path {
            f.set_modified(SystemTime::now() - MAX_AGE - Duration::from_secs(10))?;
        }
    }
    sweep(dir.path(), SystemTime::now());
    assert!(!old_path.exists());
    assert!(new_path.exists());
    assert!(other.exists());
    Ok(())
}
