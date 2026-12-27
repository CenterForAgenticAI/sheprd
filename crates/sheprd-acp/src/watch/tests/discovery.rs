//! Finding Greptile's comments however long the discussion is, and keeping
//! track of them once found.

use std::{
    cell::RefCell,
    io::{ErrorKind, Write},
    process::Stdio,
};

use serde_json::{Value, json};

use super::{
    super::github::{filter, gather},
    pull,
};

fn greptile(id: &str) -> Value {
    json!({"id": id, "lastEditedAt": null, "body": "Confidence Score: 3/5",
           "author": {"__typename": "Bot", "login": "greptile-apps"}})
}

/// A page of comments, with more before `cursor`.
fn page(cursor: Option<&str>, nodes: Value, known: Value) -> Value {
    json!({"data": {"known": known, "repository": {"pullRequest": {
        "state": "OPEN",
        "comments": {
            "totalCount": 300, "nodes": nodes,
            "pageInfo": {"hasPreviousPage": cursor.is_some(), "startCursor": cursor}},
    }}}})
}

fn ids(snapshot: &super::Snapshot) -> Vec<&str> {
    let summaries = snapshot.summaries.iter();
    summaries.map(|summary| summary.id.as_str()).collect()
}

#[test]
fn the_first_look_goes_through_older_comments() {
    let asked = RefCell::new(Vec::new());
    let snapshot = gather(&pull(1), None, &|query, variables| {
        assert!(query.contains("lastEditedAt body"), "its score is read");
        let before = variables.iter().find(|(name, _)| *name == "before");
        let before = before.map(|(_, cursor)| cursor.clone());
        asked.borrow_mut().push(before.clone());
        Ok(match before.as_deref() {
            None => page(Some("c1"), json!([]), json!([])),
            Some("c1") => page(Some("c2"), json!([greptile("middle")]), Value::Null),
            Some(_) => page(None, json!([greptile("early")]), Value::Null),
        })
    })
    .unwrap();
    assert_eq!(ids(&snapshot), ["middle", "early"]);
    assert!(snapshot.summaries.iter().all(|one| one.score == Some(3)));
    let cursors = [None, Some("c1".to_owned()), Some("c2".to_owned())];
    assert_eq!(asked.into_inner(), cursors);
}

#[test]
fn later_looks_ask_for_known_comments_by_id_alone() {
    let known = ["middle".to_owned()];
    let asked = RefCell::new(0);
    let snapshot = gather(&pull(1), Some(&known), &|_, variables| {
        *asked.borrow_mut() += 1;
        assert_eq!(variables, [("known[]", "middle".to_owned())]);
        let latest = json!([greptile("new")]);
        Ok(page(Some("c1"), latest, json!([greptile("middle")])))
    })
    .unwrap();
    assert_eq!(ids(&snapshot), ["middle", "new"]);
    assert_eq!(snapshot.summaries[0].score, Some(3));
    assert_eq!(asked.into_inner(), 1);
}

#[test]
fn a_deleted_comment_does_not_end_the_looks() {
    let known = ["deleted".to_owned(), "middle".to_owned()];
    let snapshot = gather(&pull(1), Some(&known), &|_, variables| {
        if variables.iter().any(|(name, _)| *name == "known[]") {
            let error = "gh: Could not resolve to a node with the global id of 'deleted'.";
            return Err(error.to_owned());
        }
        let older = variables.iter().any(|(name, _)| *name == "before");
        Ok(if older {
            page(None, json!([greptile("middle")]), Value::Null)
        } else {
            page(Some("c1"), json!([]), json!([]))
        })
    })
    .unwrap();
    assert_eq!(ids(&snapshot), ["middle"]);
}

#[test]
fn another_error_is_not_asked_about_twice() {
    let known = ["middle".to_owned()];
    let asked = RefCell::new(0);
    let answer = gather(&pull(1), Some(&known), &|_, _| {
        *asked.borrow_mut() += 1;
        Err("GitHub took too long to answer".to_owned())
    });
    assert_eq!(answer.unwrap_err(), "GitHub took too long to answer");
    assert_eq!(asked.into_inner(), 1);
}

/// Runs the filter with `jq`, whose language `gh --jq` takes, where it is
/// installed.
#[test]
fn the_filter_drops_other_peoples_text_and_cuts_greptiles() {
    let comment = |kind: &str, login: &str| json!({"body": "x".repeat(5000), "author": {"__typename": kind, "login": login}});
    let nodes = json!([
        comment("Bot", "greptile-apps"),
        comment("Bot", "greptile-x"),
        comment("User", "greptile-apps"),
        {"body": "x", "author": null},
    ]);
    let answer = page(None, nodes, json!([comment("Bot", "greptile-apps"), null]));
    let child = sheprd_client::new_command("jq")
        .args(["-c", &filter()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn();
    let mut child = match child {
        Err(error) if error.kind() == ErrorKind::NotFound => {
            eprintln!("skipped: jq is not installed");
            return;
        }
        child => child.unwrap(),
    };
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(answer.to_string().as_bytes()).unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let kept: Value = serde_json::from_slice(&output.stdout).unwrap();
    let lengths = |path: &str| -> Vec<Option<usize>> {
        let nodes = kept.pointer(path).unwrap().as_array().unwrap();
        let body = |node: &Value| node.get("body").map(|body| body.as_str().unwrap().len());
        nodes.iter().map(body).collect()
    };
    let latest = lengths("/data/repository/pullRequest/comments/nodes");
    assert_eq!(latest, [Some(4096), None, None, None]);
    assert_eq!(lengths("/data/known"), [Some(4096), None]);
}

#[test]
fn only_greptiles_exact_accounts_keep_their_text() {
    let filter = filter();
    let logins = r#"IN(["greptile","greptile[bot]","greptile-apps","greptile-apps[bot]"][])"#;
    assert!(filter.contains(logins), "{filter}");
    assert!(filter.contains("else del(.body)"), "{filter}");
}
