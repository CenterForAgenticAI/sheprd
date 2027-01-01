//! What each host should get: everything this computer has, as its survey
//! found it, minus what the host has already. Pure, so the choices the
//! window offers are tested without a host.

use crate::cloud_setup::Agent;
use crate::host_setup::{
    recipe,
    survey::{RepoState, Survey},
};
use sheprd_remote::teleport::remote::RemoteId;

/// A repository, by its folder under the home folder and its `origin`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Repo {
    pub(crate) path: String,
    pub(crate) url: String,
}

/// What every host should have, read from this computer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Wanted {
    pub(crate) agents: Vec<Agent>,
    pub(crate) repos: Vec<Repo>,
}

impl Wanted {
    /// This computer's agents and repositories. Repositories whose remote
    /// names a folder on this computer are left out: no other host can
    /// clone them. A remote's credentials never leave this computer: the
    /// hosts clone it as [`without_credentials`] writes it.
    pub(crate) fn from_local(survey: &Survey) -> Self {
        let agents = Agent::ALL
            .iter()
            .copied()
            .filter(|agent| survey.agents.contains(agent))
            .collect();
        let mut repos: Vec<Repo> = survey
            .found
            .iter()
            .filter(|repo| RemoteId::parse(&repo.url).is_some())
            .map(|repo| Repo {
                path: repo.path.clone(),
                url: without_credentials(&repo.url),
            })
            .collect();
        repos.sort_by(|a, b| a.path.cmp(&b.path));
        repos.dedup_by(|a, b| a.path == b.path);
        Self { agents, repos }
    }
}

/// `url` without a password or token: an HTTP remote loses its whole user
/// part (`https://TOKEN@host/…` carries a token as the user), another
/// scheme its password. An `scp`-style `git@host:path` names only a user.
pub(crate) fn without_credentials(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_owned();
    };
    let authority_end = rest.find('/').unwrap_or(rest.len());
    let (authority, path) = rest.split_at(authority_end);
    let Some((user, host)) = authority.rsplit_once('@') else {
        return url.to_owned();
    };
    let http = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
    match user.split_once(':') {
        _ if http => format!("{scheme}://{host}{path}"),
        Some((name, _password)) => format!("{scheme}://{name}@{host}{path}"),
        None => url.to_owned(),
    }
}

/// One thing a host can be given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    Suite,
    /// herdr-core, the terminal server.
    Core,
    /// `sheprd-acp`, which chats on the host run.
    Chats,
    Agent(Agent),
    /// By index into [`Wanted::repos`].
    Repo(usize),
}

/// How an item gets onto a host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Method {
    /// The release's pinned, checked build: herdr-core.
    Pinned,
    SignedSuite,
    /// This app's own build, or the release's for the host: `sheprd-acp`.
    Bundled,
    Mise,
    /// The agent's own installer.
    Installer,
    Npm,
    /// `git clone` of the repository's remote.
    Clone,
}

/// Why an item cannot be installed on a host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Need {
    Curl,
    NodeOrMise,
    Git,
    /// The folder holds something else: another repository, or files.
    Folder,
}

/// Where an item stands on a host before anything runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cell {
    Have,
    Install(Method),
    Blocked(Need),
}

/// Every item `wanted` names, and where it stands on the host `survey`
/// describes, in the window's order: herdr-core, chats, agents, repos.
pub(crate) fn plan(wanted: &Wanted, survey: &Survey) -> Vec<(Item, Cell)> {
    let mut cells = Vec::new();
    let suite = crate::host_build::Platform::parse(&survey.system)
        .ok()
        .filter(|_| survey.missing_suite);
    if suite.is_some() {
        cells.push((Item::Suite, Cell::Install(Method::SignedSuite)));
    }
    // A Linux host can run the standalone tools even when it lacks the
    // desktop runtime or a package extractor.
    if suite.is_none_or(|platform| platform.os == "linux") {
        cells.push((
            Item::Core,
            if survey.core {
                Cell::Have
            } else if survey.tools.curl {
                Cell::Install(Method::Pinned)
            } else {
                Cell::Blocked(Need::Curl)
            },
        ));
        cells.push((
            Item::Chats,
            if survey.chats {
                Cell::Have
            } else {
                Cell::Install(Method::Bundled)
            },
        ));
    }
    for agent in &wanted.agents {
        let cell = if survey.agents.contains(agent) {
            Cell::Have
        } else {
            match recipe::method(*agent, survey.tools) {
                Ok(method) => Cell::Install(method),
                Err(need) => Cell::Blocked(need),
            }
        };
        cells.push((Item::Agent(*agent), cell));
    }
    for (index, repo) in wanted.repos.iter().enumerate() {
        let state = survey
            .repos
            .iter()
            .find(|(known, _)| *known == index)
            .map(|(_, state)| state);
        let cell = match state {
            Some(RepoState::Present { url }) if same_remote(url.as_deref(), &repo.url) => {
                Cell::Have
            }
            Some(RepoState::Present { .. } | RepoState::Occupied) => Cell::Blocked(Need::Folder),
            Some(RepoState::Missing) | None if survey.tools.git => Cell::Install(Method::Clone),
            Some(RepoState::Missing) | None => Cell::Blocked(Need::Git),
        };
        cells.push((Item::Repo(index), cell));
    }
    cells
}

/// Whether two remotes name the same repository, however each is written.
fn same_remote(found: Option<&str>, wanted: &str) -> bool {
    match (found.and_then(RemoteId::parse), RemoteId::parse(wanted)) {
        (Some(found), Some(wanted)) => found == wanted,
        _ => false,
    }
}

/// The agents a host still needs a sign-in for once `installed` are on
/// it: each wanted agent it has or got, without a sign-in.
pub(crate) fn sign_ins(wanted: &Wanted, survey: &Survey, installed: &[Agent]) -> Vec<Agent> {
    wanted
        .agents
        .iter()
        .copied()
        .filter(|agent| survey.agents.contains(agent) || installed.contains(agent))
        .filter(|agent| !survey.signed_in.contains(agent))
        .collect()
}
