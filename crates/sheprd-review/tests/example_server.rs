//! Runs the review service skill's example server and holds it to the
//! conformance checker, so the skill's example keeps passing
//! `sheprd review-service check`. Skips when `python3` is not on `PATH`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use secrecy::SecretString;
use sheprd_review::{
    PullRequestTarget,
    check::{self, CheckOptions, Outcome, Report},
};
use std::{
    io::{BufRead, BufReader},
    path::PathBuf,
    process::{Child, Stdio},
};

const API_KEY: &str = "example-server-test-key";

/// The example server, killed when dropped.
struct Server {
    child: Child,
    url: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn python() -> Option<&'static str> {
    sheprd_client::new_command("python3")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()
        .filter(|status| status.success())
        .map(|_| "python3")
}

fn start(python: &str) -> Server {
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../skills/sheprd-review-services/examples/minimal_server.py");
    let mut child = sheprd_client::new_command(python)
        .arg("-I")
        .arg(&script)
        .args(["--port", "0", "--api-key", API_KEY])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("start the example server");
    let stdout = child.stdout.take().expect("piped stdout");
    let mut server = Server {
        child,
        url: String::new(),
    };
    let mut line = String::new();
    BufReader::new(stdout).read_line(&mut line).unwrap();
    server.url = line
        .trim()
        .strip_prefix("LISTENING ")
        .unwrap_or_else(|| panic!("expected a LISTENING line, got {line:?}"))
        .to_owned();
    server
}

fn render(report: &Report) -> String {
    report
        .lines
        .iter()
        .map(|line| format!("[{}] {}: {:?}", line.tier, line.name, line.outcome))
        .collect::<Vec<_>>()
        .join("\n")
}

fn assert_full_pass(report: &Report, tiers: &[&str]) {
    let shown = render(report);
    println!("{shown}\n");
    assert!(report.passed(), "check failed:\n{shown}");
    for tier in tiers {
        assert!(
            report.lines.iter().any(|line| line.tier == *tier),
            "no {tier} line:\n{shown}"
        );
        assert!(
            !report
                .lines
                .iter()
                .any(|line| line.tier == *tier && matches!(line.outcome, Outcome::Skip(_))),
            "{tier} was skipped:\n{shown}"
        );
    }
}

fn pull_request() -> PullRequestTarget {
    PullRequestTarget::from_url("https://github.com/acme/app/pull/7", Some("main")).unwrap()
}

#[test]
fn the_example_server_passes_every_check() {
    let Some(python) = python() else {
        eprintln!("skipping: python3 is not on PATH");
        return;
    };
    let server = start(python);

    let with_key = check::run(&CheckOptions {
        api_url: server.url.clone(),
        token: Some(SecretString::from(API_KEY.to_owned())),
        pull_request: Some(pull_request()),
        trigger: true,
        tenant: None,
    });
    assert_full_pass(
        &with_key,
        &["0 account", "1 findings", "2 reviews", "3 security"],
    );

    let with_oauth = check::run(&CheckOptions {
        api_url: server.url.clone(),
        token: None,
        pull_request: Some(pull_request()),
        trigger: true,
        tenant: None,
    });
    assert_full_pass(
        &with_oauth,
        &[
            "oauth",
            "0 account",
            "1 findings",
            "2 reviews",
            "3 security",
        ],
    );
    for name in ["discovery", "PKCE", "sign-in"] {
        assert!(
            with_oauth
                .lines
                .iter()
                .any(|line| line.tier == "oauth" && line.name == name),
            "no oauth {name} line:\n{}",
            render(&with_oauth)
        );
    }
}
