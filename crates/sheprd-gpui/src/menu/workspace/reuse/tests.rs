#![allow(clippy::unwrap_used)]

use super::*;

#[test]
fn fork_pulls_use_the_remote_pr_ref_and_issues_use_the_upstream() {
    let mut item = crate::repo_items::Item {
        kind: crate::repo_items::Kind::PullRequest,
        number: 1250,
        title: "title".into(),
        url: String::new(),
        author: String::new(),
        head: Some("feature".into()),
        fork_owner: Some("contributor".into()),
        remote: crate::pull_request::Remote::Origin,
        draft: false,
    };
    assert_eq!(
        pull_remote(Some(&Pending::Item(item.clone()))),
        Some(("origin".into(), "refs/pull/1250/head".into()))
    );
    item.fork_owner = None;
    assert_eq!(
        pull_remote(Some(&Pending::Item(item.clone()))),
        Some(("origin".into(), "refs/heads/feature".into()))
    );
    item.head = None;
    assert_eq!(pull_remote(Some(&Pending::Item(item))), None);
}
