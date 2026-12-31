use super::*;

fn later(from: Instant, seconds: u64) -> Instant {
    from + Duration::from_secs(seconds)
}

/// Installs `text` as `path`, as a package does: a new file renamed over it.
fn install(path: &Path, text: &str) {
    let next = path.with_extension("new");
    std::fs::write(&next, text).unwrap();
    std::fs::rename(next, path).unwrap();
}

#[test]
fn a_new_program_counts_once_it_settled_and_ran() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sheprd-acp");
    install(&path, "old");
    let start = Instant::now();
    let mut program = Program::at(path.clone(), start).unwrap();
    assert!(!program.replaced_with(later(start, 60), |_| panic!("nothing changed")));

    install(&path, "newer");
    assert!(!program.replaced_with(later(start, 61), |_| panic!("not looked at yet")));
    assert!(!program.replaced_with(later(start, 120), |_| panic!("just seen")));
    // Replaced again meanwhile: the wait starts over.
    install(&path, "newest one");
    assert!(!program.replaced_with(later(start, 151), |_| panic!("just seen")));
    assert!(program.replaced_with(later(start, 182), |_| true));
    // It is asked once, and stays ready between looks.
    assert!(program.replaced_with(later(start, 183), |_| panic!("asked again")));
    assert!(program.replaced_with(later(start, 250), |_| panic!("asked again")));
}

#[test]
fn a_program_that_does_not_run_or_went_away_takes_nothing_over() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sheprd-acp");
    install(&path, "old");
    let start = Instant::now();
    let mut program = Program::at(path.clone(), start).unwrap();
    install(&path, "broken");
    assert!(!program.replaced_with(later(start, 60), |_| true));
    assert!(!program.replaced_with(later(start, 95), |_| false));
    assert!(!program.replaced_with(later(start, 96), |_| panic!("asked again")));
    assert!(!program.replaced_with(later(start, 200), |_| panic!("asked again")));
    std::fs::remove_file(&path).unwrap();
    assert!(!program.replaced_with(later(start, 300), |_| panic!("it is gone")));
}

#[cfg(unix)]
#[test]
fn only_a_program_that_says_it_is_this_one_answers() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let script = |name: &str, body: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        path
    };
    assert!(answers(&script("good", "echo sheprd-acp 0.1.0")));
    assert!(!answers(&script("other", "echo something else")));
    assert!(!answers(&script("fails", "echo sheprd-acp 0.1.0; exit 1")));
    assert!(!answers(&dir.path().join("missing")));
}

#[test]
fn a_chat_with_more_than_a_command_line_says_is_not_restarted() {
    let builtin = |args: Vec<OsString>| Options {
        agent: AgentChoice::Builtin {
            agent: crate::agents::Agent::Claude,
            args,
        },
        ..Options::command("unused".into(), Vec::new())
    };
    let endpoint = EndpointId::random();
    let of = |options: &Options, adapter| {
        let thread = Some(ThreadId::random());
        Launch::of(options, adapter, Path::new("/"), Some(&endpoint), thread).is_some()
    };
    assert!(of(&builtin(Vec::new()), false));
    assert!(!of(&builtin(vec!["--flag".into()]), false));
    assert!(!of(&builtin(Vec::new()), true));
    let headless = Options {
        headless: true,
        ..builtin(Vec::new())
    };
    assert!(!of(&headless, false));
    assert!(!of(&Options::command("agent".into(), Vec::new()), false));
}

#[test]
fn only_a_chat_that_can_move_waits_for_an_update() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sheprd-acp");
    install(&path, "old");
    let start = Instant::now();
    let watched = |headless| {
        let options = Options {
            agent: AgentChoice::Builtin {
                agent: crate::agents::Agent::Claude,
                args: Vec::new(),
            },
            headless,
            ..Options::command("unused".into(), Vec::new())
        };
        let endpoint = EndpointId::random();
        let thread = Some(ThreadId::random());
        let launch = Launch::of(&options, false, dir.path(), Some(&endpoint), thread);
        watch(Program::at(path.clone(), start), launch)
    };
    // It never looks, so its deadline would stay past and spin the session.
    assert!(watched(true).is_none());
    let (mut program, _) = watched(false).unwrap();
    let due = program.deadline();
    assert!(!program.replaced_with(due, |_| panic!("nothing changed")));
    assert!(program.deadline() > due);
}

#[test]
fn a_file_that_does_not_read_is_removed_and_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("chat.json");
    std::fs::write(&file, "{\"version\":1}").unwrap();
    assert!(take(&file).is_err());
    assert!(!file.exists());
}

#[test]
fn a_lock_still_held_is_waited_for_only_after_a_handover() {
    let mut tries = 0;
    let mut take = || {
        tries += 1;
        if tries == 3 { Ok(()) } else { Err(()) }
    };
    assert_eq!(patiently(false, &mut take), Err(()));
    assert_eq!(patiently(true, &mut take), Ok(()));
}
