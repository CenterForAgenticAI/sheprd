//! What a relay needs for its operator, beside the relay itself: rate
//! limits, secrets, Prometheus text, and a read-only dashboard behind one
//! access token. Any service can build its own dashboard from it (a
//! [`Site`]); the relay's is [`crate::dashboard`].
//!
//! - [`board`]: the read-only dashboard's routes, for any relay that is a
//!   [`Site`].
//! - [`auth`]: the access token, the session cookies it signs in, and the
//!   login form.
//! - [`lockout`]: blocking addresses that guess the token.
//! - [`live`]: snapshots streamed as Server-Sent Events, bounded.
//! - [`limit`]: rate limits in memory, and the keys addresses get.
//! - [`metrics`]: the label table counters are declared with, and the
//!   Prometheus text exposition.
//! - [`histogram`]: histograms kept in atomics.
//! - [`process`]: the process's CPU, memory, threads, and descriptors.
//! - [`scrape`]: who may read `/metrics`.
//! - [`secret`]: secrets compared in constant time.
//!
//! Nothing here keeps state on disk, and nothing logs an address or a token.

pub mod auth;
pub mod board;
mod error;
pub mod histogram;
pub mod limit;
pub mod live;
pub mod lockout;
pub mod metrics;
pub mod process;
pub mod scrape;
pub mod secret;

pub use board::{Page, Site, router, same_origin};
pub use error::{Error, Result};
pub use scrape::Scrapes;
pub use secret::Secret;

#[cfg(test)]
mod tests;
