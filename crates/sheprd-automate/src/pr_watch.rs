//! `sheprd.on_pr`: asking GitHub where the open pull requests of a set of
//! repositories stand, and which of them are in the state a trigger names.

use crate::{
    agents,
    drive::Drive,
    github::{self, PullRequest},
    steps::Error,
};
use sheprd_automation::{PrEvent, PrScope, report::ItemRef};
use sheprd_core_client::agent::Until;
use std::path::{Path, PathBuf};

/// The answer about each GitHub repository, with every checkout asked about
/// that is one of it.
pub type Answers = Vec<(Vec<PathBuf>, Result<Looked, github::Error>)>;

/// The open pull requests of one repository.
#[derive(Debug)]
pub struct Looked {
    /// `owner/repo`.
    pub slug: String,
    pub prs: Vec<Found>,
}

#[derive(Debug)]
pub struct Found {
    pub pr: PullRequest,
    /// The pane of the agent opened on it in each checkout that has one,
    /// when agents were asked for. Two clones each have their own.
    panes: Vec<(PathBuf, String)>,
}

impl Looked {
    /// Those in the state `on`, never a fork's: anyone can open one, and
    /// what it says would reach an agent with nobody looking.
    pub fn in_state(&self, on: PrEvent) -> impl Iterator<Item = &Found> {
        self.prs
            .iter()
            .filter(move |found| found.pr.is_same_repository() && github::happened(&found.pr, on))
    }
}

impl Found {
    /// What a run's input says of it for a trigger that watches `prs` in the
    /// checkouts `repos`; `None` when the trigger does not watch it.
    pub fn item(&self, repos: &[&PathBuf], prs: PrScope) -> Option<ItemRef> {
        let agent = self.panes.iter().find(|(repo, _)| repos.contains(&repo));
        let repo = match (agent, prs) {
            (Some((repo, _)), _) => repo,
            (None, PrScope::All) => repos.first()?,
            (None, PrScope::WithAgent) => return None,
        };
        Some(ItemRef::Pr {
            repo: Some(repo.to_string_lossy().into_owned()),
            number: Some(self.pr.number),
            pane: agent.map(|(_, pane)| pane.clone()),
        })
    }
}

/// Reads the open pull requests of `repos`, once for checkouts of the same
/// repository, and each answer apart from the others'. `with_agents` also
/// finds the agents opened on each.
pub fn look(
    repos: &[PathBuf],
    gh: Option<&Path>,
    drive: &Drive,
    with_agents: bool,
    until: Until<'_>,
) -> Result<Answers, Error> {
    let open = if with_agents && !repos.is_empty() {
        agents::discover_open_agents(drive, until)?
    } else {
        Vec::new()
    };
    let mut groups = Vec::<(Option<String>, Vec<PathBuf>)>::new();
    for repo in repos {
        let slug = github::repo_slug(repo)
            .ok()
            .map(|(owner, name)| format!("{owner}/{name}").to_ascii_lowercase());
        match groups
            .iter_mut()
            .find(|(known, _)| slug.is_some() && *known == slug)
        {
            Some((_, checkouts)) => checkouts.push(repo.clone()),
            None => groups.push((slug, vec![repo.clone()])),
        }
    }
    Ok(groups
        .into_iter()
        .filter_map(|(_, checkouts)| {
            let answer = github::list_pr_states(checkouts.first()?, gh, until);
            let answer = answer.map(|(slug, prs)| {
                let commons = checkouts
                    .iter()
                    .map(|repo| (repo, agents::git_common_dir(repo)))
                    .collect::<Vec<_>>();
                let prs = prs
                    .into_iter()
                    .map(|pr| Found {
                        panes: commons
                            .iter()
                            .filter_map(|(repo, common)| {
                                agents::find_agent_for_pr(&open, &pr, &slug, common.as_deref())
                                    .map(|agent| ((*repo).clone(), agent.pane.clone()))
                            })
                            .collect(),
                        pr,
                    })
                    .collect();
                Looked { slug, prs }
            });
            Some((checkouts, answer))
        })
        .collect())
}

/// The pull requests of `repos` in the state `on` now, for a run started by
/// hand with none selected.
pub fn matching(
    repos: &[PathBuf],
    gh: Option<&Path>,
    drive: &Drive,
    on: PrEvent,
    prs: PrScope,
    until: Until<'_>,
) -> Result<Vec<ItemRef>, Error> {
    let mut items = Vec::new();
    for (checkouts, answer) in look(repos, gh, drive, prs == PrScope::WithAgent, until)? {
        let looked = answer?;
        let checkouts = checkouts.iter().collect::<Vec<_>>();
        items.extend(
            looked
                .in_state(on)
                .filter_map(|found| found.item(&checkouts, prs)),
        );
    }
    Ok(items)
}
