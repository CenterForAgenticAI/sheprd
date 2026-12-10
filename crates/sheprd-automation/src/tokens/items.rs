//! Field tables and runtime value structs for every automation input kind
//! (`space`, `pane`, `pr`, `issue`, `repo`, `file`) and `batch = true`.
//! All untrusted item fields reach `sh` commands strictly through quoted
//! `SHEPRD_*` environment variables.

use crate::report::InputKind;
use serde::Serialize;

/// The `fire.pr` fields of a `pr` action/trigger and their tokens.
pub const PR_FIELDS: &[(&str, &str)] = &[
    ("number", "{pr_number}"),
    ("title", "{pr_title}"),
    ("url", "{pr_url}"),
    ("branch", "{pr_branch}"),
    ("base", "{pr_base}"),
    ("head_sha", "{pr_head_sha}"),
    ("repo", "{pr_repo}"),
    ("agent", "{pr_agent}"),
    ("failed_checks", "{failed_checks}"),
    ("greptile_score", "{greptile_score}"),
];

/// The `fire.space` fields of a `space` action/trigger and their tokens.
pub const SPACE_FIELDS: &[(&str, &str)] = &[
    ("id", "{space_id}"),
    ("name", "{space_name}"),
    ("path", "{space_path}"),
    ("branch", "{space_branch}"),
    ("repo", "{space_repo}"),
    ("keeper", "{space_keeper}"),
    ("head", "{space_head}"),
    ("head_short", "{space_head_short}"),
    ("subject", "{space_subject}"),
    ("since", "{space_since}"),
];

/// The `fire.pane` fields of a `pane` action/trigger and their tokens.
pub const PANE_FIELDS: &[(&str, &str)] = &[
    ("id", "{pane_id}"),
    ("title", "{pane_title}"),
    ("cwd", "{pane_cwd}"),
    ("branch", "{pane_branch}"),
    ("agent", "{pane_agent}"),
    ("mode", "{pane_mode}"),
    ("space_id", "{pane_space_id}"),
    ("repo", "{pane_repo}"),
];

/// The `fire.issue` fields of an `issue` action/trigger and their tokens.
pub const ISSUE_FIELDS: &[(&str, &str)] = &[
    ("number", "{issue_number}"),
    ("title", "{issue_title}"),
    ("body", "{issue_body}"),
    ("url", "{issue_url}"),
    ("labels", "{issue_labels}"),
    ("repo", "{issue_repo}"),
];

/// The `fire.repo` fields of a `repo` action/trigger and their tokens.
pub const REPO_FIELDS: &[(&str, &str)] = &[
    ("path", "{repo_path}"),
    ("name", "{repo_name}"),
    ("default_branch", "{repo_default_branch}"),
    ("slug", "{repo_slug}"),
];

/// The `fire.file` fields of a `file` action/trigger and their tokens.
pub const FILE_FIELDS: &[(&str, &str)] = &[
    ("path", "{file_path}"),
    ("rel_path", "{file_rel_path}"),
    ("name", "{file_name}"),
    ("dir", "{file_dir}"),
    ("repo", "{file_repo}"),
];

/// The `fire.batch` fields of a `batch = true` action/trigger and their tokens.
pub const BATCH_FIELDS: &[(&str, &str)] = &[
    ("count", "{batch_count}"),
    ("kind", "{batch_kind}"),
    ("items", "{batch_items}"),
    ("ids", "{batch_ids}"),
    ("paths", "{batch_paths}"),
    ("json", "{batch_json}"),
];

/// Tokens whose resolved values are guaranteed safe ASCII (`count` digits,
/// `kind` kebab-case) and may be written directly into a shell command.
pub const SAFE_BATCH_TOKENS: &[&str] = &["{batch_count}", "{batch_kind}"];

/// The `fire` table key and token fields for one input kind (non-batch).
pub fn fields_for(kind: InputKind) -> (&'static str, &'static [(&'static str, &'static str)]) {
    match kind {
        InputKind::File => ("file", FILE_FIELDS),
        InputKind::Issue => ("issue", ISSUE_FIELDS),
        InputKind::Pane => ("pane", PANE_FIELDS),
        InputKind::Pr => ("pr", PR_FIELDS),
        InputKind::Repo => ("repo", REPO_FIELDS),
        InputKind::Space => ("space", SPACE_FIELDS),
    }
}

/// Every untrusted item or batch token that must travel to `sh` via env vars.
pub(super) fn contains_untrusted_item_token(command: &str) -> bool {
    PR_FIELDS
        .iter()
        .chain(SPACE_FIELDS)
        .chain(PANE_FIELDS)
        .chain(ISSUE_FIELDS)
        .chain(REPO_FIELDS)
        .chain(FILE_FIELDS)
        .chain(BATCH_FIELDS)
        .filter(|(_, token)| !SAFE_BATCH_TOKENS.contains(token))
        .any(|(_, token)| command.contains(token))
}

/// The space (Herdr 1 workspace or Herdr 2 checkout) one pass is on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SpaceValues {
    pub id: String,
    pub name: String,
    /// Its checkout; empty when it has none.
    pub path: String,
    pub branch: String,
    /// Its repository root (git common dir parent); empty when not in Git.
    pub repo: String,
    /// `"herdr1"` or `"herdr-core"`.
    pub keeper: String,
    /// The commit its checkout is on (the upstream's for `on = "push"`);
    /// empty outside Git or on an unborn branch.
    pub head: String,
    /// The first line of `head`'s message (untrusted).
    pub subject: String,
    /// Where a review of `head` starts: the commit an `on_commit` trigger last
    /// fired on in this space, else `head`'s first parent; empty for a root.
    pub since: String,
}

