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
                "#!/bin/sh\nfile=prs\nfor arg in \"$@\"; do\n  case \"$arg\" in\n    number=*) file=\"pr-${{arg#number=}}\" ;;\n    after=*) file=\"checks-${{file#pr-}}\" ;;\n  esac\ndone\nexec cat \"{root}/$file.json\"\n",
                root = root.display()
            ),
        );
        Self {
            fixture,
            repo,
            path,
        }
    }

    /// Opens a busy agent on the branch of each of `prs`, in `checkout`.
    fn agents(&self, checkout: &Path, prs: &[u64]) {
        let panes = prs
            .iter()
            .map(|number| {
                format!(
                    r#"{{"pane_id":"p{number}","cwd":"{}","branch":"feat/{number}","agent":"claude","agent_status":"working"}}"#,
                    checkout.display()
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        write(
            Path::new(&format!("{}.panes", self.fixture.calls.display())),
            &format!(r#"{{"id":"1","result":{{"panes":[{panes}]}}}}"#),
        );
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

const PROMPT: &str = "sheprd.on_pr(function(fire)\n  prompt_agent { target = fire.pr.agent, prompt = \"fix {failed_checks}\", idle_only = false }\nend)\n";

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
fn a_pause_between_two_polls_still_counts() {
    let host = Host::new(NOTIFY);
    let (mut daemon, _finished) = host.daemon();
    host.prs(&[(2, "bbb1", "PENDING")]);
    poll(&mut daemon, 1_000);
    // Paused and resumed before the next poll is due.
    daemon.watch_prs(true, 1_010);
    host.prs(&[(2, "bbb1", "FAILURE")]);
    daemon.watch_prs(false, 1_020);
    poll(&mut daemon, 1_060);
    poll(&mut daemon, 1_120);
    assert!(daemon.live.is_empty(), "fired on a failure while paused");
}

#[test]
fn an_answer_asked_before_a_pause_is_not_taken_after_it() {
    let host = Host::new(NOTIFY);
    let (mut daemon, _finished) = host.daemon();
    host.prs(&[(2, "bbb1", "PENDING")]);
    daemon.watch_prs(false, 1_000);
    daemon.watch_prs(true, 1_002);
    poll(&mut daemon, 1_004);
    host.prs(&[(2, "bbb1", "FAILURE")]);
    poll(&mut daemon, 1_060);
    poll(&mut daemon, 1_120);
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
    let host = Host::new(PROMPT);
    let (mut daemon, finished) = host.daemon();
    host.prs(&[]);
    poll(&mut daemon, 1_000);
    host.prs(&[(2, "bbb1", "FAILURE")]);
    poll(&mut daemon, 1_060);
    assert!(daemon.live.is_empty(), "fired with no agent opened");

    host.agents(&host.repo, &[2]);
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

#[test]
fn pull_requests_past_the_hosts_agents_wait_for_room() {
    let host = Host::new(PROMPT);
    let (mut daemon, finished) = host.daemon();
    daemon.settings.caps.max_agents = 1;
    host.prs(&[]);
    poll(&mut daemon, 1_000);
    host.agents(&host.repo, &[1, 2]);
    host.prs(&[(1, "aaa1", "FAILURE"), (2, "bbb1", "FAILURE")]);
    poll(&mut daemon, 1_060);
    settle(&mut daemon, &finished);
    assert!(host.fixture.calls().contains("agent prompt p1 "));
    // The agent of #1 still takes the host's only slot.
    poll(&mut daemon, 1_120);
    assert!(daemon.live.is_empty(), "started with no room");
    for mut agent in daemon.store.agents(true).unwrap() {
        agent.done_at = Some(1_130);
        assert!(daemon.store.update_agent(&agent).unwrap());
    }
    poll(&mut daemon, 1_180);
    settle(&mut daemon, &finished);
    let calls = host.fixture.calls();
    assert!(calls.contains("agent prompt p2 "), "{calls}");
    assert_eq!(calls.matches("agent prompt p1 ").count(), 1, "{calls}");
}

#[test]
fn a_cap_reached_during_a_run_puts_the_rest_back() {
    let host = Host::new(PROMPT);
    let (mut daemon, finished) = host.daemon();
    host.prs(&[]);
    poll(&mut daemon, 1_000);
    host.agents(&host.repo, &[1, 2]);
    host.prs(&[(1, "aaa1", "FAILURE"), (2, "bbb1", "FAILURE")]);
    // Other runs hold two of the host's three slots, unseen by the count of
    // agents when the run is sized.
    let held = daemon.slots.hold_for_test(2);
    poll(&mut daemon, 1_060);
    settle(&mut daemon, &finished);
    drop(held);
    let run = daemon.store.runs(Some(&host.path), 1).unwrap().remove(0);
    assert_eq!(run.state, RunState::Completed, "{:?}", run.detail);
    assert!(!host.fixture.calls().contains("agent prompt p2 "));

    poll(&mut daemon, 1_120);
    settle(&mut daemon, &finished);
    let calls = host.fixture.calls();
    assert!(calls.contains("agent prompt p2 "), "{calls}");
    assert_eq!(calls.matches("agent prompt p1 ").count(), 1, "{calls}");
}

#[test]
fn a_run_that_cannot_read_its_pull_request_puts_it_back() {
    let host = Host::new(NOTIFY);
    let (mut daemon, finished) = host.daemon();
    host.prs(&[]);
    poll(&mut daemon, 1_000);
    host.prs(&[(2, "bbb1", "FAILURE")]);
    let one = host.fixture.root().join("pr-2.json");
    let answer = std::fs::read_to_string(&one).unwrap();
    write(&one, "not JSON");
    poll(&mut daemon, 1_060);
    settle(&mut daemon, &finished);
    write(&one, &answer);
    poll(&mut daemon, 1_120);
    settle(&mut daemon, &finished);
    let calls = host.fixture.calls();
    assert!(calls.contains("#2 failed: lint"), "{calls}");
}

#[test]
fn a_second_clone_keeps_its_own_agents() {
    let host = Host::new(PROMPT);
    let root = host.fixture.root();
    let clone = root.join("second");
    crate::testing::git(
        &root,
        &[
            "clone",
            "-q",
            host.repo.to_str().unwrap(),
            clone.to_str().unwrap(),
        ],
    );
    crate::testing::git(
        &clone,
        &[
            "remote",
            "set-url",
            "origin",
            "https://github.com/org/app.git",
        ],
    );
    std::fs::create_dir_all(clone.join(".herdr/automations")).unwrap();
    let script = host.fixture.script(&clone, "ci", PROMPT);
    let second = script.to_string_lossy().into_owned();
    let store = host.fixture.store();
    store.add_repo(&clone.to_string_lossy(), 1).unwrap();
    let hash = Source::read(&script).unwrap().hash;
    store.approve(&second, &hash, "test", 1).unwrap();
    let (mut daemon, finished) = host.daemon();
    host.prs(&[]);
    poll(&mut daemon, 1_000);
    host.agents(&clone, &[2]);
    host.prs(&[(2, "bbb1", "FAILURE")]);
    poll(&mut daemon, 1_060);
    assert!(daemon.live.contains_key(&second), "missed its own agent");
    assert!(!daemon.live.contains_key(&host.path), "took the other's");
    settle(&mut daemon, &finished);
    assert!(host.fixture.calls().contains("agent prompt p2 "));
}

#[test]
fn every_page_of_checks_is_read_before_ci_counts_as_failed() {
    let host = Host::new(NOTIFY);
    let root = host.fixture.root();
    let (mut daemon, finished) = host.daemon();
    host.prs(&[]);
    poll(&mut daemon, 1_000);
    host.prs(&[(2, "bbb1", "FAILURE")]);
    for file in ["prs.json", "pr-2.json"] {
        let path = root.join(file);
        let text = std::fs::read_to_string(&path).unwrap().replace(
            r#""contexts":{"#,
            r#""contexts":{"pageInfo":{"hasNextPage":true,"endCursor":"next"},"#,
        );
        write(&path, &text);
    }
    let further = |check: &str| {
        write(
            &root.join("checks-2.json"),
            &format!(
                r#"{{"data":{{"repository":{{"pullRequest":{{"headRefOid":"bbb1","commits":{{"nodes":[{{"commit":{{"statusCheckRollup":{{"state":"FAILURE","contexts":{{"pageInfo":{{"hasNextPage":false,"endCursor":null}},"nodes":[{{"__typename":"CheckRun","name":"docs",{check}}}]}}}}}}}}]}}}}}}}}}}"#
            ),
        );
    };
    further(r#""status":"IN_PROGRESS","conclusion":null"#);
    poll(&mut daemon, 1_060);
    assert!(daemon.live.is_empty(), "fired with a check still running");
    further(r#""status":"COMPLETED","conclusion":"FAILURE""#);
    poll(&mut daemon, 1_120);
    settle(&mut daemon, &finished);
    let calls = host.fixture.calls();
    assert!(calls.contains("#2 failed: lint, docs"), "{calls}");
}

#[test]
fn a_run_that_never_starts_keeps_its_pull_request_for_later() {
    let host = Host::new(NOTIFY);
    let (mut daemon, finished) = host.daemon();
    host.prs(&[]);
    poll(&mut daemon, 1_000);
    host.prs(&[(2, "bbb1", "FAILURE")]);
    // Edited since the last scan: the approval no longer fits when it starts.
    let script = daemon.loaded.get_mut(&host.path).unwrap();
    let approved = std::mem::replace(&mut script.source, Source::new("ci", "-- edited"));
    poll(&mut daemon, 1_060);
    assert!(daemon.live.is_empty(), "ran an unapproved script");
    daemon.loaded.get_mut(&host.path).unwrap().source = approved;
    poll(&mut daemon, 1_120);
    assert!(daemon.live.contains_key(&host.path), "lost the failure");
    settle(&mut daemon, &finished);
}

#[test]
fn a_nudge_asks_before_the_minute_is_over_but_never_while_backing_off() {
    use sheprd_chat_protocol::nudge::{Kind, Nudge, Target};
    let host = Host::new(NOTIFY);
    let (mut daemon, _finished) = host.daemon();
    host.prs(&[(1, "aaa1", "PENDING")]);
    let nudge = |repo: &str, kind| Nudge::new(repo, kind, Target::Pull(1)).unwrap();
    poll(&mut daemon, 1_000);
    let asks = |daemon: &mut Daemon<'_>, now| {
        daemon.watch_prs(false, now);
        daemon.pr_polls.is_asking()
    };
    // A comment, another repository, or one just asked about: not yet.
    daemon.pr_polls.nudge(&[nudge("org/app", Kind::Comment)]);
    assert!(!asks(&mut daemon, 1_020));
    daemon.pr_polls.nudge(&[nudge("org/other", Kind::Checks)]);
    assert!(!asks(&mut daemon, 1_020));
    daemon.pr_polls.nudge(&[nudge("org/app", Kind::Checks)]);
    assert!(!asks(&mut daemon, 1_014));
    host.prs(&[(1, "aaa1", "FAILURE")]);
    poll(&mut daemon, 1_015);
    assert!(
        daemon.live.contains_key(&host.path),
        "the nudge woke nothing"
    );

    // GitHub refuses: the wait after an error stands.
    std::fs::write(host.fixture.root().join("prs.json"), "nonsense").unwrap();
    poll(&mut daemon, 1_060);
    daemon.pr_polls.nudge(&[nudge("org/app", Kind::Checks)]);
    assert!(!asks(&mut daemon, 1_080));
}
