//! Per-kind pass resolvers (`pane`, `pr`, `issue`, `repo`, `file`) and the
//! `batch = true` aggregator that folds 1..=16 items into one bounded pass.

use super::Pass;
use crate::{agents, drive::Drive, github, pr_gate, settings::Settings, spaces, store::Store};
use sheprd_automation::{
    BatchValues, FileValues, IssueSort, IssueValues, PaneValues, RepoValues,
    report::{InputKind, ItemRef},
};
use sheprd_core_client::agent::Until;
use std::path::{Path, PathBuf};

/// Upper bound on formatted batch text / JSON so prompts and env vars stay bounded.
const MAX_BATCH_BYTES: usize = 32 * 1024;

/// Repositories a personal script may inspect when run unattended: registered repos.
pub(crate) fn candidate_repos(store: &Store, job_repo: Option<&Path>) -> Vec<PathBuf> {
    if let Some(repo) = job_repo {
        return vec![repo.to_path_buf()];
    }
    store
        .repos()
        .unwrap_or_default()
        .into_iter()
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
        .collect()
}

/// Resolves a repo hint (filesystem path or `owner/repo` slug) against `job_repo`
/// and registered repos.
fn resolve_repo_hint(
    store: &Store,
    job_repo: Option<&Path>,
    hint: Option<&str>,
) -> Option<PathBuf> {
    let Some(hint) = hint.filter(|h| !h.is_empty()) else {
        return job_repo.map(Path::to_path_buf);
    };
    let as_path = Path::new(hint);
    if as_path.is_dir() {
        return Some(std::fs::canonicalize(as_path).unwrap_or_else(|_| as_path.to_path_buf()));
    }
    let needle = hint.to_ascii_lowercase();
    for candidate in candidate_repos(store, job_repo) {
        if let Ok((owner, name)) = github::repo_slug(&candidate)
            && format!("{owner}/{name}").to_ascii_lowercase() == needle
        {
            return Some(candidate);
        }
    }
    None
}

pub(super) fn resolve_prs(
    store: &Store,
    settings: &Settings,
    drive: &Drive,
    job_repo: Option<&Path>,
    wanted: Option<&[ItemRef]>,
    until: Until<'_>,
) -> Result<(Vec<Pass>, Vec<String>), String> {
    let mut notes = Vec::new();
    match wanted {
        Some(items) => {
            // Fast path: legacy single `--pane` without an explicit PR number.
            if let [
                ItemRef::Pr {
                    repo: None,
                    number: None,
                    pane: Some(pane),
                },
            ] = items
            {
                let repo = match job_repo {
                    Some(repo) => repo.to_path_buf(),
                    None => repo_of_pane(drive, pane, until)
                        .ok_or_else(|| format!("could not find the repository for pane {pane}"))?,
                };
                let prs = pr_gate::passes(&repo, settings.gh.as_deref(), drive, Some(pane), until)
                    .map_err(|error| format!("could not list the pull requests: {error}"))?;
                return Ok((prs.into_iter().map(Pass::Pr).collect(), notes));
            }
            let open_agents = agents::discover_open_agents(drive, until).unwrap_or_default();
            let mut passes = Vec::new();
            for item in items.iter().take(pr_gate::MAX_PASSES) {
                let ItemRef::Pr { repo, number, pane } = item else {
                    continue;
                };
                let Some(number) = number else {
                    continue;
                };
                let Some(repo_path) = resolve_repo_hint(store, job_repo, repo.as_deref()) else {
                    notes.push(format!(
                        "PR #{number} skipped: unknown repository {}",
                        repo.as_deref().unwrap_or("(none)")
                    ));
                    continue;
                };
                let pr = github::fetch_pr(&repo_path, settings.gh.as_deref(), *number, until)
                    .map_err(|error| format!("could not read PR #{number}: {error}"))?;
                let Some(pr) = pr else {
                    notes.push(format!("PR #{number} is no longer open, skipped"));
                    continue;
                };
                let agent_pane = pane.clone().or_else(|| {
                    let slug = github::repo_slug(&repo_path)
                        .map(|(o, n)| format!("{o}/{n}"))
                        .unwrap_or_default();
                    let common = agents::git_common_dir(&repo_path);
                    agents::find_agent_for_pr(&open_agents, &pr, &slug, common.as_deref())
                        .map(|agent| agent.pane.clone())
                });
                let repo_text = repo_path.to_string_lossy().into_owned();
                passes.push(Pass::Pr(pr_gate::values_in(
                    &pr,
                    agent_pane.as_deref().unwrap_or_default(),
                    &repo_text,
                )));
            }
            if items.len() > pr_gate::MAX_PASSES {
                notes.push(format!(
                    "a run goes through at most {} pull requests",
                    pr_gate::MAX_PASSES
                ));
            }
            Ok((passes, notes))
        }
        None => {
            let repos = candidate_repos(store, job_repo);
            if repos.is_empty() {
                return Err(
                    "no repository is available; add one with `sheprd-automate repo add`"
                        .to_owned(),
                );
            }
            let mut passes = Vec::new();
            for repo in repos {
                let remaining = pr_gate::MAX_PASSES.saturating_sub(passes.len());
                if remaining == 0 {
                    break;
                }
                let prs = pr_gate::passes(&repo, settings.gh.as_deref(), drive, None, until)
                    .map_err(|error| format!("could not list the pull requests: {error}"))?;
                passes.extend(prs.into_iter().take(remaining).map(Pass::Pr));
            }
            Ok((passes, notes))
        }
    }
}

