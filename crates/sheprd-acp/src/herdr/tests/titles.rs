//! A sent prompt titles the pane and names its tab through a fake Herdr
//! API that keeps one tab's label; the tab is its workspace's second, so
//! Herdr would name it `2`.

#![cfg(unix)]

use super::*;
use std::os::unix::net::UnixListener;

struct Fake {
    label: Arc<Mutex<String>>,
    workspace_label: Arc<Mutex<String>>,
    requests: crossbeam_channel::Receiver<Value>,
    _dir: tempfile::TempDir,
}

/// Starts a fake API whose pane `p_1` is alone in tab `t_1`, labelled
/// `label`, after tab `t_0` in workspace `w_1`.
fn fake(label: &str) -> (Fake, Reporter) {
    with_workspace(label, "herdr-gpui", false, 0)
}

/// As `fake`, with the first `failures` renames answered by an error.
fn failing(label: &str, failures: u32) -> (Fake, Reporter) {
    with_workspace(label, "herdr-gpui", false, failures)
}

/// Starts a fake API whose workspace `w_1` has `ws_label` and `linked`.
fn with_workspace(label: &str, ws_label: &str, linked: bool, failures: u32) -> (Fake, Reporter) {
    with_failures(label, ws_label, linked, failures, 0)
}

/// As [`with_workspace`], with separate transient failure counts for tab and
/// workspace renames.
fn with_failures(
    label: &str,
    ws_label: &str,
    linked: bool,
    tab_failures: u32,
    ws_failures: u32,
) -> (Fake, Reporter) {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("api.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let (sender, requests) = crossbeam_channel::unbounded::<Value>();
    let label = Arc::new(Mutex::new(label.to_owned()));
    let shared = Arc::clone(&label);
    let workspace_label = Arc::new(Mutex::new(ws_label.to_owned()));
    let shared_ws = Arc::clone(&workspace_label);
    let mut tab_failures = tab_failures;
    let mut ws_failures = ws_failures;
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut line = String::new();
            BufReader::new(stream.try_clone().unwrap())
                .read_line(&mut line)
                .unwrap();
            let request: Value = serde_json::from_str(&line).unwrap();
            let id = request["id"].clone();
            if request["method"] == "tab.rename" && tab_failures > 0 {
                tab_failures -= 1;
                sender.send(request).unwrap();
                writeln!(stream, "{}", json!({"id": id, "error": {"code": "busy"}})).unwrap();
                continue;
            }
            if request["method"] == "workspace.rename" && ws_failures > 0 {
                ws_failures -= 1;
                sender.send(request).unwrap();
                writeln!(stream, "{}", json!({"id": id, "error": {"code": "busy"}})).unwrap();
                continue;
            }
            let result = match request["method"].as_str().unwrap() {
                "pane.get" => json!({"type": "pane_info", "pane": {"tab_id": "t_1"}}),
                "tab.get" => json!({"type": "tab_info", "tab": {"tab_id": "t_1",
                    "workspace_id": "w_1", "label": *shared.lock().unwrap(), "pane_count": 1}}),
                "tab.list" => {
                    assert_eq!(request["params"]["workspace_id"], "w_1");
                    json!({"type": "tab_list", "tabs": [{"tab_id": "t_0"}, {"tab_id": "t_1"}]})
                }
                "tab.rename" => {
                    *shared.lock().unwrap() = request["params"]["label"].as_str().unwrap().into();
                    json!({"type": "tab_info"})
                }
                "workspace.get" => json!({"type": "workspace_info", "workspace": {
                    "workspace_id": "w_1",
                    "label": *shared_ws.lock().unwrap(),
                    "worktree": {"is_linked_worktree": linked}
                }}),
                "workspace.rename" => {
                    *shared_ws.lock().unwrap() =
                        request["params"]["label"].as_str().unwrap().into();
                    json!({"type": "workspace_info"})
                }
                _ => json!({"type": "ok"}),
            };
            sender.send(request).unwrap();
            writeln!(stream, "{}", json!({"id": id, "result": result})).unwrap();
        }
    });
    let reporter = Reporter::start(
        Target {
            pane: "p_1".to_owned(),
            socket,
        },
        "Claude".to_owned(),
        None,
    )
    .unwrap();
    reporter.handle().report(Standing::Idle);
    let fake = Fake {
        label,
        workspace_label,
        requests,
        _dir: dir,
    };
    fake.until("pane.report_metadata");
    (fake, reporter)
}

