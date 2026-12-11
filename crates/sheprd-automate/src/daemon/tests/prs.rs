//! `sheprd.on_pr`: a pull request that comes back failed fires once.
use super::{schedule::daemon, *};
use std::path::Path;

type Finished = mpsc::Receiver<(String, i64, Result<Ended>)>;

/// A repository on GitHub whose fake `gh` answers with what [`Host::prs`]
/// last set, and an approved `on_pr` script.
struct Host {
    fixture: Fixture,
    repo: PathBuf,
    path: String,
}

impl Host {
    fn new(body: &str) -> Self {
        let fixture = Fixture::new();
        let repo = fixture.repo();
        crate::testing::git(
            &repo,
            &["remote", "add", "origin", "https://github.com/org/app.git"],
        );
        let script = fixture.script(&repo, "ci", body);
        let store = fixture.store();
        store.add_repo(&repo.to_string_lossy(), 1).unwrap();
        let path = script.to_string_lossy().into_owned();
        let hash = Source::read(&script).unwrap().hash;
        store.approve(&path, &hash, "test", 1).unwrap();
        let root = fixture.root();
        crate::testing::write_executable(
            &root.join("fake-gh"),
            &format!(
                "#!/bin/sh\nfor arg in \"$@\"; do\n  case \"$arg\" in\n    number=*) exec cat \"{root}/pr-${{arg#number=}}.json\" ;;\n  esac\ndone\nexec cat '{root}/prs.json'\n",
                root = root.display()
            ),
        );
        Self {
            fixture,
            repo,
            path,
        }
    }

    fn daemon(&self) -> (Daemon<'_>, Finished) {
        let (mut daemon, finished) = daemon(&self.fixture);
        daemon.settings.gh = Some(self.fixture.root().join("fake-gh"));
        daemon.refresh(1).unwrap();
        (daemon, finished)
    }

    /// GitHub's open pull requests: number, head commit, CI state.
    fn prs(&self, prs: &[(u64, &str, &str)]) {
        self.prs_from(prs, false);
    }

