use super::*;
use sheprd_client::ConnectTarget;
use std::{fs, path::Path, process::Command, time::Instant};

const IDLE: Duration = Duration::from_secs(20);

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t.invalid"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

fn host(home: &Path) -> Host {
    let mut host = Host::new(&ConnectTarget::Local).unwrap();
    host.env = vec![("HOME".into(), home.display().to_string())];
    host
}

fn read(host: &Host, folders: &[String], idle: Duration) -> Identities {
    identities(host, folders, idle, &AtomicBool::new(false))
}

#[test]
fn one_script_answers_every_kind_of_folder_in_order() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path().canonicalize().unwrap();
    let make = |name: &str| {
        let path = base.join(name);
        fs::create_dir_all(&path).unwrap();
        path
    };
    let repo = make("My 'odd' $repo");
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "a"]);
    let nested = make("My 'odd' $repo/src/deep");
    let linked = base.join("linked");
    git(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "topic",
            linked.to_str().unwrap(),
        ],
    );
    let detached = base.join("detached");
    git(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            detached.to_str().unwrap(),
        ],
    );
    let unborn = make("unborn");
    git(&unborn, &["init", "-q", "-b", "first"]);
    let plain = make("plain");
    let broken = make("broken");
    fs::write(broken.join(".git"), "broken git file").unwrap();
    let broken_nested = make("broken/src");

    let folders: Vec<String> = [
        &repo,
        &nested,
        &plain,
        &linked,
        &broken,
        &broken_nested,
        &detached,
        &unborn,
    ]
    .iter()
    .map(|path| path.display().to_string())
    .chain([
        base.join("missing").display().to_string(),
        "relative".into(),
        format!("{}\n/etc", plain.display()),
        plain.display().to_string(),
    ])
    .collect();
    let host = host(&make("home"));
    let Identities { found, error } = read(&host, &folders, IDLE);
    assert!(error.is_none(), "{error:?}");
    assert_eq!(found.len(), folders.len());

    // Exactly what asking Git about each alone says.
    for index in [0, 1, 3, 6, 7] {
        let alone = crate::work::identity(&host, &folders[index], &AtomicBool::new(false)).unwrap();
        assert_eq!(found[index], Found::Checkout(alone), "{}", folders[index]);
    }
    let checkout = |index: usize| match &found[index] {
        Found::Checkout(identity) => identity.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(checkout(0).label, "My 'odd' $repo");
    assert!(!checkout(1).linked);
    assert_eq!(checkout(3).branch.as_deref(), Some("topic"));
    assert!(checkout(3).linked);
    assert_eq!(checkout(3).key, checkout(0).key);
    assert_eq!(checkout(6).branch, None);
    assert_eq!(checkout(7).branch.as_deref(), Some("first"));
    assert_eq!(found[2], Found::Outside);
    for index in [4, 5, 8, 9, 10] {
        assert_eq!(found[index], Found::Unavailable, "{}", folders[index]);
    }
    assert_eq!(found[11], Found::Outside, "later answers stay in step");
}

#[test]
fn answers_before_a_blocked_folder_are_kept() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let bin = home.join(".local/bin");
    fs::create_dir_all(&bin).unwrap();
    // `git -C FOLDER ...`: blocks on one folder and fails on the others.
    crate::test_executable::write(
        bin.join("git"),
        "#!/bin/sh\ncase \"$2\" in */blocked) exec sleep 30 ;; esac\nexit 128\n",
        0o755,
    )
    .unwrap();
    let folders: Vec<String> = ["plain", "blocked", "after"]
        .iter()
        .map(|name| {
            let path = temp.path().join(name);
            fs::create_dir(&path).unwrap();
            path.display().to_string()
        })
        .collect();
    let started = Instant::now();
    let Identities { found, error } = read(&host(&home), &folders, Duration::from_secs(2));
    assert_eq!(found, [Found::Outside]);
    assert!(
        matches!(error, Some(sheprd_client::Error::ScriptTimeout)),
        "{error:?}"
    );
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[test]
fn a_record_cut_short_or_unexpected_ends_the_answers() {
    assert!(parse(b"").is_empty());
    assert_eq!(parse(b"outside\nunavail"), [Found::Outside]);
    assert_eq!(
        parse(b"outside\ncheckout\n/a/.git\n/a/.git\n"),
        [Found::Outside]
    );
    assert_eq!(
        parse(b"unavailable\nhello\noutside\n"),
        [Found::Unavailable]
    );
}
