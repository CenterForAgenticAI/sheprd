use super::*;
use crate::control::pull_requests::UnopenedBranch;

fn reader(enabled: bool) -> Reader {
    Reader::new(enabled).standing_in(true)
}

#[test]
fn the_daemon_reads_badges_only_while_sheprd_is_away() {
    let start = Instant::now();
    let upkeep = Upkeep {
        started: start,
        ..Upkeep::default()
    };
    // Sheprd gets time to publish after the daemon starts.
    assert!(!upkeep.away(start));
    assert!(upkeep.away(start + AWAY));
    mark(&upkeep.published, start + AWAY);
    assert!(!upkeep.away(start + AWAY));
    assert!(upkeep.away(start + AWAY * 2));

    assert!(!reader(false).leads(), "Sheprd may still publish");
    assert!(reader(true).leads());
    let mut closed = reader(false);
    closed.upkeep.started = start - AWAY;
    assert!(closed.leads());
    closed.published();
    assert!(!closed.leads());
    // A demo's daemon never reads.
    let mut demo = Reader::new(false);
    demo.upkeep.started = start - AWAY;
    assert!(!demo.leads());
}

#[test]
fn badges_are_live_while_sheprd_or_the_daemon_keeps_them() {
    let now = Instant::now();
    let upkeep = Upkeep::default();
    assert!(!upkeep.live(false, now));
    mark(&upkeep.published, now);
    assert!(upkeep.live(false, now));
    // An enabled daemon ignores Sheprd's findings, so they vouch for none.
    assert!(!upkeep.live(true, now));
    assert!(!upkeep.live(false, now + AWAY));
    mark(&upkeep.read, now);
    assert!(upkeep.live(true, now));
    assert!(upkeep.live(false, now + AWAY));
    assert!(!upkeep.live(false, now + LIVE));
}

#[test]
fn standing_in_lends_phones_no_checks_or_logs() {
    use crate::control::changes::Wanted;
    let reader = reader(false);
    assert!(!reader.enabled());
    assert_eq!(
        reader.answer("/not/a/checkout", &Wanted::Checks),
        Err(Failure::GitHubSignIn)
    );
}

#[test]
fn new_checkouts_come_first_and_the_rest_wait_their_turn() {
    let now = Instant::now();
    let places: Vec<Place> = ["a", "b", "c"]
        .map(|id| (id.into(), format!("/{id}"), "main".into()))
        .into();
    let later = |seconds| now + Duration::from_secs(seconds);
    let mut next = HashMap::from([(places[0].clone(), later(1)), (places[1].clone(), later(2))]);
    assert_eq!(due(&places, &next, now), Some(&places[2]));
    next.insert(places[2].clone(), later(3));
    assert_eq!(due(&places, &next, now), None);
    assert_eq!(due(&places, &next, later(3)), Some(&places[0]));
}

#[test]
fn a_checkout_that_changed_is_looked_up_again_soon() {
    // A commit ends the cached answer without asking GitHub.
    assert_eq!(wait(&Ok(Err(Failure::Gone)), REFRESH), Some(RETRY));
    assert_eq!(wait(&Ok(Ok(None)), REFRESH), Some(REFRESH));
    assert_eq!(wait(&Ok(Err(Failure::GitHubScope)), REFRESH), Some(REFRESH));
    assert_eq!(wait(&Ok(Err(Failure::RateLimited)), REFRESH), None);
    assert_eq!(wait(&Ok(Err(Failure::GitHubPending)), REFRESH), None);
}

#[test]
fn a_lookup_replaces_its_own_badge_and_a_failed_one_keeps_it() {
    let place: Place = ("w1".into(), "/src/api".into(), "fix".into());
    let mut badges = PullRequests {
        boot_id: "boot".into(),
        ..PullRequests::default()
    };
    record(&mut badges, &place, &Ok(Ok(None)));
    record(&mut badges, &place, &Ok(Ok(None)));
    assert_eq!(badges.absent.len(), 1);
    assert!(badges.valid() && badges.stands());
    record(&mut badges, &place, &Ok(Err(Failure::RateLimited)));
    assert_eq!(badges.absent.len(), 1);
    record(&mut badges, &place, &Ok(Err(Failure::GitHubSignIn)));
    assert!(badges.absent.is_empty() && !badges.stands());
}

