//! The demo transport is installed once per process, so exercise it in
//! its own test binary, isolated from live GitHub and the other app tests.
#![allow(clippy::unwrap_used)]

#[path = "../src/demo/seed/github.rs"]
mod github;

use sheprd_demo::{Journal, github::DemoGitHub};
use sheprd_github::{
    ServerToken,
    pr_actions::Target,
    pull_request::{MergeState, by_number},
};
use std::sync::Arc;

#[test]
fn demo_draft_round_trip_preserves_merge_status() {
    let demo = DemoGitHub::new("demo-studio", Journal::default(), false);
    sheprd_github::install_transport(Arc::new(github::GitHubAdapter(demo)));
    let token = ServerToken::github(Arc::new("demo".into()));
    for (repo, expected) in [
        ("acme-api", MergeState::Clean),
        ("infra", MergeState::Unstable),
    ] {
        let read = || {
            by_number("acme", repo, 142, &token, || false, &mut None)
                .unwrap()
                .unwrap()
        };
        let target = Target::try_from(&read()).unwrap();
        for draft in [true, false] {
            assert_eq!(target.set_draft(draft, &token).unwrap(), expected);
            let pr = read();
            assert_eq!(pr.is_draft, draft);
            assert_eq!(pr.head_ref_oid, target.head());
            assert_eq!(pr.merge_state_status, expected);
        }
    }
}