fn repo_of_pane(drive: &Drive, pane: &str, until: Until<'_>) -> Option<PathBuf> {
    let open = agents::discover_open_agents(drive, until).ok()?;
    let found = open.into_iter().find(|agent| agent.pane == pane)?;
    let cwd = found.cwd?;
    spaces::repo_root_of(&cwd)
}

pub(super) fn resolve_panes(
    drive: &Drive,
    job_repo: Option<&Path>,
    wanted: Option<&[ItemRef]>,
    until: Until<'_>,
) -> Result<(Vec<Pass>, Vec<String>), String> {
    let open = agents::discover_open_agents(drive, until)
        .map_err(|error| format!("could not list open panes: {error}"))?;
    let mut notes = Vec::new();
    let to_values = |agent: &agents::OpenAgent| -> PaneValues {
        let cwd = agent
            .cwd
            .as_deref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let repo = agent
            .cwd
            .as_deref()
            .and_then(spaces::repo_root_of)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        PaneValues {
            id: agent.pane.clone(),
            title: agent.agent.clone().unwrap_or_else(|| agent.pane.clone()),
            cwd,
            branch: agent.branch.clone().unwrap_or_default(),
            agent: agent.agent.clone().unwrap_or_default(),
            mode: if agent.chat_endpoint.is_some() {
                "chat".to_owned()
            } else {
                "terminal".to_owned()
            },
            space_id: agent.space_id.clone().unwrap_or_default(),
            repo,
        }
    };
    let passes = match wanted {
        Some(items) => {
            let mut out = Vec::new();
            for item in items.iter().take(pr_gate::MAX_PASSES) {
                let ItemRef::Pane { id } = item else {
                    continue;
                };
                match open.iter().find(|agent| agent.pane == *id) {
                    Some(agent) => out.push(Pass::Pane(to_values(agent))),
                    None => out.push(Pass::Pane(PaneValues {
                        id: id.clone(),
                        title: id.clone(),
                        ..PaneValues::default()
                    })),
                }
            }
            if items.len() > pr_gate::MAX_PASSES {
                notes.push(format!(
                    "a run goes through at most {} panes",
                    pr_gate::MAX_PASSES
                ));
            }
            out
        }
        None => {
            let common = job_repo.and_then(agents::git_common_dir);
            open.iter()
                .filter(|agent| match (job_repo, &common) {
                    (None, _) => true,
                    (Some(_), Some(common)) => {
                        agent
                            .cwd
                            .as_deref()
                            .and_then(agents::git_common_dir)
                            .as_ref()
                            == Some(common)
                    }
                    (Some(_), None) => false,
                })
                .take(pr_gate::MAX_PASSES)
                .map(|agent| Pass::Pane(to_values(agent)))
                .collect()
        }
    };
    Ok((passes, notes))
}

