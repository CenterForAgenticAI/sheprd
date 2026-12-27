//! Asking GitHub where a watched pull request stands, with the `gh` the
//! agent itself uses in the chat's folder: a small GraphQL query per look,
//! with bounded output and a deadline, so a slow answer never holds anything
//! up and nothing waits on a prompt.

// Tests answer for GitHub (`super::Watches::new`).
#![cfg_attr(test, allow(dead_code))]

use std::{
    io::Read,
    path::Path,
    process::Stdio,
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;
use sheprd_chat_protocol::{
    PullRequest,
    nudge::{GREPTILE, by_greptile},
};

use super::{
    inert,
    track::{Check, Counted, Outcome, Snapshot, State, Summary, Thread},
};

/// The longest one look may take.
const DEADLINE: Duration = Duration::from_secs(30);
/// The most a look reads of `gh`'s answer, or of its error.
const MAX_OUTPUT: u64 = 1024 * 1024;
const MAX_ERROR: u64 = 4 * 1024;
const POLL: Duration = Duration::from_millis(50);

/// The most pages of checks a look reads, 100 each.
const MAX_PAGES: usize = 5;

/// The most pages of older comments the first look goes through, 100 each.
const MAX_COMMENT_PAGES: usize = 10;
/// The most of Greptile's comments asked for by id, as many as GitHub takes.
const MAX_KNOWN: usize = 100;

/// How GitHub's error for an id it no longer has begins, as for a deleted
/// comment.
const GONE: &str = "Could not resolve to a node";

/// `$known` takes no `!`: GitHub then refuses the query when it is left out,
/// whatever its default.
const QUERY: &str = r#"query($owner: String!, $name: String!, $number: Int!, $after: String, $known: [ID!] = []) {
  viewer { login }
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      state headRefOid mergeable reviewDecision
      comments(last: 20) {
        totalCount pageInfo { hasPreviousPage startCursor }
        nodes { id lastEditedAt body author { __typename login } }
      }
      reviews(last: 20) { totalCount nodes { author { __typename login } state } }
      reviewThreads(last: 50) { nodes { id comments(last: 1) { totalCount nodes { author { login } } } } }
      commits(last: 1) { nodes { commit { statusCheckRollup { contexts(first: 100, after: $after) {
        pageInfo { hasNextPage endCursor }
        nodes {
          __typename
          ... on CheckRun { databaseId status conclusion detailsUrl }
          ... on StatusContext { context state targetUrl }
        }
      } } } } }
    }
  }
  known: nodes(ids: $known) {
    ... on IssueComment { id lastEditedAt body author { __typename login } }
  }
}"#;

/// The comments before the latest ones, to find Greptile's among them.
const OLDER: &str = r#"query($owner: String!, $name: String!, $number: Int!, $before: String) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      comments(last: 100, before: $before) {
        pageInfo { hasPreviousPage startCursor }
        nodes { id lastEditedAt body author { __typename login } }
      }
    }
  }
}"#;

/// The most characters read of a comment of Greptile's: its score comes
/// first.
const MAX_BODY: usize = 4096;

/// Drops the text of every comment but Greptile's inside `gh`, and cuts
/// that short, so what is written on a pull request never takes a look past
/// [`MAX_OUTPUT`]. The accounts are those [`by_greptile`] takes.
pub(super) fn filter() -> String {
    let logins = serde_json::json!(GREPTILE);
    format!(
        "(.data.repository.pullRequest.comments.nodes[]?, .data.known[]?) |= \
         if . == null then . \
         elif .author.__typename == \"Bot\" and (.author.login | IN({logins}[])) \
         then .body |= .[:{MAX_BODY}] \
         else del(.body) end"
    )
}

/// A query's variables besides the pull request's, as `gh` takes them.
type Variables<'a> = Vec<(&'a str, String)>;