#[test]
fn a_note_of_unopened_commits_ends_once_no_lookup_backs_it() {
    let noted = |id: &str| UnopenedBranch {
        workspace_id: id.into(),
        cwd: "/src/api".into(),
        branch: "fix".into(),
        commits: 2,
    };
    let place: Place = ("w1".into(), "/src/api".into(), "fix".into());
    let after = |result: Lookup| {
        let mut badges = PullRequests {
            boot_id: "boot".into(),
            unopened: vec![noted("w1"), noted("w2")],
            ..PullRequests::default()
        };
        record(&mut badges, &place, &result);
        badges.unopened
    };
    let others = vec![noted("w2")];
    assert_eq!(after(Ok(Err(Failure::GitHubScope))), others);
    assert_eq!(after(Ok(Ok(Some(super::super::tests::pr())))), others);
    // Still none, or no answer this time.
    assert_eq!(after(Ok(Ok(None))).len(), 2);
    assert_eq!(after(Ok(Err(Failure::RateLimited))).len(), 2);
}

#[cfg(unix)]
#[test]
fn a_checkouts_own_config_runs_no_program() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().join("repo");
    std::fs::create_dir(&cwd).unwrap();
    let ran = dir.path().join("ran");
    let git = |args: &[&str]| super::super::super::local::git(&cwd, args).unwrap();
    git(&["init", "-b", "main"]);
    std::fs::write(cwd.join("file"), "one").unwrap();
    git(&["add", "file"]);
    let program = format!("touch '{}'; cat", ran.display());
    git(&["config", "core.fsmonitor", &program]);
    assert_eq!(uncommitted(&cwd), Some(true));
    assert!(!ran.exists(), "fsmonitor ran");

    std::fs::write(cwd.join(".gitattributes"), "file filter=own\n").unwrap();
    git(&["config", "filter.own.clean", &program]);
    // Changed content is what Git would filter.
    std::fs::write(cwd.join("file"), "two").unwrap();
    // Not read, and no mark Sheprd left for it stays.
    assert_eq!(uncommitted(&cwd), Some(false));
    assert!(!ran.exists(), "the filter ran");
}

#[cfg(unix)]
#[test]
fn a_submodules_own_config_runs_no_program() {
    let dir = tempfile::tempdir().unwrap();
    let ran = dir.path().join("ran");
    let git = |cwd: &Path, args: &[&str]| {
        let identity = ["-c", "user.name=f", "-c", "user.email=f@example.com"];
        let args = [&identity[..], &["-c", "commit.gpgsign=false"], args].concat();
        super::super::super::local::git(cwd, &args).unwrap()
    };
    let (outer, inner) = (dir.path().join("outer"), dir.path().join("outer/inner"));
    std::fs::create_dir_all(&inner).unwrap();
    for cwd in [&outer, &inner] {
        git(cwd, &["init", "-b", "main"]);
    }
    std::fs::write(inner.join("file"), "one").unwrap();
    std::fs::write(inner.join(".gitattributes"), "file filter=own\n").unwrap();
    git(&inner, &["add", "."]);
    git(&inner, &["commit", "-m", "inner"]);
    // Adding a repository inside another records it as a submodule.
    git(&outer, &["add", "inner"]);
    git(&outer, &["commit", "-m", "outer"]);
    let program = format!("touch '{}'; cat", ran.display());
    git(&inner, &["config", "filter.own.clean", &program]);
    std::fs::write(inner.join("file"), "two").unwrap();
    assert_eq!(uncommitted(&outer), Some(false));
    assert!(!ran.exists(), "the submodule's filter ran");
}

/// A partial clone fetches what it left out when a read needs it. One asked
/// for may; the unattended check must not.
#[cfg(unix)]
#[test]
fn only_a_read_someone_asked_for_downloads_missing_objects() {
    use super::super::super::local::{git, git_unattended};
    let dir = tempfile::tempdir().unwrap();
    let (origin, clone) = (dir.path().join("origin"), dir.path().join("clone"));
    std::fs::create_dir(&origin).unwrap();
    git(&origin, &["init", "-b", "main"]).unwrap();
    git(&origin, &["config", "uploadpack.allowFilter", "true"]).unwrap();
    git(
        &origin,
        &["config", "uploadpack.allowAnySHA1InWant", "true"],
    )
    .unwrap();
    std::fs::write(origin.join("file"), "one").unwrap();
    git(&origin, &["add", "."]).unwrap();
    let identity = ["-c", "user.name=f", "-c", "user.email=f@example.com"];
    let commit = ["-c", "commit.gpgsign=false", "commit", "-m", "one"];
    git(&origin, &[&identity[..], &commit].concat()).unwrap();
    let url = format!("file://{}", origin.display());
    let into = clone.display().to_string();
    let partial = ["clone", "--no-checkout", "--filter=blob:none", &url, &into];
    // Not through `git`, whose time limit a busy machine can exceed here.
    let cloned = sheprd_client::new_command("git")
        .current_dir(dir.path())
        .args(partial)
        .output()
        .unwrap();
    assert!(cloned.status.success(), "{cloned:?}");
    let read = ["cat-file", "-p", "HEAD:file"];
    assert!(git_unattended(&clone, &read).is_err());
    assert_eq!(git(&clone, &read).unwrap(), "one");
}

