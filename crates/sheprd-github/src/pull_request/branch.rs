//! CI on a repository's default branch: the checks of the commit its head
//! points at, running or finished, for a checkout that has that branch out.
//! Read-only, bounded like a pull request lookup, and never on the UI thread.

use super::clean;
use super::{
    Error,
    fetch::{TIMEOUT, git},
    model::{Check, Outcome},
    parse::object_id,
};
use crate::{Server, Tokens};
use sheprd_client::github_calls;
use std::time::Instant;

/// How many checks one read lists; GitHub pages past it.
const CHECKS: usize = 100;

const QUERY: &str = r#"query($owner: String!, $repo: String!) {
  repository(owner: $owner, name: $repo) {
    defaultBranchRef { name target { ... on Commit {
      oid url messageHeadline committedDate
      statusCheckRollup { state contexts(first: 100) {
        pageInfo { hasNextPage }
        nodes { __typename ... on CheckRun { name status conclusion databaseId detailsUrl } ... on StatusContext { context state targetUrl } }
      } }
    } } }
  }
}"#;

/// The default branch's head commit and its checks.
#[derive(Clone, Debug)]
pub struct BranchChecks {
    /// The default branch's name, such as `main`.
    pub branch: String,
    /// The head commit's full id.
    pub oid: String,
    /// Where GitHub shows the commit.
    pub url: String,
    /// The commit message's first line, cleaned.
    pub headline: String,
    /// When it was committed, as GitHub's ISO 8601 text.
    pub committed: String,
    /// The repository's Actions runs on the branch, for a person to open.
    pub runs_url: String,
    /// More checks exist than [`CHECKS`].
    pub truncated: bool,
    /// GitHub's own verdict over every check, listed or not.
    rollup: Option<Outcome>,
    checks: Vec<Check>,
}

/// One check of [`BranchChecks`], as the rail lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BranchCheck<'a> {
    pub name: &'a str,
    pub outcome: Outcome,
    pub url: Option<&'a str>,
}

impl BranchChecks {
    pub fn checks(&self) -> impl Iterator<Item = BranchCheck<'_>> {
        self.checks.iter().map(|check| BranchCheck {
            name: &check.name,
            outcome: check.outcome(),
            url: check.url.as_deref(),
        })
    }

    /// How many checks have each outcome, in [`Outcome`]'s order: passed,
    /// failed, pending, skipped.
    pub fn counts(&self) -> [usize; 4] {
        let mut counts = [0; 4];
        for check in &self.checks {
            counts[check.outcome() as usize] += 1;
        }
        counts
    }

    /// The outcome the whole run has: failed when any check failed, else
    /// pending while any runs, else passed; `None` with no checks. GitHub's
    /// rollup counts too, so checks past the first [`CHECKS`] (or required
    /// ones not reported yet) never let it read as passed.
    pub fn outcome(&self) -> Option<Outcome> {
        let [passed, failed, pending, _] = self.counts();
        let says = |outcome| self.rollup == Some(outcome);
        if failed > 0 || says(Outcome::Failed) {
            Some(Outcome::Failed)
        } else if pending > 0 || says(Outcome::Pending) {
            Some(Outcome::Pending)
        } else if passed > 0 || says(Outcome::Passed) {
            Some(Outcome::Passed)
        } else {
            None
        }
    }

    /// Whether any check still runs, even while another already failed.
    pub fn running(&self) -> bool {
        self.counts()[Outcome::Pending as usize] > 0 || (self.rollup == Some(Outcome::Pending))
    }

    /// Whether what still runs may end without a nudge: a commit status, or
    /// something not listed that GitHub's verdict waits for.
    pub fn awaits_status(&self) -> bool {
        self.checks.iter().any(Check::awaits_status)
            || (self.running() && self.counts()[Outcome::Pending as usize] == 0)
    }

    /// The short commit id.
    pub fn short_oid(&self) -> &str {
        self.oid.get(..7).unwrap_or(&self.oid)
    }
}

