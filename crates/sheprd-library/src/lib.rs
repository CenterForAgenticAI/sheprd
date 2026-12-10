//! The Library: what people and agents sent each other in a host's chats
//! (pictures, live pages, files, and links), kept so it can be found again
//! across chats and computers.
//!
//! One private SQLite file in the state directory ([`path`]) holds an
//! [`Item`] per thing sent, with the agent's caption, the chat it came from,
//! and a small thumbnail; copies of the things themselves are files beside
//! it, named by their content, up to [`MAX_COPIES`] bytes in all. A larger
//! file is only referred to. `capture` turns transcript entries into items,
//! for a live chat and for the threads kept before this existed ([`import`]).
//! Hosts exchange items and thumbnails, never copies, as bounded
//! [`sync::Page`]s; a copy is fetched from its own host when asked for.
//!
//! `sheprd-acp`, the app, and the remote control daemon open the file in
//! their own process. Every call blocks on disk I/O. No GPUI, no runtime.

#![cfg_attr(test, allow(clippy::disallowed_methods))]

pub mod capture;
mod error;
pub mod extract;
pub mod import;
pub mod local;
mod location;
mod model;
mod store;
pub mod sync;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
mod thumb;

pub use error::{Error, Result};
pub use location::{local_target, path};
pub use model::{
    Author, Content, Counts, Filter, Host, Item, Kind, Listing, MAX_TITLE, New, Purged, Source,
    extension, mime_of,
};
pub use store::{Library, MAX_COPIES, MAX_COPY, MAX_ITEMS, MAX_LIMIT, SCHEMA_VERSION};
pub use thumb::MAX_THUMB;