impl Fake {
    /// The requests up to and including the next `method`.
    fn until(&self, method: &str) -> Vec<Value> {
        let mut seen = Vec::new();
        loop {
            let request = self.requests.recv_timeout(Duration::from_secs(10)).unwrap();
            let found = request["method"] == method;
            seen.push(request);
            if found {
                return seen;
            }
        }
    }

    fn label(&self) -> String {
        self.label.lock().unwrap().clone()
    }

    fn workspace_label(&self) -> String {
        self.workspace_label.lock().unwrap().clone()
    }
}

#[test]
fn a_prompt_titles_the_pane_and_names_the_tab() {
    let (fake, reporter) = fake("Claude");
    reporter.handle().prompt("fix the\ntab title".to_owned());
    let seen = fake.until("tab.rename");
    let title = seen
        .iter()
        .find(|request| request["params"]["title"].is_string())
        .unwrap();
    assert_eq!(title["method"], "pane.report_metadata");
    assert_eq!(title["params"]["title"], "fix the tab title");
    assert_eq!(title["params"]["display_agent"], "Claude");
    assert_eq!(fake.label(), "fix the tab title");

    reporter.handle().prompt("now the phone".to_owned());
    fake.until("tab.rename");
    assert_eq!(fake.label(), "now the phone");
    reporter.close();
    assert_eq!(fake.label(), "Claude");
}

#[test]
fn a_label_the_user_gave_stays() {
    let (fake, reporter) = fake("Claude");
    reporter.handle().prompt("first".to_owned());
    fake.until("tab.rename");
    *fake.label.lock().unwrap() = "mine".to_owned();
    reporter.handle().prompt("second".to_owned());
    let seen = fake.until("tab.get");
    assert!(seen.iter().all(|request| request["method"] != "tab.rename"));
    reporter.close();
    assert_eq!(fake.label(), "mine");
    let rest: Vec<_> = fake.requests.try_iter().collect();
    assert!(rest.iter().all(|request| request["method"] != "tab.rename"));
    let cleared = rest
        .iter()
        .find(|request| request["params"]["clear_title"] == true);
    assert!(cleared.is_some());
}

#[test]
fn a_number_the_user_gave_stays() {
    let (fake, reporter) = fake("Claude");
    reporter.handle().prompt("first".to_owned());
    fake.until("tab.rename");
    *fake.label.lock().unwrap() = "4999".to_owned();
    reporter.handle().prompt("second".to_owned());
    fake.until("tab.list");
    reporter.close();
    assert_eq!(fake.label(), "4999");
    let rest: Vec<_> = fake.requests.try_iter().collect();
    assert!(rest.iter().all(|request| request["method"] != "tab.rename"));
}

#[test]
fn herdrs_number_for_the_tab_is_replaced() {
    let (fake, reporter) = fake("2");
    reporter.handle().prompt("fix it".to_owned());
    fake.until("tab.rename");
    assert_eq!(fake.label(), "fix it");
    reporter.close();
}

#[test]
fn a_failed_rename_is_tried_again() {
    let (fake, reporter) = failing("Claude", 1);
    reporter.handle().prompt("fix it".to_owned());
    fake.until("tab.rename");
    assert_eq!(fake.label(), "Claude");
    fake.until("tab.rename");
    assert_eq!(fake.label(), "fix it");
    reporter.close();
}

#[test]
fn switching_agents_renames_the_pane_and_the_tab_named_after_the_old_one() {
    let (fake, reporter) = fake("Claude");
    reporter.handle().rename("Codex".to_owned());
    fake.until("tab.rename");
    assert_eq!(fake.label(), "Codex");
    let announced = fake.until("pane.report_metadata");
    assert_eq!(
        announced.last().unwrap()["params"]["display_agent"],
        "Codex"
    );
    reporter.handle().prompt("fix it".to_owned());
    fake.until("tab.rename");
    assert_eq!(fake.label(), "fix it");
}

#[test]
fn switching_agents_after_a_prompt_keeps_the_prompt_title() {
    let (fake, reporter) = fake("Claude");
    reporter.handle().prompt("fix it".to_owned());
    fake.until("tab.rename");
    assert_eq!(fake.label(), "fix it");
    reporter.handle().rename("Codex".to_owned());
    let seen = fake.until("pane.report_metadata");
    assert!(seen.iter().all(|request| request["method"] != "tab.rename"));
    assert_eq!(seen.last().unwrap()["params"]["display_agent"], "Codex");
    assert_eq!(fake.label(), "fix it");
    reporter.handle().prompt("now test".to_owned());
    fake.until("tab.rename");
    assert_eq!(fake.label(), "now test");
    reporter.close();
    assert_eq!(fake.label(), "Codex");
}

