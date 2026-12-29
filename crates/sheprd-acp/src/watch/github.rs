//! Asking GitHub where a watched pull request stands, with the `gh` the
//! agent itself uses in the chat's folder: a small GraphQL query per look,
//! with bounded output and a deadline, so a slow answer never holds anything
//! up and nothing waits on a prompt.

// Tests answer for GitHub (`super::Watches::new`).
#![cfg_attr(test, allow(dead_code))]

use std::{collections::BTreeMap, path::Path, time::Duration};

use serde_json::Value;
use sheprd_chat_protocol::{
    PullAuthor, PullRequest, github_calls,
    nudge::{GREPTILE, by_greptile},
    pull_looks,
};

use super::{
    inert,
    track::{Check, Counted, Note, Outcome, Snapshot, State, Summary, Thread},
};

/// What looks are called in the log of calls.
const SOURCE: &str = "watch";
/// The longest one look may take.
const DEADLINE: Duration = Duration::from_secs(30);
/// The most a look reads of `gh`'s answer.
const MAX_OUTPUT: u64 = 1024 * 1024;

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
        nodes { id createdAt lastEditedAt body authorAssociation author { __typename login } }
      }
      reviews(last: 20) { totalCount nodes { authorAssociation author { __typename login } state } }
      reviewThreads(last: 50) { nodes { id comments(last: 10) { totalCount nodes { authorAssociation author { __typename login } } } } }
      opinions: latestOpinionatedReviews(last: 100) { nodes { state } }
      conversations: reviewThreads(last: 100) { nodes {
        id isResolved
        comments(first: 1) { nodes { authorAssociation author { __typename login } } }
      } }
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
    ... on IssueComment { id createdAt lastEditedAt body author { __typename login } }
  }
}"#;

/// The comments before the latest ones, to find Greptile's among them.
const OLDER: &str = r#"query($owner: String!, $name: String!, $number: Int!, $before: String) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      comments(last: 100, before: $before) {
        pageInfo { hasPreviousPage startCursor }
        nodes { id createdAt lastEditedAt body author { __typename login } }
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
///
/// An answer another chat on this computer asked for at or after `since_ms`
/// does as well (`pull_looks`).
pub(crate) fn fetch(
    pull: &PullRequest,
    cwd: &Path,
    known: Option<&[String]>,
    since_ms: u64,
) -> Result<Snapshot, String> {
    let ask = |query: &str, variables: Variables<'_>| ask(pull, cwd, query, variables);
    let Some(dir) = pull_looks::directory() else {
        return gather(pull, known, &ask);
    };
    let identity = pull_looks::identity(|name| std::env::var_os(name));
    let subject = format!("{identity} {}#{}", pull.repo, pull.number);
    let answer = pull_looks::share(&dir, &subject, since_ms, |last| {
        // Greptile's comments the last look found, whoever made it.
        let shared = last.and_then(|last| read(last, &pull.repo)).map(|last| {
            let ids = last.summaries.into_iter().map(|summary| summary.id);
            ids.collect::<Vec<_>>()
        });
        look_again(pull, shared.as_deref().or(known), &ask)
    })?;
    read(&answer, &pull.repo).ok_or_else(|| HIDDEN.to_owned())
}

/// What a look says when GitHub answers without the pull request.
const HIDDEN: &str = "GitHub does not show that pull request";

