//! `pull-requests`: the pull request badges the daemon running on this
//! computer shows, for Sheprd on another computer, which runs it over SSH
//! so this computer's workspaces show their pull requests as this
//! computer's own accounts read them, whichever account that computer has.

use crate::control::{self, Request, Response, pull_requests::PullRequests};
use std::path::Path;

/// What the daemon whose state lives in `state_dir` answers, or `None`
/// when none runs or it is too old to know the request. Blocking.
pub fn read(state_dir: &Path) -> Option<PullRequests> {
    match control::request(&control::address(state_dir), &Request::ShownPullRequests) {
        Ok(Response::ShownPullRequests(shown)) => Some(shown),
        _ => None,
    }
}
