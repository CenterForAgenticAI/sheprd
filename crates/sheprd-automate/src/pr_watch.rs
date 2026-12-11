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
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

/// What GitHub answered about each repository asked about.
pub type Answers = Vec<(PathBuf, Result<Looked, github::Error>)>;

/// The open pull requests of one repository, with the agent working on each.
#[derive(Debug)]
pub struct Looked {
    pub repo: PathBuf,
    /// `owner/repo`.
    pub slug: String,
    pub prs: Vec<Found>,
}

#[derive(Debug)]
pub struct Found {
    pub pr: PullRequest,
    /// The pane of its opened agent, when agents were asked for.
    pub pane: Option<String>,
}

impl Looked {
    /// Those in the state `on`, never a fork's: anyone can open one, and
    /// what it says would reach an agent with nobody looking.
    pub fn in_state(&self, on: PrEvent) -> impl Iterator<Item = &Found> {
        self.prs
            .iter()
            .filter(move |found| found.pr.is_same_repository() && github::happened(&found.pr, on))
    }

    /// What a run's input says of `found`.
    pub fn item(&self, found: &Found) -> ItemRef {
        ItemRef::Pr {
            repo: Some(self.repo.to_string_lossy().into_owned()),
            number: Some(found.pr.number),
            pane: found.pane.clone(),
        }
    }
}

impl Found {
    pub fn within(&self, prs: PrScope) -> bool {
        match prs {
            PrScope::WithAgent => self.pane.is_some(),
            PrScope::All => true,
        }
    }
}

/// Reads the open pull requests of each of `repos`, once for checkouts of
/// the same one, and each repository's answer apart from the others'.
/// `with_agents` also finds the agent opened on each, else every `pane` is
/// `None`.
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
    let mut seen = HashSet::new();
    let mut answers = Vec::new();
    for repo in repos {
        if let Ok((owner, name)) = github::repo_slug(repo)
            && !seen.insert(format!("{owner}/{name}").to_ascii_lowercase())
        {
            continue;
        }
        let answer = github::list_pr_states(repo, gh, until).map(|(slug, prs)| {
            let common = agents::git_common_dir(repo);
            let prs = prs
                .into_iter()
                .map(|pr| Found {
                    pane: agents::find_agent_for_pr(&open, &pr, &slug, common.as_deref())
                        .map(|agent| agent.pane.clone()),
                    pr,
                })
                .collect();
            Looked {
                repo: repo.clone(),
                slug,
                prs,
            }
        });
        answers.push((repo.clone(), answer));
    }
    Ok(answers)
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
    for (_, answer) in look(repos, gh, drive, prs == PrScope::WithAgent, until)? {
        let looked = answer?;
        items.extend(
            looked
                .in_state(on)
                .filter(|found| found.within(prs))
                .map(|found| looked.item(found)),
        );
    }
    Ok(items)
}
