//! Pull requests as the app shows them. `herdr-github` reads them on its
//! worker; the app shares one store across its windows and colors badges.
// i18n: migrated

pub(crate) use sheprd_github::pull_request::*;
use std::{cell::RefCell, rc::Rc};

/// The store the app's windows share, as a GPUI global. It is only touched on
/// the UI thread.
#[derive(Default)]
pub(crate) struct Shared(pub(crate) Rc<RefCell<Store>>);

impl gpui::Global for Shared {}

/// The digits a search for a pull request by number gives: `2206`, `#2206`,
/// or `PR 2206`; `None` for any other search.
pub(crate) fn number_query(query: &str) -> Option<&str> {
    let query = query.trim();
    let named = query
        .get(..2)
        .filter(|word| word.eq_ignore_ascii_case("pr"))
        .map_or(query, |_| query[2..].trim_start());
    let digits = named.strip_prefix('#').unwrap_or(named);
    (!digits.is_empty() && digits.len() <= 20 && digits.bytes().all(|b| b.is_ascii_digit()))
        .then_some(digits)
}

/// Canonical lookup key for a checkout whose repository key and branch are
/// known. Shared by kept workspaces (sidebar) and shown core panes (titlebar)
/// so both read and refresh the same entry in [`Store`]. Remote POSIX paths
/// are not interpreted through the client platform's path parser.
pub(crate) fn checkout_input(
    cwd: &str,
    repo_key: &str,
    branch: &str,
    remote: bool,
) -> Option<Input> {
    if !remote {
        return key_input(repo_key, Some(branch)).ok();
    }
    if !repo_key.starts_with('/')
        || repo_key.chars().any(char::is_control)
        || branch.is_empty()
        || branch.chars().any(char::is_control)
    {
        return None;
    }
    Some(Input {
        checkout: Some(cwd.to_owned()),
        repo_key: Some(repo_key.to_owned()),
        branch: branch.to_owned(),
    })
}

/// Git metadata of an app-kept workspace.
pub(crate) fn kept_input(workspace: &sheprd_session::Workspace, remote: bool) -> Option<Input> {
    let tree = workspace.worktree.as_ref()?;
    let branch = workspace.branch.as_deref()?;
    checkout_input(&workspace.cwd, &tree.key, branch, remote)
}

/// Canonical lookup key for any session workspace (Herdr 1 or app-kept
/// Herdr 2, local or remote). Preserves the `left_checkout` check so a
/// Herdr 1 main checkout whose shell moved into another repository resolves
/// to its current directory, matching `workspace_input` and `listed_git_inputs`.
pub(crate) fn session_workspace_input(
    workspace: &sheprd_session::Workspace,
    origin: &Origin,
) -> Option<Input> {
    if workspace.keeper == sheprd_session::Keeper::App {
        return kept_input(workspace, *origin != Origin::Local);
    }
    let branch = workspace.branch.as_deref().filter(|branch| {
        !branch.is_empty() && branch.len() <= 1024 && !branch.chars().any(char::is_control)
    })?;
    let worktree = workspace.worktree.as_ref().filter(|tree| {
        tree.linked || !sheprd_github::checkout::left_checkout(&tree.key, &workspace.cwd)
    });
    if let Some(tree) = worktree {
        return key_input_on(&tree.key, Some(branch), origin).ok();
    }
    (*origin == Origin::Local && std::path::Path::new(&workspace.cwd).is_absolute()).then(|| {
        Input {
            checkout: Some(workspace.cwd.clone()),
            repo_key: None,
            branch: branch.to_owned(),
        }
    })
}

/// Alternate PR lookup key for a Herdr 1 workspace when the primary
/// [`session_workspace_input`] has no cached entry:
/// - If `left_checkout` switched the primary key to `cwd`, falls back to the
///   workspace's saved `worktree.key` (covering a main checkout whose focused
///   pane wandered off while another tab stayed in the kept repository, which
///   `snapshot_workspace_input` keeps under `tree.key`).
/// - Otherwise on `Origin::Local`, falls back to `cwd` if the PR was cached
///   by directory before repository metadata arrived.
pub(crate) fn session_workspace_fallback_input(
    workspace: &sheprd_session::Workspace,
    origin: &Origin,
    primary: Option<&Input>,
) -> Option<Input> {
    if workspace.keeper != sheprd_session::Keeper::Herdr1 {
        return None;
    }
    let branch = workspace.branch.as_deref().filter(|branch| {
        !branch.is_empty() && branch.len() <= 1024 && !branch.chars().any(char::is_control)
    })?;
    let candidate = if primary.is_some_and(|input| input.repo_key.is_some()) {
        (*origin == Origin::Local && std::path::Path::new(&workspace.cwd).is_absolute()).then(
            || Input {
                checkout: Some(workspace.cwd.clone()),
                repo_key: None,
                branch: branch.to_owned(),
            },
        )
    } else {
        workspace
            .worktree
            .as_ref()
            .and_then(|tree| key_input_on(&tree.key, Some(branch), origin).ok())
    };
    candidate.filter(|fallback| primary != Some(fallback))
}

/// Cached pull request status for a checkout, combining its PR lookup with
/// commits ahead of the default branch. Shared by the titlebar, sidebar, and
/// phone feed so every surface resolves one status from the same store.
pub(crate) enum CheckoutStatus<'a> {
    PullRequest(std::cell::Ref<'a, PullRequest>),
    Unopened(u64),
}

pub(crate) fn checkout_status<'a>(
    cache: &'a Cache,
    view: &View,
    input: &Input,
    ahead: Option<&sheprd_vcs::git::Ahead>,
) -> Option<CheckoutStatus<'a>> {
    if let Some(ahead) = ahead
        && cache.unopened_input(view, input, &ahead.head)
    {
        return Some(CheckoutStatus::Unopened(ahead.commits));
    }
    cache
        .peek_input(view, input)
        .map(CheckoutStatus::PullRequest)
}

/// A badge's color, shared by sidebar and titlebar badges and the workspace
/// menu, inked to read on the chrome it sits on.
pub(crate) fn color(pr: &PullRequest, theme: &crate::config::Theme) -> u32 {
    tone_color(pr.tone(), theme)
}

/// The color of the mark for commits no pull request carries yet: like
/// pending checks, it waits on someone, here on the user.
pub(crate) fn unopened_color(theme: &crate::config::Theme) -> u32 {
    tone_color(Tone::Waiting, theme)
}

pub(crate) fn tone_color(tone: Tone, theme: &crate::config::Theme) -> u32 {
    theme.ink(match tone {
        Tone::Attention => theme.palette[1],
        Tone::Merged => theme.palette[5],
        Tone::Muted => theme.muted,
        // ANSI's dark goldenrod, near GitHub's own queued badge.
        Tone::Queued => theme.palette[136],
        Tone::Ready => theme.palette[2],
        // ANSI's extended orange distinguishes a blocked/behind branch from
        // pending checks without borrowing a lifecycle color.
        Tone::Held => theme.palette[208],
        Tone::Waiting => theme.palette[3],
    })
}

#[cfg(test)]
mod tests;
