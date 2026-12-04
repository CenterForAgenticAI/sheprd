use super::*;
use std::path::PathBuf;

const A: &str = "0123456789abcdef0123456789abcdef01234567";
const B: &str = "89abcdef0123456789abcdef0123456789abcdef";

#[test]
fn a_commit_is_a_full_lowercase_object_name() {
    let commit = Commit::parse(&format!("{A}\n")).unwrap();
    assert_eq!(commit.as_str(), A);
    assert_eq!(commit.short(), "0123456");
    assert!(Commit::parse(&"a".repeat(64)).is_some());
    for refused in [
        "0123456",
        "refs/heads/main",
        &A.to_uppercase(),
        &format!("{A}0"),
        &A.replace('0', "g"),
        "",
    ] {
        assert_eq!(Commit::parse(refused), None, "{refused}");
    }
}

#[test]
fn every_branch_is_offered_by_name_and_head_is_marked() {
    let output = [
        format!(" \0refs/heads/zeta\0{A}"),
        format!("*\0refs/heads/main\0{B}"),
        format!(" \0refs/heads/Alpha\0{A}"),
        format!(" \0refs/heads/beta\0{A}"),
        format!(" \0refs/heads/-hostile\0{A}"),
        " \0refs/heads/short\0abcdef1".to_owned(),
        format!(" \0refs/remotes/origin/main\0{A}"),
        "not a ref line".to_owned(), // i18n: data
    ]
    .join("\n");
    let bases = parse(&output);
    let names: Vec<_> = bases.branches.iter().map(|tip| tip.name.as_str()).collect();
    assert_eq!(names, ["Alpha", "beta", "main", "zeta"]);
    assert_eq!(bases.head.as_ref().map(Commit::as_str), Some(B));
    assert_eq!(bases.head_branch.as_deref(), Some("main"));
}

#[test]
fn a_detached_head_names_no_branch() {
    let bases = parse(&format!(" \0refs/heads/main\0{A}"));
    assert_eq!(bases.head, None);
    assert_eq!(bases.head_branch, None);
}

struct Repo {
    _temporary: tempfile::TempDir,
    config: PathBuf,
    main: PathBuf,
    linked: PathBuf,
}

impl Repo {
    /// `main` checked out at one commit, `feature` checked out in a linked
    /// checkout at another, and `idle` without a checkout.
    fn new() -> Self {
        let temporary = tempfile::tempdir().unwrap();
        let config = temporary.path().join("gitconfig");
        std::fs::write(&config, "").unwrap();
        let repo = Self {
            config,
            main: temporary.path().join("repo"),
            linked: temporary.path().join("linked"),
            _temporary: temporary,
        };
        std::fs::create_dir_all(&repo.main).unwrap();
        repo.git(&repo.main, &["init", "--initial-branch=main"]);
        repo.git(&repo.main, &["commit", "--allow-empty", "--message=one"]);
        repo.git(&repo.main, &["branch", "idle"]);
        let linked = repo.linked.to_string_lossy().into_owned();
        repo.git(&repo.main, &["worktree", "add", "-b", "feature", &linked]);
        repo.git(&repo.linked, &["commit", "--allow-empty", "--message=two"]);
        repo
    }

