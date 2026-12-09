//! What keeps the listed projects from syncing, grouped by what fixes it:
//! four repositories the GitHub App is not installed on are one problem with
//! one Install button, not four paragraphs. The header's problems chip lists
//! the groups; only what needs the person now gets a banner (`banners`).

use super::{
    OrchestratorView,
    inbox::{failure_text, led_by, provider_name},
    look::{RED, YELLOW},
};
use crate::{
    i18n::{Localize, fl},
    orchestrator::{Access, Error, Provider, SourceKey, SyncState},
};
use std::collections::HashSet;

/// What a problem is, as far as fixing it goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// Shared data from a newer Sheprd: read-only until updated.
    ReadOnly,
    /// Azure DevOps has no token for it; the others sign in from their chip.
    AzureSignIn,
    /// The GitHub App sign-in is not installed on the repository's owner.
    AppNotInstalled,
    /// The GitHub sign-in cannot see the repository.
    Hidden,
    /// Beads' Dolt server is not running.
    DoltDown,
    BeadsMissing,
    /// The computer the project is on did not answer.
    Unreachable,
    /// A source with more items than one sync reads.
    Capped,
    /// Anything else, by the first line of its own words.
    Other(String),
}

/// What a problem's button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fix {
    SignIn(Provider),
    StartDolt,
    Retry,
}

/// One project's problem.
#[derive(Clone, Debug)]
pub(super) struct Problem {
    pub(super) kind: Kind,
    pub(super) hue: usize,
    /// The project's name, which two projects may share.
    pub(super) project: String,
    /// What it concerns: the repository's key, which tells projects apart,
    /// and the source, if it is one source's.
    pub(super) at: (String, Option<SourceKey>),
    /// The full message, led by the project, for Copy details.
    pub(super) text: String,
}

/// Problems that one fix answers.
#[derive(Debug)]
pub(super) struct Group {
    pub(super) kind: Kind,
    pub(super) hue: usize,
    /// The projects' names, one per project even when two share a name.
    pub(super) projects: Vec<String>,
    /// The projects' repository keys, which tell them apart.
    keys: Vec<String>,
    /// The Beads sources a Start Dolt button starts, by repository key.
    pub(super) sources: Vec<(String, SourceKey)>,
}

/// A problem as seen or dismissed: where it is, and what it said there.
pub(super) type ProblemId = (String, Option<SourceKey>, String);

/// Which problems were seen in the problems list, which banners were
/// dismissed, and what synced, so a problem there later is new. What syncs
/// again forgets that its old problem was seen or dismissed, so the same
/// failure returning shows again.
#[derive(Default)]
pub(super) struct ProblemState {
    /// Each problem as it was when the list was last opened.
    pub(super) seen: HashSet<ProblemId>,
    pub(super) dismissed: HashSet<ProblemId>,
    healthy: HashSet<(String, Option<SourceKey>)>,
}

impl Problem {
    pub(super) fn id(&self) -> ProblemId {
        (self.at.0.clone(), self.at.1.clone(), self.text.clone())
    }
}

impl Kind {
    /// What `error`, from reading `provider`, is.
    fn of(error: &Error, provider: Option<Provider>) -> Self {
        match error {
            Error::Github(error) => match error.as_ref() {
                sheprd_github::Error::RepositoryHidden {
                    app_token: true, ..
                } => return Self::AppNotInstalled,
                sheprd_github::Error::RepositoryHidden { .. } => return Self::Hidden,
                _ => {}
            },
            Error::BeadsMissing => return Self::BeadsMissing,
            Error::Script { source, .. } if source.host_unreached() => return Self::Unreachable,
            error if crate::orchestrator::beads::dolt_down(error) => return Self::DoltDown,
            _ => {}
        }
        let text = reason(error);
        let text = match provider {
            Some(provider) => led_by(provider, text),
            None => text,
        };
        Self::Other(first_line(&text))
    }