pub(super) fn resolve_issues(
    store: &Store,
    settings: &Settings,
    job_repo: Option<&Path>,
    wanted: Option<&[ItemRef]>,
    until: Until<'_>,
) -> Result<(Vec<Pass>, Vec<String>), String> {
    let mut notes = Vec::new();
    let to_values = |issue: &github::Issue, repo: &Path| -> IssueValues {
        IssueValues {
            number: issue.number,
            title: issue.title.clone(),
            body: issue.body.clone(),
            url: issue.url.clone(),
            labels: issue.labels.join(", "),
            repo: repo.to_string_lossy().into_owned(),
        }
    };
    match wanted {
        Some(items) => {
            let mut passes = Vec::new();
            for item in items.iter().take(pr_gate::MAX_PASSES) {
                let ItemRef::Issue { repo, number } = item else {
                    continue;
                };
                let Some(repo_path) = resolve_repo_hint(store, job_repo, repo.as_deref()) else {
                    notes.push(format!(
                        "issue #{number} skipped: unknown repository {}",
                        repo.as_deref().unwrap_or("(none)")
                    ));
                    continue;
                };
                match github::fetch_issue(&repo_path, settings.gh.as_deref(), *number, until)
                    .map_err(|error| format!("could not fetch issue #{number}: {error}"))?
                {
                    Some(issue) => passes.push(Pass::Issue(to_values(&issue, &repo_path))),
                    None => notes.push(format!("issue #{number} is not open, skipped")),
                }
            }
            if items.len() > pr_gate::MAX_PASSES {
                notes.push(format!(
                    "a run goes through at most {} issues",
                    pr_gate::MAX_PASSES
                ));
            }
            Ok((passes, notes))
        }
        None => {
            let repos = candidate_repos(store, job_repo);
            if repos.is_empty() {
                return Err(
                    "no repository is available; add one with `sheprd-automate repo add`"
                        .to_owned(),
                );
            }
            let mut passes = Vec::new();
            for repo in repos {
                let remaining = pr_gate::MAX_PASSES.saturating_sub(passes.len());
                if remaining == 0 {
                    break;
                }
                let mut open = github::list_open_issues(
                    &repo,
                    settings.gh.as_deref(),
                    IssueSort::Importance,
                    until,
                )
                .map_err(|error| format!("could not list open issues: {error}"))?;
                github::filter_and_sort_issues(&mut open.issues, &[], &[], IssueSort::Importance);
                passes.extend(
                    open.issues
                        .iter()
                        .take(remaining)
                        .map(|issue| Pass::Issue(to_values(issue, &repo))),
                );
            }
            Ok((passes, notes))
        }
    }
}

pub(super) fn resolve_repos(
    store: &Store,
    job_repo: Option<&Path>,
    wanted: Option<&[ItemRef]>,
) -> Result<(Vec<Pass>, Vec<String>), String> {
    let mut notes = Vec::new();
    let paths: Vec<PathBuf> = match wanted {
        Some(items) => {
            let mut out = Vec::new();
            for item in items.iter().take(pr_gate::MAX_PASSES) {
                let ItemRef::Repo { path } = item else {
                    continue;
                };
                let p = Path::new(path);
                if p.is_dir() {
                    out.push(std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()));
                } else if let Some(resolved) = resolve_repo_hint(store, job_repo, Some(path)) {
                    out.push(resolved);
                } else {
                    notes.push(format!("repository not found, skipped: {path}"));
                }
            }
            if items.len() > pr_gate::MAX_PASSES {
                notes.push(format!(
                    "a run goes through at most {} repositories",
                    pr_gate::MAX_PASSES
                ));
            }
            out
        }
        None => candidate_repos(store, job_repo)
            .into_iter()
            .take(pr_gate::MAX_PASSES)
            .collect(),
    };
    let passes = paths
        .into_iter()
        .map(|path| {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let slug = github::repo_slug(&path)
                .map(|(owner, name)| format!("{owner}/{name}"))
                .unwrap_or_default();
            let default_branch = agents::git_default_branch(&path).unwrap_or_default();
            Pass::Repo(RepoValues {
                path: path.to_string_lossy().into_owned(),
                name,
                default_branch,
                slug,
            })
        })
        .collect();
    Ok((passes, notes))
}

pub(super) fn resolve_files(
    job_repo: Option<&Path>,
    wanted: Option<&[ItemRef]>,
) -> Result<(Vec<Pass>, Vec<String>), String> {
    let Some(items) = wanted else {
        return Ok((Vec::new(), Vec::new()));
    };
    let mut notes = Vec::new();
    let mut passes = Vec::new();
    for item in items.iter().take(pr_gate::MAX_PASSES) {
        let ItemRef::File { path } = item else {
            continue;
        };
        let raw = Path::new(path);
        if !raw.exists() {
            notes.push(format!("file not found, skipped: {path}"));
            continue;
        }
        let canon = std::fs::canonicalize(raw).unwrap_or_else(|_| raw.to_path_buf());
        let name = canon
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let dir_path = if canon.is_dir() {
            canon.as_path()
        } else {
            canon.parent().unwrap_or(canon.as_path())
        };
        let repo_path = spaces::repo_root_of(dir_path).or_else(|| job_repo.map(Path::to_path_buf));
        let rel_path = repo_path
            .as_deref()
            .and_then(|root| canon.strip_prefix(root).ok())
            .map(|rel| rel.to_string_lossy().into_owned())
            .unwrap_or_else(|| canon.to_string_lossy().into_owned());
        passes.push(Pass::File(FileValues {
            path: canon.to_string_lossy().into_owned(),
            rel_path,
            name,
            dir: dir_path.to_string_lossy().into_owned(),
            repo: repo_path
                .map(|r| r.to_string_lossy().into_owned())
                .unwrap_or_default(),
        }));
    }
    if items.len() > pr_gate::MAX_PASSES {
        notes.push(format!(
            "a run goes through at most {} files",
            pr_gate::MAX_PASSES
        ));
    }
    Ok((passes, notes))
}

