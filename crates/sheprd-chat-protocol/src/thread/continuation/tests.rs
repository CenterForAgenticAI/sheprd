use super::*;

#[test]
fn agent_relayed_prompts_cannot_seed_an_edit() {
    for author in crate::Relayed::ALL {
        let prompt = crate::EntryKind::User {
            text: format!("{}\n\nReview the changes", author.header()),
            files: 0,
            guest: None,
            note: None,
        };
        assert_eq!(prompt.editable_prompt(), None);
    }
}

#[test]
fn only_complete_attachment_labels_can_be_removed() {
    assert_eq!(prompt_body("typed\n📎 a\n📎 b", 2), Some("typed"));
    assert_eq!(prompt_body("📎 a", 1), Some(""));
    assert_eq!(prompt_body("typed\n📎 secret\nname", 1), None);
    assert_eq!(prompt_body("typed\n📎 partial\n… (truncated)", 1), None);
    assert_eq!(prompt_body("typed\n📎 secret\n📎 forged", 1), None);
    assert_eq!(prompt_body("typed", usize::MAX), None);
}

#[test]
fn launch_is_consumed_once() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let id = ThreadId::random();
    let mut start = Launch {
        draft: Some("x".repeat(crate::MAX_PROMPT_SIZE)),
        fork: None,
        agent: Agent::Claude,
        cwd: dir.path().into(),
        parent: None,
        quote: "prior text".into(),
    };
    start.write(dir.path(), id)?;
    let launch = Launch::take(dir.path(), id)?;
    assert_eq!(launch.quote, start.quote);
    assert_eq!(launch.draft, start.draft);
    start.draft = Some("x".repeat(crate::MAX_PROMPT_SIZE + 1));
    assert!(matches!(start.write(dir.path(), id), Err(Error::Size)));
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