    pub(super) fn fix(&self) -> Option<Fix> {
        match self {
            Self::AzureSignIn => Some(Fix::SignIn(Provider::Azure)),
            Self::AppNotInstalled | Self::Hidden => Some(Fix::SignIn(Provider::Github)),
            Self::DoltDown => Some(Fix::StartDolt),
            Self::Unreachable | Self::Other(_) => Some(Fix::Retry),
            Self::ReadOnly | Self::BeadsMissing | Self::Capped => None,
        }
    }

    /// Whether it needs the person now, so it shows as a banner.
    pub(super) fn urgent(&self) -> bool {
        *self == Self::AzureSignIn
    }
}

impl Group {
    /// The group in the person's words, naming its projects.
    pub(super) fn title(&self) -> String {
        let projects = names(&self.projects);
        let count = self.projects.len();
        let projects = projects.as_str();
        match &self.kind {
            Kind::ReadOnly => fl!("orchestrator-problem-read-only", projects = projects),
            Kind::AzureSignIn => fl!("orchestrator-problem-azure", projects = projects),
            Kind::AppNotInstalled => fl!("orchestrator-problem-app", projects = projects),
            Kind::Hidden => fl!("orchestrator-problem-hidden", projects = projects),
            Kind::DoltDown => fl!("orchestrator-problem-dolt", projects = projects),
            Kind::BeadsMissing => fl!("orchestrator-problem-beads-missing", projects = projects),
            Kind::Unreachable => fl!(
                "orchestrator-problem-unreachable",
                projects = projects,
                count = count
            ),
            Kind::Capped => fl!("orchestrator-problem-capped", projects = projects),
            Kind::Other(text) => fl!(
                "orchestrator-banner-of",
                project = projects,
                text = text.as_str()
            ),
        }
    }
}

impl OrchestratorView {
    /// Every problem the listed projects have, each once.
    pub(super) fn problems(&self) -> Vec<Problem> {
        let mut problems: Vec<Problem> = Vec::new();
        let named = self.projects_named().count() > 1;
        for repo in self.projects_named() {
            let project = repo.name();
            let snapshot = &repo.snapshot;
            let mut push = |kind: Kind, hue, source: Option<&SourceKey>, text: String| {
                // One project's sources failing alike are one problem.
                let at = (repo.key.clone(), source.cloned());
                if problems
                    .iter()
                    .any(|seen| seen.kind == kind && seen.at.0 == repo.key)
                {
                    return;
                }
                let text = if named {
                    fl!(
                        "orchestrator-banner-of",
                        project = project.as_str(),
                        text = text
                    )
                } else {
                    text
                };
                problems.push(Problem {
                    kind,
                    hue,
                    project: project.clone(),
                    at,
                    text,
                });
            };
            if let Some(Access::ReadOnly { found }) = snapshot.access {
                let text = fl!(
                    "orchestrator-newer-schema",
                    found = found,
                    known = crate::orchestrator::SCHEMA_VERSION
                );
                push(Kind::ReadOnly, RED, None, text);
            }
            if let Some(error) = &snapshot.error {
                push(Kind::of(error, None), RED, None, error.localize());
            }
            for status in &snapshot.sources {
                let provider = status.key.provider;
                let (kind, hue, text) = match &status.state {
                    SyncState::SignIn if provider == Provider::Azure => (
                        Kind::AzureSignIn,
                        YELLOW,
                        fl!(
                            "azure-devops-menu-connect-banner",
                            repository = status.key.repository.as_str()
                        ),
                    ),
                    SyncState::Failed(error) => (
                        Kind::of(error, Some(provider)),
                        RED,
                        failure_text(provider, error.as_ref()),
                    ),
                    SyncState::Capped { count } => (
                        Kind::Capped,
                        YELLOW,
                        fl!(
                            "orchestrator-capped",
                            source = provider_name(provider),
                            count = *count
                        ),
                    ),
                    _ => continue,
                };
                push(kind, hue, Some(&status.key), text);
            }
        }
        problems
    }