/// The default branch's CI for the local checkout at `checkout`, when that
/// checkout has the default branch out; `None` on any other branch.
/// Blocking: run it off the UI thread.
pub fn default_branch_checks(
    checkout: &str,
    tokens: &Tokens,
    cancelled: impl Fn() -> bool,
    cooldown: &mut Option<std::time::Duration>,
) -> crate::Result<Option<BranchChecks>> {
    if !std::path::Path::new(checkout).is_absolute() {
        return Err(Error::AbsolutePath.into());
    }
    let deadline = Instant::now() + TIMEOUT;
    let Ok(branch) = git(
        checkout,
        &["symbolic-ref", "--quiet", "--short", "HEAD"],
        deadline,
        &cancelled,
    ) else {
        // A detached head is no branch at all.
        return Ok(None);
    };
    let base = super::remote::base_repository(checkout, deadline, &cancelled)?;
    let (token, account) = tokens
        .reader(&base.server, &base.owner)
        .ok_or(Error::Origin)?;
    // Whoever asked could not tell which account this takes.
    if let Some(refused) = github_calls::pace(Some(account)).refused {
        *cooldown = Some(refused);
        return Err(crate::Error::RateLimit { reset: None });
    }
    let response = crate::graphql(
        "default_branch_checks",
        token,
        QUERY,
        serde_json::json!({"owner": base.owner, "repo": base.repo}),
        TIMEOUT,
        cancelled,
        cooldown,
    )?;
    let checks = parse(&response, &base.server, &base.owner, &base.repo)?;
    Ok(checks.filter(|checks| checks.branch == branch))
}

/// Reads [`QUERY`]'s answer for `owner/repo` on `server`.
pub(super) fn parse(
    response: &serde_json::Value,
    server: &Server,
    owner: &str,
    repo: &str,
) -> crate::Result<Option<BranchChecks>> {
    let repository = &response["data"]["repository"];
    if repository.is_null() {
        return Err(Error::Repository.into());
    }
    let reference = &repository["defaultBranchRef"];
    let Some(branch) = reference["name"].as_str() else {
        // An empty repository has no default branch yet.
        return Ok(None);
    };
    let commit = &reference["target"];
    let oid = commit["oid"].as_str().unwrap_or_default();
    if !object_id(oid) {
        return Ok(None);
    }
    let web = server.web_url();
    let expected = format!("{web}/{owner}/{repo}/commit/{oid}");
    let url = commit["url"]
        .as_str()
        .filter(|url| url.eq_ignore_ascii_case(&expected))
        .map_or(expected, str::to_owned);
    let rollup = &commit["statusCheckRollup"];
    let contexts = &rollup["contexts"];
    let mut checks: Vec<Check> = contexts["nodes"]
        .as_array()
        .map(|nodes| {
            nodes
                .iter()
                .take(CHECKS)
                .filter_map(|node| serde_json::from_value(node.clone()).ok())
                .collect()
        })
        .unwrap_or_default();
    for check in &mut checks {
        check.name = clean(&check.name).chars().take(128).collect();
        check.url = check.url.take().filter(|url| super::parse::check_url(url));
    }
    let branch = clean(branch);
    let runs_url = format!(
        "{web}/{owner}/{repo}/actions?query={}",
        url_encode(&format!("branch:{branch}"))
    );
    Ok(Some(BranchChecks {
        branch,
        oid: oid.to_owned(),
        url,
        headline: clean(commit["messageHeadline"].as_str().unwrap_or_default())
            .chars()
            .take(200)
            .collect(),
        committed: clean(commit["committedDate"].as_str().unwrap_or_default()),
        runs_url,
        truncated: contexts["pageInfo"]["hasNextPage"] == true,
        rollup: rollup["state"]
            .as_str()
            .map(|state| Outcome::from(Some(state.to_owned()))),
        checks,
    }))
}

/// A default branch `branch` of `acme/app` whose checks have `outcomes`,
/// for other crates' tests and mockups.
#[cfg(any(test, feature = "test-support"))]
pub fn fixture(branch: &str, outcomes: &[(&str, Outcome)]) -> BranchChecks {
    let nodes: Vec<_> = outcomes
        .iter()
        .map(|(name, outcome)| {
            let (status, conclusion) = match outcome {
                Outcome::Passed => ("COMPLETED", Some("SUCCESS")),
                Outcome::Failed => ("COMPLETED", Some("FAILURE")),
                Outcome::Skipped => ("COMPLETED", Some("SKIPPED")),
                Outcome::Pending => ("IN_PROGRESS", None),
            };
            serde_json::json!({"__typename": "CheckRun", "name": name, "status": status,
                "conclusion": conclusion,
                "detailsUrl": "https://github.com/acme/app/actions/runs/1"})
        })
        .collect();
    let oid = "0123456789abcdef0123456789abcdef01234567";
    let response = serde_json::json!({"data": {"repository": {"defaultBranchRef": {
        "name": branch, "target": {"oid": oid, "messageHeadline": "Merge pull request #7",
        "committedDate": "2026-12-09T10:00:00Z",
        "statusCheckRollup": {"contexts": {"nodes": nodes}}}}}}});
    match parse(&response, &Server::GitHub, "acme", "app") {
        Ok(Some(checks)) => checks,
        _ => unreachable!("the fixture is a valid answer"),
    }
}

/// Percent-encodes everything but unreserved characters, for a query value.
fn url_encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests;