    fn prs_from(&self, prs: &[(u64, &str, &str)], fork: bool) {
        let root = self.fixture.root();
        let nodes = prs
            .iter()
            .map(|(number, sha, state)| {
                let check = match *state {
                    "FAILURE" => r#""status":"COMPLETED","conclusion":"FAILURE""#,
                    "PENDING" => r#""status":"IN_PROGRESS","conclusion":null"#,
                    _ => r#""status":"COMPLETED","conclusion":"SUCCESS""#,
                };
                let node = format!(
                    r#"{{"state":"OPEN","number":{number},"title":"PR {number}","url":"https://github.com/org/app/pull/{number}","headRefName":"feat/{number}","headRefOid":"{sha}","isCrossRepository":{fork},"headRepositoryOwner":{{"login":"org"}},"baseRepository":{{"owner":{{"login":"org"}}}},"commits":{{"nodes":[{{"commit":{{"statusCheckRollup":{{"state":"{state}","contexts":{{"nodes":[{{"__typename":"CheckRun","name":"lint",{check}}}]}}}}}}}}]}}}}"#
                );
                write(
                    &root.join(format!("pr-{number}.json")),
                    &format!(r#"{{"data":{{"repository":{{"pullRequest":{node}}}}}}}"#),
                );
                node
            })
            .collect::<Vec<_>>()
            .join(",");
        write(
            &root.join("prs.json"),
            &format!(
                r#"{{"data":{{"repository":{{"pullRequests":{{"pageInfo":{{"hasNextPage":false,"endCursor":null}},"nodes":[{nodes}]}}}}}}}}"#
            ),
        );
    }
}

fn write(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
}

/// Asks GitHub at `now` and takes its answer.
fn poll(daemon: &mut Daemon<'_>, now: i64) {
    daemon.watch_prs(false, now);
    let answered = wait_for(Duration::from_secs(20), || {
        daemon.watch_prs(false, now);
        !daemon.pr_polls.is_asking()
    });
    assert!(answered, "GitHub never answered");
}

/// Waits for the run going on and settles it.
fn settle(daemon: &mut Daemon<'_>, finished: &Finished) {
    let (path, run, ended) = finished.recv_timeout(Duration::from_secs(20)).unwrap();
    daemon.live.remove(&path);
    daemon.finish(&path, run, ended).unwrap();
}

const NOTIFY: &str = "sheprd.on_pr({ prs = \"all\" }, function(fire)\n  notify(\"#{pr_number} failed: {failed_checks}\")\nend)\n";

#[test]
fn on_pr_fires_once_when_a_pull_request_comes_back_failed() {
    let host = Host::new(NOTIFY);
    let (mut daemon, finished) = host.daemon();
    // #1 failed before the trigger was turned on.
    host.prs(&[(1, "aaa1", "FAILURE"), (2, "bbb1", "PENDING")]);
    poll(&mut daemon, 1_000);
    poll(&mut daemon, 1_060);
    assert!(daemon.live.is_empty(), "fired on an old failure");

    host.prs(&[(1, "aaa1", "FAILURE"), (2, "bbb1", "FAILURE")]);
    poll(&mut daemon, 1_120);
    assert!(daemon.live.contains_key(&host.path), "did not fire");
    settle(&mut daemon, &finished);
    let calls = host.fixture.calls();
    assert!(calls.contains("#2 failed: lint"), "{calls}");
    assert!(!calls.contains("#1 failed"), "{calls}");
    assert_eq!(
        daemon.store.runs(Some(&host.path), 1).unwrap()[0].reason,
        Reason::PullRequest
    );

    // Once per commit, also after a restart; a new commit fires again.
    poll(&mut daemon, 1_180);
    assert!(daemon.live.is_empty(), "fired twice on one commit");
    drop(daemon);
    let (mut daemon, finished) = host.daemon();
    poll(&mut daemon, 1_240);
    assert!(daemon.live.is_empty(), "fired again after a restart");
    host.prs(&[(1, "aaa2", "FAILURE")]);
    poll(&mut daemon, 1_300);
    assert!(daemon.live.contains_key(&host.path), "missed a new commit");
    settle(&mut daemon, &finished);
}

#[test]
fn on_pr_never_fires_for_the_time_a_script_was_paused() {
    let host = Host::new(NOTIFY);
    let (mut daemon, _finished) = host.daemon();
    host.prs(&[(2, "bbb1", "PENDING")]);
    poll(&mut daemon, 1_000);
    daemon.watch_prs(true, 1_060);
    host.prs(&[(2, "bbb1", "FAILURE")]);
    poll(&mut daemon, 1_120);
    poll(&mut daemon, 1_180);
    assert!(daemon.live.is_empty(), "fired on a failure while paused");
}

#[test]
fn on_pr_never_fires_for_a_fork() {
    let host = Host::new(NOTIFY);
    let (mut daemon, _finished) = host.daemon();
    host.prs(&[]);
    poll(&mut daemon, 1_000);
    host.prs_from(&[(3, "ccc1", "FAILURE")], true);
    poll(&mut daemon, 1_060);
    assert!(daemon.live.is_empty(), "fired for a fork");
}

#[test]
fn on_pr_waits_for_an_opened_agent_and_prompts_it() {
    let host = Host::new(
        "sheprd.on_pr(function(fire)\n  prompt_agent { target = fire.pr.agent, prompt = \"fix {failed_checks}\", idle_only = false }\nend)\n",
    );
    let (mut daemon, finished) = host.daemon();
    host.prs(&[]);
    poll(&mut daemon, 1_000);
    host.prs(&[(2, "bbb1", "FAILURE")]);
    poll(&mut daemon, 1_060);
    assert!(daemon.live.is_empty(), "fired with no agent opened");

    let panes = format!("{}.panes", host.fixture.calls.display());
    write(
        Path::new(&panes),
        &format!(
            r#"{{"id":"1","result":{{"panes":[{{"pane_id":"p2","cwd":"{}","branch":"feat/2","agent":"claude","agent_status":"working"}}]}}}}"#,
            host.repo.display()
        ),
    );
    poll(&mut daemon, 1_120);
    assert!(daemon.live.contains_key(&host.path), "did not fire");
    settle(&mut daemon, &finished);
    let run = daemon.store.runs(Some(&host.path), 1).unwrap().remove(0);
    let calls = host.fixture.calls();
    assert_eq!(run.state, RunState::Completed, "{:?} {calls}", run.detail);
    assert!(calls.contains("agent prompt p2 fix lint"), "{calls}");
}

#[test]
fn a_failing_repository_is_asked_less_and_less_often() {
    let host = Host::new(NOTIFY);
    let (mut daemon, _finished) = host.daemon();
    write(&host.fixture.root().join("prs.json"), "not JSON");
    poll(&mut daemon, 1_000);
    poll(&mut daemon, 1_060);
    daemon.watch_prs(false, 1_120);
    assert!(!daemon.pr_polls.is_asking(), "asked within the backoff");
    daemon.watch_prs(false, 1_180);
    assert!(daemon.pr_polls.is_asking(), "never asked again");
}

#[test]
fn started_by_hand_it_goes_through_the_pull_requests_that_failed() {
    let host = Host::new(NOTIFY);
    let (mut daemon, finished) = host.daemon();
    host.prs(&[(1, "aaa1", "FAILURE"), (2, "bbb1", "SUCCESS")]);
    let path = host.path.clone();
    daemon.start(&path, 0, Reason::Manual, None, None);
    settle(&mut daemon, &finished);
    let calls = host.fixture.calls();
    assert!(calls.contains("#1 failed: lint"), "{calls}");
    assert!(!calls.contains("#2 failed"), "{calls}");

    host.prs(&[]);
    daemon.start(&path, 0, Reason::Manual, None, None);
    settle(&mut daemon, &finished);
    assert_eq!(
        daemon.store.runs(Some(&path), 1).unwrap()[0]
            .detail
            .as_deref(),
        Some("no watched pull request is in the state ci_failed now")
    );
}