    fn git(&self, dir: &Path, args: &[&str]) -> String {
        let output = std::process::Command::new("git")
            .env("GIT_CONFIG_GLOBAL", &self.config)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["-c", "core.fsmonitor=false", "-c", "commit.gpgsign=false"])
            .args(["-c", "user.email=test@example.invalid"])
            .args(["-c", "user.name=Test", "-C"]) // i18n: data
            .arg(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    fn commit(&self, name: &str) -> String {
        self.git(&self.main, &["rev-parse", name])
    }

    fn key(&self) -> String {
        self.main.join(".git").to_string_lossy().into_owned()
    }
}

/// Against a real repository: branches with and without a checkout are all
/// offered, each with its full commit.
#[test]
fn a_real_repository_offers_every_branch_with_its_commit() {
    let repo = Repo::new();
    let input = Input {
        checkout: None,
        repo_key: Some(repo.key()),
        branch: "main".into(),
    };
    let bases = list(&input, &|| false).unwrap();
    let tips: Vec<_> = bases
        .branches
        .iter()
        .map(|tip| (tip.name.as_str(), tip.commit.as_str().to_owned()))
        .collect();
    assert_eq!(
        tips,
        [
            ("feature", repo.commit("feature")),
            ("idle", repo.commit("idle")),
            ("main", repo.commit("main")),
        ]
    );
    // The common directory's `HEAD` is the main checkout's.
    assert_eq!(bases.head_branch.as_deref(), Some("main"));
    assert_eq!(
        bases.head.as_ref().map(Commit::as_str),
        Some(repo.commit("main").as_str())
    );
}

/// A linked checkout's `HEAD` is its own, not the main checkout's.
#[test]
fn a_named_checkout_reads_its_own_head() {
    let repo = Repo::new();
    let input = Input {
        checkout: Some(repo.linked.to_string_lossy().into_owned()),
        repo_key: Some(repo.key()),
        branch: "feature".into(),
    };
    let bases = list(&input, &|| false).unwrap();
    assert_eq!(bases.head_branch.as_deref(), Some("feature"));
    assert_eq!(
        bases.head.as_ref().map(Commit::as_str),
        Some(repo.commit("feature").as_str())
    );
}

#[test]
fn a_detached_checkout_still_offers_its_head_commit() {
    let repo = Repo::new();
    repo.git(&repo.linked, &["switch", "--detach", "HEAD~1"]);
    let input = Input {
        checkout: Some(repo.linked.to_string_lossy().into_owned()),
        repo_key: Some(repo.key()),
        branch: "feature".into(),
    };
    let bases = list(&input, &|| false).unwrap();
    assert_eq!(bases.head_branch, None);
    assert_eq!(
        bases.head.as_ref().map(Commit::as_str),
        Some(repo.commit("main").as_str())
    );
}

#[test]
fn a_relative_checkout_is_refused_before_git_runs() {
    let input = Input {
        checkout: Some("relative/repo".into()),
        repo_key: None,
        branch: "main".into(),
    };
    assert!(matches!(
        list(&input, &|| false),
        Err(crate::Error::GitHub(sheprd_github::Error::PullRequest(
            sheprd_github::pull_request::Error::AbsolutePath
        )))
    ));
}

/// The pinned commit is what a new checkout starts from: the branch moving
/// after it was shown, or being deleted, changes nothing.
#[cfg(unix)]
#[test]
fn a_new_checkout_starts_from_the_commit_shown_even_once_its_branch_moves_or_goes() {
    use sheprd_remote::work::{NewWorktree, Repository, create};
    let repo = Repo::new();
    let input = Input {
        checkout: Some(repo.main.to_string_lossy().into_owned()),
        repo_key: Some(repo.key()),
        branch: "main".into(),
    };
    let shown = list(&input, &|| false).unwrap();
    let idle = shown
        .branches
        .iter()
        .find(|tip| tip.name == "idle")
        .unwrap()
        .commit
        .clone();
    // Another process moves `idle` to `feature`'s newer commit.
    repo.git(&repo.main, &["branch", "--force", "idle", "feature"]);
    assert_ne!(repo.commit("idle"), idle.as_str());

    let home = tempfile::tempdir().unwrap();
    let mut host =
        sheprd_remote::teleport::Host::new(&sheprd_client::ConnectTarget::Local).unwrap();
    host.env
        .push(("HOME".into(), home.path().to_string_lossy().into_owned()));
    host.env.push((
        "GIT_CONFIG_GLOBAL".into(),
        repo.config.to_string_lossy().into_owned(),
    ));
    let repository = Repository::Herdr2 {
        checkout: repo.main.to_string_lossy().into_owned(),
    };
    let make = |branch: &str| {
        let new = NewWorktree {
            branch,
            base: idle.as_str(),
            label: None,
        };
        create(&host, &repository, &new, &AtomicBool::new(false)).unwrap()
    };
    let moved = make("from-moved");
    assert_eq!(
        repo.git(Path::new(&moved.path), &["rev-parse", "HEAD"]),
        idle.as_str()
    );
    // Then `idle` is deleted altogether.
    repo.git(&repo.main, &["branch", "--delete", "--force", "idle"]);
    let gone = make("from-gone");
    assert_eq!(
        repo.git(Path::new(&gone.path), &["rev-parse", "HEAD"]),
        idle.as_str()
    );
}
