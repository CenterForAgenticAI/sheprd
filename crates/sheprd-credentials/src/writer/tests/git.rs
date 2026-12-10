//! `git check-ignore` in a private sandbox with an isolated environment.
use super::{sandbox::Sandbox, *};
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(10);

fn git(sandbox: &Sandbox, repo: &Path, args: &[&str]) {
    let status = sandbox
        .command("git", "setup.log")
        .arg("-C")
        .arg(repo)
        .args(args)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

#[test]
fn check_ignore_tells_ignored_from_committable_paths() {
    let sandbox = Sandbox::new();
    let repo = sandbox.dir.join("repo");
    std::fs::create_dir(&repo).unwrap();
    git(&sandbox, &repo, &["init", "-q"]);
    std::fs::write(repo.join(".gitignore"), ".env*\n.secrets/\n").unwrap();
    std::fs::write(repo.join(".env.tracked"), "A=1\n").unwrap();
    git(&sandbox, &repo, &["add", "-f", ".env.tracked"]);

    let check = |relative: &str| {
        check_ignored(
            sandbox.command("git", "check.log"),
            &repo,
            Path::new(relative),
            LIMIT,
        )
        .unwrap()
    };
    // Ignored, even before the file exists.
    assert_eq!(check(".env.local"), Tracking::Ignored);
    assert_eq!(check(".secrets/deploy_key"), Tracking::Ignored);
    // Not ignored, and tracked although its name matches.
    assert_eq!(check("config.txt"), Tracking::NotIgnored);
    assert_eq!(check(".env.tracked"), Tracking::NotIgnored);

    // A folder in no repository has nothing to commit it.
    let plain = sandbox.dir.join("plain");
    std::fs::create_dir(&plain).unwrap();
    assert_eq!(
        check_ignored(
            sandbox.command("git", "check.log"),
            &plain,
            Path::new(".env"),
            LIMIT
        )
        .unwrap(),
        Tracking::NoRepository
    );
}

#[test]
fn a_missing_git_is_an_error_not_an_answer() {
    let sandbox = Sandbox::new();
    std::fs::create_dir(sandbox.dir.join(".git")).unwrap();
    let missing = sandbox.command(sandbox.dir.join("no-such-git"), "missing.log");
    assert!(matches!(
        check_ignored(missing, &sandbox.dir, Path::new(".env"), LIMIT),
        Err(Error::GitSpawn(_))
    ));
}

#[test]
fn a_git_that_hangs_is_killed_at_the_limit() {
    let sandbox = Sandbox::new();
    std::fs::create_dir(sandbox.dir.join(".git")).unwrap();
    // `sleep` ignores the arguments meant for Git and outlives the limit.
    let mut slow = sandbox.command("/bin/sh", "slow.log");
    slow.args(["-c", "sleep 30", "sh"]);
    let started = std::time::Instant::now();
    assert!(matches!(
        check_ignored(
            slow,
            &sandbox.dir,
            Path::new(".env"),
            Duration::from_millis(200)
        ),
        Err(Error::GitTimeout)
    ));
    assert!(started.elapsed() < Duration::from_secs(10));
}