#[test]
fn uncommitted_marks_follow_the_checkout() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path();
    assert_eq!(uncommitted(cwd), None, "no repository");
    super::super::super::local::git(cwd, &["init", "-b", "main"]).unwrap();
    assert_eq!(uncommitted(cwd), Some(false));
    std::fs::write(cwd.join("new"), "x").unwrap();
    assert_eq!(uncommitted(cwd), Some(true));

    let place: Place = ("w1".into(), "/src/api".into(), "fix".into());
    let mut badges = PullRequests::default();
    record_uncommitted(&mut badges, &place, true);
    record_uncommitted(&mut badges, &place, true);
    assert_eq!(badges.uncommitted.len(), 1);
    record_uncommitted(&mut badges, &place, false);
    assert!(badges.uncommitted.is_empty());
}

#[test]
fn ssh_probes_keep_staged_work_and_unopened_commits_visible_while_the_window_is_idle() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path();
    let git = |args: &[&str]| {
        let opts = [
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=test@example.org",
            "-c",
            "commit.gpgsign=false",
        ];
        super::super::super::local::git(cwd, &[&opts[..], args].concat()).unwrap()
    };
    git(&["init", "-b", "feature"]);
    git(&["commit", "--allow-empty", "-m", "base"]);
    git(&[
        "remote",
        "add",
        "origin",
        "https://github.com/example/test.git",
    ]);
    git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    git(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/main",
    ]);
    std::fs::write(cwd.join("work"), "staged").unwrap();
    git(&["add", "work"]);

    let workspace = Workspace {
        id: "w1".into(),
        label: "feature".into(),
        cwd: cwd.to_str().unwrap().into(),
        branch: Some("feature".into()),
        worktree: None,
        session: None,
        chats: vec![],
        terminals: vec![],
    };
    let here = place(&workspace);
    let layout = crate::hub::Layout {
        boot: "boot".into(),
        workspaces: vec![workspace],
        ..Default::default()
    };
    let mut snapshot = PullRequests {
        boot_id: layout.boot.clone(),
        ..Default::default()
    };
    record(&mut snapshot, &here, &Ok(Ok(None)));
    let reader = reader(false);
    reader.published();
    assert!(!reader.leads(), "desktop owns PR lookups");
    assert!(reader.report(&snapshot, &layout).uncommitted.is_empty());
    let probe = || {
        let status = ssh::Status::read(cwd, &here.2, true).unwrap();
        let mut probes = reader.upkeep.ssh.lock().unwrap();
        let now = Instant::now();
        assert!(probes.looking(now));
        probes.record(
            &layout.boot,
            std::slice::from_ref(&here),
            here.clone(),
            status,
            now,
        );
        assert!(!probes.due(&here, now));
        assert!(!probes.looking(now + Duration::from_secs(180)));
    };
    assert!(ssh::Status::read(cwd, "different", true).is_none());
    probe();
    let staged = reader.report(&snapshot, &layout);
    assert_eq!(staged.uncommitted[0].cwd, here.1);
    assert!(staged.unopened.is_empty());
    // An expired PR lookup cannot hide the pencil or come back to life with it.
    let mut stale = snapshot.clone();
    stale.live = Some(false);
    reader
        .upkeep
        .ssh()
        .apply(&mut stale, &layout, Instant::now());
    assert_eq!(stale.uncommitted, staged.uncommitted);
    assert!(stale.absent.is_empty() && !stale.stands());
    let mut other = layout.clone();
    other.workspaces[0].branch = Some("other".into());
    assert!(reader.report(&snapshot, &other).uncommitted.is_empty());

    git(&["commit", "-m", "work"]);
    probe();
    let committed = reader.report(&snapshot, &layout);
    assert!(committed.uncommitted.is_empty());
    assert_eq!(committed.unopened[0].commits, 1);
    assert!(committed.valid());
    snapshot.absent.clear();
    assert!(
        reader.report(&snapshot, &layout).unopened.is_empty(),
        "unknown lookup"
    );
    record(
        &mut snapshot,
        &here,
        &Ok(Ok(Some(super::super::tests::pr()))),
    );
    let opened = reader.report(&snapshot, &layout);
    assert!(opened.unopened.is_empty());
    assert!(
        opened
            .entries
            .iter()
            .any(|entry| entry.workspace_id == here.0)
    );
}
