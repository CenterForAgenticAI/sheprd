//! `relay-info`: prints this computer's public identity and relay details
//! (name, CA fingerprint, route, tunnel identity, relays) from the running
//! daemon's private control socket, for headless server bootstrapping.

use crate::control::{self, RelayInfoReport, Request, Response};
use std::path::Path;

/// Reads this daemon's public identity and relay info, or `None` when none
/// runs or it has no relay configured. Blocking.
pub fn read(state_dir: &Path) -> Option<RelayInfoReport> {
    match control::request(&control::address(state_dir), &Request::RelayInfo) {
        Ok(Response::RelayInfo(report)) => Some(*report),
        _ => None,
    }
}