/// The first 7 characters of a commit id, as Git abbreviates it by default.
pub fn short_sha(sha: &str) -> &str {
    sha.get(..7).unwrap_or(sha)
}

impl SpaceValues {
    pub(super) fn get(&self, token: &str) -> Option<String> {
        Some(match token {
            "{space_id}" => self.id.clone(),
            "{space_name}" => self.name.clone(),
            "{space_path}" => self.path.clone(),
            "{space_branch}" => self.branch.clone(),
            "{space_repo}" => self.repo.clone(),
            "{space_keeper}" => self.keeper.clone(),
            "{space_head}" => self.head.clone(),
            "{space_head_short}" => short_sha(&self.head).to_owned(),
            "{space_subject}" => self.subject.clone(),
            "{space_since}" => self.since.clone(),
            _ => return None,
        })
    }
}

/// The pane (terminal or native chat) one pass is on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PaneValues {
    pub id: String,
    pub title: String,
    pub cwd: String,
    pub branch: String,
    pub agent: String,
    /// `"chat"` or `"terminal"`.
    pub mode: String,
    pub space_id: String,
    pub repo: String,
}

impl PaneValues {
    pub(super) fn get(&self, token: &str) -> Option<String> {
        Some(match token {
            "{pane_id}" => self.id.clone(),
            "{pane_title}" => self.title.clone(),
            "{pane_cwd}" => self.cwd.clone(),
            "{pane_branch}" => self.branch.clone(),
            "{pane_agent}" => self.agent.clone(),
            "{pane_mode}" => self.mode.clone(),
            "{pane_space_id}" => self.space_id.clone(),
            "{pane_repo}" => self.repo.clone(),
            _ => return None,
        })
    }
}

/// The pull request one pass is on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PrValues {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub branch: String,
    pub base: String,
    pub head_sha: String,
    /// Repository root path or `owner/repo` slug.
    pub repo: String,
    /// The pane of the agent working on it; empty when none is open.
    pub agent: String,
    /// Comma-separated, or `none`.
    pub failed_checks: String,
    /// `N/5`, or `unknown`.
    pub greptile_score: String,
}

impl PrValues {
    pub(super) fn get(&self, token: &str) -> Option<String> {
        Some(match token {
            "{pr_number}" => self.number.to_string(),
            "{pr_title}" => self.title.clone(),
            "{pr_url}" => self.url.clone(),
            "{pr_branch}" => self.branch.clone(),
            "{pr_base}" => self.base.clone(),
            "{pr_head_sha}" => self.head_sha.clone(),
            "{pr_repo}" => self.repo.clone(),
            "{pr_agent}" => self.agent.clone(),
            "{failed_checks}" => self.failed_checks.clone(),
            "{greptile_score}" => self.greptile_score.clone(),
            _ => return None,
        })
    }
}

/// The issue one pass is on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct IssueValues {
    pub number: u64,
    pub title: String,
    pub body: String,
    pub url: String,
    /// Comma-separated label names.
    pub labels: String,
    pub repo: String,
}

impl IssueValues {
    pub(super) fn get(&self, token: &str) -> Option<String> {
        Some(match token {
            "{issue_number}" => self.number.to_string(),
            "{issue_title}" => self.title.clone(),
            "{issue_body}" => self.body.clone(),
            "{issue_url}" => self.url.clone(),
            "{issue_labels}" => self.labels.clone(),
            "{issue_repo}" => self.repo.clone(),
            _ => return None,
        })
    }
}

/// The repository one pass is on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct RepoValues {
    pub path: String,
    pub name: String,
    pub default_branch: String,
    pub slug: String,
}

impl RepoValues {
    pub(super) fn get(&self, token: &str) -> Option<String> {
        Some(match token {
            "{repo_path}" => self.path.clone(),
            "{repo_name}" => self.name.clone(),
            "{repo_default_branch}" => self.default_branch.clone(),
            "{repo_slug}" => self.slug.clone(),
            _ => return None,
        })
    }
}

/// The file one pass is on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct FileValues {
    pub path: String,
    pub rel_path: String,
    pub name: String,
    pub dir: String,
    pub repo: String,
}

impl FileValues {
    pub(super) fn get(&self, token: &str) -> Option<String> {
        Some(match token {
            "{file_path}" => self.path.clone(),
            "{file_rel_path}" => self.rel_path.clone(),
            "{file_name}" => self.name.clone(),
            "{file_dir}" => self.dir.clone(),
            "{file_repo}" => self.repo.clone(),
            _ => return None,
        })
    }
}

/// Summary tokens for a `batch = true` pass across 1..=16 items.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct BatchValues {
    pub count: usize,
    pub kind: String,
    pub items: String,
    pub ids: String,
    pub paths: String,
    pub json: String,
}

impl BatchValues {
    pub(super) fn get(&self, token: &str) -> Option<String> {
        Some(match token {
            "{batch_count}" => self.count.to_string(),
            "{batch_kind}" => self.kind.clone(),
            "{batch_items}" => self.items.clone(),
            "{batch_ids}" => self.ids.clone(),
            "{batch_paths}" => self.paths.clone(),
            "{batch_json}" => self.json.clone(),
            _ => return None,
        })
    }
}