/// [`fetch`], with `ask` answering the queries.
pub(super) fn gather(
    pull: &PullRequest,
    known: Option<&[String]>,
    ask: &dyn Fn(&str, Variables<'_>) -> Result<Value, String>,
) -> Result<Snapshot, String> {
    let answer = look_again(pull, known, ask)?;
    read(&answer, &pull.repo).ok_or_else(|| HIDDEN.to_owned())
}

fn look_again(
    pull: &PullRequest,
    known: Option<&[String]>,
    ask: &dyn Fn(&str, Variables<'_>) -> Result<Value, String>,
) -> Result<Value, String> {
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

/// All a look asks for, as [`read`] takes it: the first page, with the
/// `checks` of the further ones, the `older` comments, and whether that is
/// `complete`.
fn look(
    pull: &PullRequest,
    known: Option<&[String]>,
    ask: &dyn Fn(&str, Variables<'_>) -> Result<Value, String>,
) -> Result<Value, String> {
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
    if parse(&first, &pull.repo).is_none() {
        return Err(HIDDEN.to_owned());
    }
    let mut comments = Vec::new();
    if known.is_none() {
        let mut before = older(&first);
        for _ in 0..MAX_COMMENT_PAGES {
            let Some(cursor) = before else {
                break;
            };
            let page = ask(OLDER, vec![("before", cursor)])?;
            let nodes = page.pointer(COMMENTS).and_then(Value::as_array);
            comments.extend(nodes.into_iter().flatten().cloned());
            before = older(&page);
        }
    }
    Ok(serde_json::json!({
        "first": first,
        "checks": more,
        "older": comments,
        "complete": after.is_none(),
    }))
}

/// Where a pull request of `repo` stands by what [`look`] gave.
fn read(answer: &Value, repo: &str) -> Option<Snapshot> {
    let mut snapshot = parse(answer.get("first")?, repo)?;
    let more = answer.get("checks").and_then(Value::as_array);
    snapshot.checks.extend(
        more.into_iter()
            .flatten()
            .filter_map(|node| check(node, repo)),
    );
    add_summaries(&mut snapshot.summaries, answer.get("older"));
    snapshot.complete = answer.get("complete").and_then(Value::as_bool) == Some(true);
    Some(snapshot)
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
                created: text("/createdAt").map(str::to_owned),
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
        .arg(format!("query={}", github_calls::metered(query)))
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
    command.current_dir(cwd);
    let output = sheprd_client::gh::run(&mut command, DEADLINE, MAX_OUTPUT)
        .map_err(|error| error.to_string())
        .inspect_err(|error| github_calls::record_gh_failure(SOURCE, error))?;
    let mut answer: Value =
        serde_json::from_slice(&output).map_err(|_| "GitHub's answer is not JSON".to_owned())?;
    github_calls::record_gh(SOURCE, &mut answer);
    Ok(answer)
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

/// The snapshot the first page of an answer describes, for `repo`
/// (`OWNER/REPO`), whose own run links alone are kept. Who wrote a review or
/// comment is told only in [`PullAuthor`]'s words, never by an account's name.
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
    let note = |node: &Value| {
        let text = |field: &str| node.pointer(field).and_then(Value::as_str);
        Note {
            by: PullAuthor::of(
                text("/author/__typename"),
                text("/author/login"),
                text("/authorAssociation"),
                viewer,
            ),
            verdict: match text("/state") {
                Some("APPROVED") => Some("approved"),
                Some("CHANGES_REQUESTED") => Some("changes requested"),
                _ => None,
            },
        }
    };
    let comments = counted(pull.get("comments"), note);
    let reviews = counted(pull.get("reviews"), note);
    let threads = pull
        .pointer("/reviewThreads/nodes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|node| {
            let mut comments = counted(node.get("comments"), note);
            let mut authors: Vec<_> = comments.latest.iter().map(|note| note.by).collect();
            let whole = comments.total <= authors.len() as u64;
            PullAuthor::in_thread(&mut authors, whole);
            for (note, by) in comments.latest.iter_mut().zip(authors) {
                note.by = by;
            }
            Some(Thread {
                id: text(node, "id")?,
                comments,
            })
        })
        .collect();
    // Keep the rail count independent of who can wake the agent. Only
    // the opening comment identifies the reviewer, never a later reply.
    let mut trusted_resolved = BTreeMap::new();
    let mut other_open = 0;
    for node in pull
        .pointer("/conversations/nodes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(resolved) = node.get("isResolved").and_then(Value::as_bool) else {
            continue;
        };
        let by = node
            .pointer("/comments/nodes/0")
            .map(|first| note(first).by);
        if let Some(PullAuthor::Trusted(_) | PullAuthor::Bot(_)) = by
            && let Some(id) = text(node, "id")
        {
            trusted_resolved.insert(id, resolved);
        } else if !resolved {
            other_open += 1;
        }
    }
    let changes_requested = pull
        .pointer("/opinions/nodes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .any(|node| node.get("state").and_then(Value::as_str) == Some("CHANGES_REQUESTED"));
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
        trusted_resolved,
        other_open,
        changes_requested,
        checks,
        complete: true,
    })
}

fn counted(connection: Option<&Value>, note: impl Fn(&Value) -> Note) -> Counted {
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
            .map(note)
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
