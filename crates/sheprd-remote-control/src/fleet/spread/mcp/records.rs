//! What a sync carries, and what builds before [`ALL_RECORDS_LEVEL`] can.
//! Those fail a whole exchange over one field they do not know, so they are
//! only sent records they read. They may then still edit the copy they hold,
//! which must not undo a change they were never told about.
use super::MemberId;
use serde::{Deserialize, Deserializer, Serialize};
use sheprd_mcp::{
    client::validate_api_url,
    gateway::{Auth, Record, Server, Settings, valid_name},
};

/// The [`crate::control::fleet::exchange::LEVEL`] that takes every record, and
/// skips the ones it cannot read.
pub(super) const ALL_RECORDS_LEVEL: u8 = 5;

/// `Vec<Record>` on the wire. Reading skips a record from a newer build.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(transparent)]
pub(super) struct Records(pub(super) Vec<Record>);
impl<'de> Deserialize<'de> for Records {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let values = Vec::<serde_json::Value>::deserialize(deserializer)?;
        let sent = values.len();
        let records: Vec<_> = values
            .into_iter()
            .filter_map(|value| serde_json::from_value(value).ok())
            .collect();
        if records.len() < sent {
            // Never the record: a newer build may put anything in it.
            tracing::debug!(
                skipped = sent - records.len(),
                "skipped MCP servers this build cannot read"
            );
        }
        Ok(Self(records))
    }
}

/// Whether builds before [`ALL_RECORDS_LEVEL`] parse and accept `r`.
fn plain(r: &Record) -> bool {
    let s = &r.server;
    s.headers.is_empty()
        && s.params.is_empty()
        && s.app.is_empty()
        && s.auth != Auth::ClientCredentials
        && s.header
            .as_ref()
            .is_none_or(|h| valid_name(h) && h.to_ascii_lowercase().starts_with("x-"))
        // They take no query, and HTTP on loopback only.
        && s.url.as_ref().is_none_or(|url| validate_api_url(url).is_ok())
}

/// What to send a build before [`ALL_RECORDS_LEVEL`].
pub(super) fn for_old_build(records: Vec<Record>) -> Vec<Record> {
    records
        .into_iter()
        .filter_map(|mut r| {
            if plain(&r) {
                return Some(r);
            }
            if !r.deleted {
                return None;
            }
            // It may hold the server from before it used newer fields. A
            // removal needs only its ID, version and writer.
            r.server = Server {
                name: r.server.name,
                url: Some("https://removed.invalid".into()),
                ..Server::default()
            };
            Some(r)
        })
        .collect()
}

/// The build at the other end of a sync.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Build {
    Current,
    /// Before [`ALL_RECORDS_LEVEL`]. `confirmed` when it said so for this very
    /// exchange, not at some earlier time it may have been updated since.
    Old {
        confirmed: bool,
    },
}

/// Drops from `incoming` what an old build wrote over a server it cannot read.
/// `level` is what a writer was last heard to run. Whether one was dropped
/// without the sender's build being confirmed, so it should be asked.
pub(super) fn keep_unseen(
    settings: &mut Settings,
    incoming: &mut Vec<Record>,
    peer: MemberId,
    build: Build,
    level: impl Fn(MemberId) -> Option<u8>,
) -> bool {
    let mut ask = false;
    incoming.retain(|next| {
        let Some(mine) = settings
            .servers
            .iter_mut()
            .find(|r| r.id == next.id && r.shared && !r.deleted && !plain(r))
        else {
            return true;
        };
        let newer = (next.version, &next.writer) > (mine.version, &mine.writer);
        // Old builds hold no such record, so a current one wrote it.
        if !newer || !plain(next) {
            return true;
        }
        let writer = MemberId::from_hex(&next.writer);
        if writer == Some(peer) {
            match build {
                Build::Current => return true,
                Build::Old { confirmed: false } => ask = true,
                // Outrank its edit, so that it cannot win later through a
                // computer that lacks this record, or once it is updated.
                // Every computer that does so writes the same record.
                Build::Old { confirmed: true } => {
                    if next.shared
                        && !next.home.is_empty()
                        && let Some(version) = next.version.checked_add(1)
                    {
                        mine.version = version;
                    }
                }
            }
            return false;
        }
        // Passed on for another computer. An old build cannot vouch for a
        // writer nobody has heard from. A current one will bring it again.
        match writer.and_then(&level) {
            Some(level) => level >= ALL_RECORDS_LEVEL,
            None => build == Build::Current,
        }
    });
    ask
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