    /// The problems by what fixes them, the most pressing first.
    pub(super) fn problem_groups(&self, problems: &[Problem]) -> Vec<Group> {
        let mut groups: Vec<Group> = Vec::new();
        for problem in problems {
            let index = match groups.iter().position(|group| group.kind == problem.kind) {
                Some(index) => index,
                None => {
                    groups.push(Group {
                        kind: problem.kind.clone(),
                        hue: problem.hue,
                        projects: Vec::new(),
                        keys: Vec::new(),
                        sources: Vec::new(),
                    });
                    groups.len() - 1
                }
            };
            let group = &mut groups[index];
            if !group.keys.contains(&problem.at.0) {
                group.keys.push(problem.at.0.clone());
                group.projects.push(problem.project.clone());
            }
            if let (Kind::DoltDown, (repo, Some(source))) = (&problem.kind, &problem.at) {
                group.sources.push((repo.clone(), source.clone()));
            }
        }
        groups.sort_by_key(|group| (group.hue != RED, group.kind.fix().is_none()));
        groups
    }

    /// The problems that are new: from what synced earlier while the view
    /// was open, not dismissed since. A problem the view opened on is
    /// already known, and stays in the problems list.
    pub(super) fn fresh_problems<'a>(&self, problems: &'a [Problem]) -> Vec<&'a Problem> {
        let state = &self.problem_state;
        problems
            .iter()
            .filter(|problem| {
                !problem.kind.urgent()
                    && problem.hue == RED
                    && state.healthy.contains(&problem.at)
                    && !state.dismissed.contains(&problem.id())
                    && !state.seen.contains(&problem.id())
            })
            .collect()
    }

    /// Notes what reads cleanly now, after the workers reported, and
    /// forgets that its old problems were seen or dismissed. One still
    /// listed there, such as read-only shared data, is kept.
    pub(super) fn note_healthy(&mut self) {
        let mut now = HashSet::new();
        for repo in &self.repos {
            let snapshot = &repo.snapshot;
            if snapshot.repo_reached && snapshot.repo.is_some() && snapshot.error.is_none() {
                now.insert((repo.key.clone(), None));
            }
            for status in &snapshot.sources {
                if matches!(status.state, SyncState::Synced { .. }) {
                    now.insert((repo.key.clone(), Some(status.key.clone())));
                }
            }
        }
        let current: HashSet<ProblemId> = self.problems().iter().map(Problem::id).collect();
        let state = &mut self.problem_state;
        let recovered =
            |id: &ProblemId| !current.contains(id) && now.contains(&(id.0.clone(), id.1.clone()));
        state.seen.retain(|id| !recovered(id));
        state.dismissed.retain(|id| !recovered(id));
        state.healthy.extend(now);
    }

    /// Starts each Dolt server in `sources` from its own checkout's worker.
    pub(super) fn start_dolt(&mut self, sources: &[(String, SourceKey)]) {
        for (key, source) in sources {
            let action = crate::orchestrator::Action::StartDolt {
                source: source.clone(),
            };
            let taken = self
                .repos
                .iter()
                .find(|repo| repo.key == *key)
                .and_then(|repo| repo.service.as_ref())
                .is_some_and(|service| service.act(action));
            if !taken {
                self.notice = Some(crate::orchestrator::Notice {
                    outcome: Err(std::sync::Arc::new(Error::Busy)),
                    dispatch: false,
                });
            }
        }
    }
}

/// `error` in words, with what a failed script said in place of its exit
/// status and output: "Reading Beads failed: permission denied" rather
/// than the status, then `Error:`, then the same words.
fn reason(error: &Error) -> String {
    let text = error.localize();
    if let Error::Script {
        source: source @ sheprd_client::Error::ScriptExit { stderr, .. },
        ..
    } = error
    {
        let said = first_line(stderr);
        let said = said.strip_prefix("Error: ").unwrap_or(&said); // i18n: data
        if !said.is_empty() {
            return text.replacen(&source.localize(), said, 1);
        }
    }
    text
}

/// The projects as a list, the first few named and the rest counted.
fn names(projects: &[String]) -> String {
    const NAMED: usize = 4;
    let shown = projects[..projects.len().min(NAMED)].join(", "); // i18n: data
    match projects.len().checked_sub(NAMED) {
        Some(more) if more > 0 => fl!("orchestrator-problem-more", names = shown, count = more),
        _ => shown,
    }
}

/// A message's first line that says anything, so a long error reads as one.
pub(super) fn first_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .to_string()
}