/// Where `pull` stands, asked with `gh` in `cwd`: one query, and one more
/// for each further hundred checks. `known` are the ids of Greptile's
/// comments the last look saw, or `None` on the first, which goes through
/// the older comments to find them.
pub(crate) fn fetch(
    pull: &PullRequest,
    cwd: &Path,
    known: Option<&[String]>,
) -> Result<Snapshot, String> {
    gather(pull, known, &|query, variables| {
        ask(pull, cwd, query, variables)
    })
}

/// [`fetch`], with `ask` answering the queries.
pub(super) fn gather(
    pull: &PullRequest,
    known: Option<&[String]>,
    ask: &dyn Fn(&str, Variables<'_>) -> Result<Value, String>,
) -> Result<Snapshot, String> {
    let known = known.map(|ids| &ids[..ids.len().min(MAX_KNOWN)]);
    match known {
        // GitHub fails a query that names a deleted comment: look anew. Any
        // other error would only come again.
        Some(ids) if !ids.is_empty() => match look(pull, Some(ids), ask) {
            Err(error) if error.contains(GONE) => look(pull, None, ask),
            answer => answer,
        },
        known => look(pull, known, ask),
    }
}

fn look(
    pull: &PullRequest,
    known: Option<&[String]>,
    ask: &dyn Fn(&str, Variables<'_>) -> Result<Value, String>,
) -> Result<Snapshot, String> {
    let mut first: Option<Value> = None;
    let mut more = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let mut variables: Variables<'_> = known
            .unwrap_or_default()
            .iter()
            .map(|id| ("known[]", id.clone()))
            .collect();
        variables.extend(after.take().map(|after| ("after", after)));
        let page = ask(QUERY, variables)?;
        let info = contexts(&page).and_then(|contexts| contexts.get("pageInfo"));
        let next = info
            .filter(|info| info.get("hasNextPage").and_then(Value::as_bool) == Some(true))
            .and_then(|info| info.get("endCursor"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        match &first {
            None => first = Some(page),
            Some(_) => more.extend(nodes(&page).cloned()),
        }
        after = next;
        if after.is_none() {
            break;
        }
    }
    let first = first.ok_or_else(|| "GitHub gave no answer".to_owned())?;
    let mut snapshot = parse(&first, &pull.repo)
        .ok_or_else(|| "GitHub does not show that pull request".to_owned())?;
    snapshot
        .checks
        .extend(more.iter().filter_map(|node| check(node, &pull.repo)));
    snapshot.complete = after.is_none();
    if known.is_none() {
        let mut before = older(&first);
        for _ in 0..MAX_COMMENT_PAGES {
            let Some(cursor) = before else {
                break;
            };
            let page = ask(OLDER, vec![("before", cursor)])?;
            add_summaries(&mut snapshot.summaries, page.pointer(COMMENTS));
            before = older(&page);
        }
    }
    Ok(snapshot)
}

const COMMENTS: &str = "/data/repository/pullRequest/comments/nodes";

/// Where the comments before `page`'s end, if there are any.
fn older(page: &Value) -> Option<String> {
    let info = page.pointer("/data/repository/pullRequest/comments/pageInfo")?;
    (info.get("hasPreviousPage")?.as_bool()?)
        .then(|| info.get("startCursor")?.as_str().map(str::to_owned))
        .flatten()
}

/// Adds Greptile's own of the comments `nodes` that `summaries` lacks.
fn add_summaries(summaries: &mut Vec<Summary>, nodes: Option<&Value>) {
    for node in nodes.and_then(Value::as_array).into_iter().flatten() {
        let text = |field: &str| node.pointer(field).and_then(Value::as_str);
        if !by_greptile(text("/author/__typename"), text("/author/login")) {
            continue;
        }
        if let Some(id) = text("/id")
            && !summaries.iter().any(|known| known.id == id)
        {
            summaries.push(Summary {
                id: id.to_owned(),
                edited: text("/lastEditedAt").map(str::to_owned),
                score: text("/body").and_then(score),
            });
        }
    }
}

/// `gh`'s answer to `query` about `pull`.
fn ask(
    pull: &PullRequest,
    cwd: &Path,
    query: &str,
    variables: Variables<'_>,
) -> Result<Value, String> {
    let (owner, name) = pull
        .repo
        .split_once('/')
        .ok_or_else(|| "not a GitHub repository".to_owned())?;
    let mut command = sheprd_client::new_command("gh");
    command
        .args(["api", "graphql", "-f"])
        .arg(format!("query={query}"))
        .args(["--jq", &filter()])
        .arg("-f")
        .arg(format!("owner={owner}"))
        .arg("-f")
        .arg(format!("name={name}"))
        .arg("-F")
        .arg(format!("number={}", pull.number));
    for (name, value) in variables {
        command.arg("-f").arg(format!("{name}={value}"));
    }
    let mut child = command
        .current_dir(cwd)
        .env("GH_PROMPT_DISABLED", "1")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("cannot run gh: {error}"))?;
    let stdout = child.stdout.take().map(|out| read(out, MAX_OUTPUT));
    let stderr = child.stderr.take().map(|err| read(err, MAX_ERROR));
    let deadline = Instant::now() + DEADLINE;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => thread::sleep(POLL),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("GitHub took too long to answer".to_owned());
            }
            Err(error) => return Err(format!("gh: {error}")),
        }
    };
    let output = stdout.and_then(|out| out.join().ok()).unwrap_or_default();
    if !status.success() {
        let error = stderr.and_then(|err| err.join().ok()).unwrap_or_default();
        let error = String::from_utf8_lossy(&error);
        let error = error.lines().find(|line| !line.trim().is_empty());
        return Err(sheprd_chat_protocol::excerpt::one_line(
            error.unwrap_or("gh failed"),
            200,
        ));
    }
    serde_json::from_slice(&output).map_err(|_| "GitHub's answer is not JSON".to_owned())
}