#[test]
fn switching_agents_leaves_a_label_the_user_gave() {
    let (fake, reporter) = fake("mine");
    reporter.handle().rename("Codex".to_owned());
    let seen = fake.until("pane.report_metadata");
    assert!(seen.iter().all(|request| request["method"] != "tab.rename"));
    assert_eq!(seen.last().unwrap()["params"]["display_agent"], "Codex");
    assert_eq!(fake.label(), "mine");
}

#[test]
fn a_rename_that_failed_on_a_switch_is_tried_again() {
    let (fake, reporter) = failing("Claude", 1);
    reporter.handle().rename("Codex".to_owned());
    fake.until("tab.rename");
    assert_eq!(fake.label(), "Claude", "the first rename failed");
    fake.until("tab.rename");
    assert_eq!(fake.label(), "Codex");
    // A later prompt still names the tab without the agent prefix.
    reporter.handle().prompt("fix it".to_owned());
    fake.until("tab.rename");
    assert_eq!(fake.label(), "fix it");
}

#[test]
fn a_generated_worktree_workspace_is_renamed_once_on_first_prompt() {
    let (fake, reporter) = with_workspace("Claude", "worktree-green-meadow-54ab", true, 0);
    reporter.handle().prompt("fix the\ntab title".to_owned());
    fake.until("workspace.rename");
    assert_eq!(fake.label(), "fix the tab title");
    assert_eq!(fake.workspace_label(), "fix the tab title");

    // A later prompt updates the tab, but keeps the workspace's first-prompt name.
    reporter.handle().prompt("now the phone".to_owned());
    fake.until("tab.rename");
    assert_eq!(fake.label(), "now the phone");
    assert_eq!(fake.workspace_label(), "fix the tab title");

    // Closing resets the tab label, never the workspace label.
    reporter.close();
    assert_eq!(fake.label(), "Claude");
    assert_eq!(fake.workspace_label(), "fix the tab title");
}

#[test]
fn files_never_name_a_generated_worktree_workspace() {
    let (fake, reporter) = with_workspace("Claude", "worktree-green-meadow-54ab", true, 0);
    // Files alone name nothing: the next prompt does.
    reporter
        .handle()
        .prompt("[shot.png]\n\u{1f4ce} shot.png".to_owned());
    reporter
        .handle()
        .prompt("fix [shot.png] the tab\n\u{1f4ce} shot.png".to_owned());
    fake.until("workspace.rename");
    assert_eq!(fake.label(), "fix the tab");
    assert_eq!(fake.workspace_label(), "fix the tab");
}

#[test]
fn a_main_checkout_or_user_named_workspace_is_not_renamed() {
    // Even if a main checkout looks like a generated name, `is_linked_worktree: false` protects it.
    let (fake, reporter) = with_workspace("Claude", "green-meadow-54ab", false, 0);
    reporter.handle().prompt("fix it".to_owned());
    fake.until("workspace.get");
    reporter.close();
    assert_eq!(fake.workspace_label(), "green-meadow-54ab");

    // A user-named linked worktree is also left alone.
    let (fake, reporter) = with_workspace("Claude", "my feature", true, 0);
    reporter.handle().prompt("fix it".to_owned());
    fake.until("workspace.get");
    reporter.close();
    assert_eq!(fake.workspace_label(), "my feature");
}

#[test]
fn a_failed_workspace_rename_retries_the_first_prompt_after_a_second_arrives() {
    let (fake, reporter) = with_failures("Claude", "worktree-green-meadow-54ab", true, 0, 1);
    reporter.handle().prompt("first prompt".to_owned());
    fake.until("workspace.rename");
    assert_eq!(
        fake.workspace_label(),
        "worktree-green-meadow-54ab",
        "first workspace rename failed transiently"
    );

    // A second prompt arrives before the retry fires: the tab takes the second
    // prompt, while the workspace retry preserves the first prompt.
    reporter.handle().prompt("second prompt".to_owned());
    fake.until("workspace.rename");
    assert_eq!(fake.label(), "second prompt");
    assert_eq!(fake.workspace_label(), "first prompt");
    reporter.close();
}