/// Folds 1..=16 resolved passes into a single `Pass::Batch` with bounded tokens.
/// `repo` is `Some(root)` only when EVERY item has a repository and they all
/// share the same canonical root.
pub(super) fn fold_batch(kind: InputKind, passes: Vec<Pass>) -> Pass {
    const MAX_JSON_FIELD_BYTES: usize = 2 * 1024;
    let mut common_repo: Option<Option<PathBuf>> = None;
    let mut lines = Vec::with_capacity(passes.len());
    let mut ids = Vec::with_capacity(passes.len());
    let mut paths = Vec::with_capacity(passes.len());
    let mut json_items = Vec::with_capacity(passes.len());

    for pass in &passes {
        match pass.repo() {
            Some(repo) => {
                let canon = std::fs::canonicalize(&repo).unwrap_or(repo);
                match &common_repo {
                    None => common_repo = Some(Some(canon)),
                    Some(Some(prev)) if *prev == canon => {}
                    Some(_) => common_repo = Some(None),
                }
            }
            None => {
                // Any item without a repository clears the shared repo so
                // repo-only steps cannot run on a mixed batch.
                common_repo = Some(None);
            }
        }
        match pass {
            Pass::Space(s) => {
                lines.push(format!(
                    "- {} (branch: {}, path: {})",
                    s.name, s.branch, s.path
                ));
                ids.push(s.id.clone());
                if !s.path.is_empty() {
                    paths.push(s.path.clone());
                }
                if let Ok(v) = serde_json::to_value(s) {
                    json_items.push(v);
                }
            }
            Pass::Pane(p) => {
                lines.push(format!(
                    "- {} ({}, branch: {}, cwd: {})",
                    p.id, p.mode, p.branch, p.cwd
                ));
                ids.push(p.id.clone());
                if !p.cwd.is_empty() {
                    paths.push(p.cwd.clone());
                }
                if let Ok(v) = serde_json::to_value(p) {
                    json_items.push(v);
                }
            }
            Pass::Pr(pr) => {
                lines.push(format!(
                    "- #{} {} ({}, {})",
                    pr.number, pr.title, pr.branch, pr.url
                ));
                ids.push(pr.number.to_string());
                if !pr.repo.is_empty() {
                    paths.push(pr.repo.clone());
                }
                if let Ok(v) = serde_json::to_value(pr) {
                    json_items.push(v);
                }
            }
            Pass::Issue(issue) => {
                lines.push(format!(
                    "- #{} {} ({})",
                    issue.number, issue.title, issue.url
                ));
                ids.push(issue.number.to_string());
                if !issue.repo.is_empty() {
                    paths.push(issue.repo.clone());
                }
                let mut bounded = issue.clone();
                bounded.body = truncate_bytes(bounded.body, MAX_JSON_FIELD_BYTES);
                if let Ok(v) = serde_json::to_value(&bounded) {
                    json_items.push(v);
                }
            }
            Pass::Repo(repo) => {
                lines.push(format!("- {} ({})", repo.name, repo.path));
                ids.push(repo.name.clone());
                paths.push(repo.path.clone());
                if let Ok(v) = serde_json::to_value(repo) {
                    json_items.push(v);
                }
            }
            Pass::File(file) => {
                lines.push(format!("- {} ({})", file.rel_path, file.path));
                ids.push(file.rel_path.clone());
                paths.push(file.path.clone());
                if let Ok(v) = serde_json::to_value(file) {
                    json_items.push(v);
                }
            }
            Pass::Once | Pass::Batch { .. } => {}
        }
    }

    let values = BatchValues {
        count: passes.len(),
        kind: kind.name().to_owned(),
        items: truncate_bytes(lines.join("\n"), MAX_BATCH_BYTES),
        ids: truncate_bytes(ids.join("\n"), MAX_BATCH_BYTES),
        paths: truncate_bytes(paths.join("\n"), MAX_BATCH_BYTES),
        json: encode_bounded_json_array(&json_items, MAX_BATCH_BYTES),
    };
    Pass::Batch {
        values,
        repo: common_repo.flatten(),
    }
}

/// Serializes as many items as fit inside `max_bytes` while always producing a
/// syntactically valid JSON array (`[...]`).
fn encode_bounded_json_array(items: &[serde_json::Value], max_bytes: usize) -> String {
    let mut out = String::from("[");
    for item in items {
        let Ok(encoded) = serde_json::to_string(item) else {
            continue;
        };
        let sep = usize::from(out.len() > 1);
        // Reserve 1 byte for the closing `]`.
        if out.len() + sep + encoded.len() + 1 > max_bytes {
            break;
        }
        if sep == 1 {
            out.push(',');
        }
        out.push_str(&encoded);
    }
    out.push(']');
    out
}

fn truncate_bytes(mut text: String, max: usize) -> String {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    text
}