fn contexts(page: &Value) -> Option<&Value> {
    page.pointer("/data/repository/pullRequest/commits/nodes/0/commit/statusCheckRollup/contexts")
}

fn nodes(page: &Value) -> impl Iterator<Item = &Value> {
    contexts(page)
        .and_then(|contexts| contexts.get("nodes"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

/// Reads at most `limit` bytes of `from` on a thread of its own, so a full
/// pipe never blocks `gh`.
fn read(from: impl Read + Send + 'static, limit: u64) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let mut from = from;
        let _ = from.by_ref().take(limit).read_to_end(&mut bytes);
        // Whatever is past the limit is drained, so `gh` can exit.
        let _ = std::io::copy(&mut from, &mut std::io::sink());
        bytes
    })
}

/// The snapshot the first page of an answer describes, for `repo`
/// (`OWNER/REPO`), whose own run links alone are kept. Who wrote a review or
/// comment is told only as a person or a bot, never by name.
pub(crate) fn parse(value: &Value, repo: &str) -> Option<Snapshot> {
    let data = value.get("data")?;
    let viewer = data.pointer("/viewer/login").and_then(Value::as_str);
    let pull = data.pointer("/repository/pullRequest")?;
    if pull.is_null() {
        return None;
    }
    let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
    let state = match pull.get("state").and_then(Value::as_str)? {
        "MERGED" => State::Merged,
        "CLOSED" => State::Closed,
        _ => State::Open,
    };
    let theirs = |node: &Value| {
        let login = node.pointer("/author/login").and_then(Value::as_str);
        // A deleted account shows as no author: still someone else.
        login.is_none() || login != viewer
    };
    let bot =
        |node: &Value| node.pointer("/author/__typename").and_then(Value::as_str) == Some("Bot");
    let comments = counted(pull.get("comments"), |node| {
        theirs(node).then_some(if bot(node) { "a bot" } else { "a person" })
    });
    let reviews = counted(pull.get("reviews"), |node| {
        if !theirs(node) {
            return None;
        }
        let state = node.get("state").and_then(Value::as_str);
        Some(match (bot(node), state) {
            (false, Some("APPROVED")) => "a person (approved)",
            (false, Some("CHANGES_REQUESTED")) => "a person (changes requested)",
            (false, _) => "a person",
            (true, Some("APPROVED")) => "a bot (approved)",
            (true, Some("CHANGES_REQUESTED")) => "a bot (changes requested)",
            (true, _) => "a bot",
        })
    });
    let threads = pull
        .pointer("/reviewThreads/nodes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|node| {
            let comments = node.get("comments")?;
            let last = comments.pointer("/nodes/0")?;
            Some(Thread {
                id: text(node, "id")?,
                comments: comments.get("totalCount").and_then(Value::as_u64)?,
                last_by_other: theirs(last),
            })
        })
        .collect();
    // Those known already come by id, however many comments follow them.
    let mut summaries = Vec::new();
    add_summaries(&mut summaries, data.get("known"));
    add_summaries(&mut summaries, value.pointer(COMMENTS));
    let checks = nodes(value).filter_map(|node| check(node, repo)).collect();
    Some(Snapshot {
        state,
        head: text(pull, "headRefOid").unwrap_or_default(),
        conflicting: pull.get("mergeable").and_then(Value::as_str) == Some("CONFLICTING"),
        decision: text(pull, "reviewDecision"),
        reviews,
        comments,
        summaries,
        threads,
        checks,
        complete: true,
    })
}

