//! Daemon integration for read-only session sharing.

mod card;
pub mod open;
pub(crate) mod remote;
pub(crate) mod service;
mod shortcuts;
pub(crate) mod static_share;

use sheprd_share::projection;
pub use sheprd_share::{
    Capability, Clock, Content, Error, GrantId, Guest, History, Invitation, MAX_GRANTS,
    MAX_LIFETIME, MAX_SHARES, MAX_VIEWERS, Result, ShareId, Source, Store, gateway, link, worker,
};