fn counted(connection: Option<&Value>, who: impl Fn(&Value) -> Option<&'static str>) -> Counted {
    let Some(connection) = connection else {
        return Counted::default();
    };
    Counted {
        total: connection
            .get("totalCount")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        latest: connection
            .get("nodes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(who)
            .collect(),
    }
}

/// The confidence a summary gives, as in `<h2>Confidence Score: 4/5`: only
/// ever a digit up to 5.
fn score(body: &str) -> Option<u8> {
    let (_, after) = body.split_once("Confidence Score:")?;
    let (given, rest) = after.trim_start().split_once("/5")?;
    let given = given.parse().ok().filter(|given| *given <= 5)?;
    (!rest.starts_with(|next: char| next.is_ascii_digit())).then_some(given)
}

/// How a check that ended without passing failed, in a fixed word.
fn failed(conclusion: &str) -> &'static str {
    match conclusion {
        "TIMED_OUT" => "timed out",
        "CANCELLED" => "was cancelled",
        "ACTION_REQUIRED" => "needs action",
        "STARTUP_FAILURE" => "failed to start",
        "STALE" => "went stale",
        "ERROR" => "errored",
        _ => "failed",
    }
}

fn check(node: &Value, repo: &str) -> Option<Check> {
    let text = |key: &str| node.get(key).and_then(Value::as_str);
    let url = |key: &str| text(key).and_then(|url| inert::link(url, repo));
    match text("__typename")? {
        "CheckRun" => {
            let outcome = if text("status") != Some("COMPLETED") {
                Outcome::Pending
            } else {
                match text("conclusion") {
                    Some("SUCCESS" | "NEUTRAL" | "SKIPPED") => Outcome::Passed,
                    Some(other) => Outcome::Failed(failed(other)),
                    None => Outcome::Pending,
                }
            };
            Some(Check {
                id: format!("run:{}", node.get("databaseId").and_then(Value::as_u64)?),
                outcome,
                url: url("detailsUrl"),
            })
        }
        "StatusContext" => Some(Check {
            id: format!("status:{}", text("context")?),
            outcome: match text("state")? {
                "SUCCESS" => Outcome::Passed,
                "PENDING" | "EXPECTED" => Outcome::Pending,
                other => Outcome::Failed(failed(other)),
            },
            url: url("targetUrl"),
        }),
        _ => None,
    }
}
