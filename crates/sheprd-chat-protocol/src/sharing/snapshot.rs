//! Frozen, end-to-end encrypted static session snapshot payload shared between
//! the host publisher and browser guest.

use serde::{Deserialize, Serialize};

use crate::{EntryKind, ToolContent, Transcript, sharing::VERSION};

/// Fragment prefix distinguishing a static snapshot secret (`#s.<secret>`) from
/// a live short-link secret (`#<secret>`). Because `#` stays client-side, the
/// relay never sees this prefix, while the browser landing page can show
/// snapshot-specific copy without making any network request first.
pub const STATIC_FRAGMENT_PREFIX: &str = "s.";

/// Largest sealed static snapshot accepted by the relay and browser guest
/// (1 MiB, including the AEAD tag).
pub const MAX_STATIC_SNAPSHOT_BYTES: usize = 1024 * 1024;

/// Maximum number of entries in one static snapshot.
pub const MAX_STATIC_ENTRIES: usize = 1024;

/// A frozen, read-only session snapshot sealed under a single-use secret.
/// The relay stores only the ciphertext under a derived public ID and cannot
/// read or tamper with any field, including `relay` and `expires_ms`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StaticSnapshot {
    pub version: u32,
    /// Canonical HTTPS relay base (including any port and path prefix, without
    /// a trailing slash). Checked against the page origin to stop cross-relay
    /// substitution.
    pub relay: String,
    /// Unix epoch milliseconds when the snapshot was frozen.
    pub created_ms: u64,
    /// Unix epoch milliseconds when the snapshot expires (exclusive).
    pub expires_ms: u64,
    /// Allowlist-filtered transcript captured at `created_ms`.
    pub transcript: Box<Transcript>,
}

/// Why a decoded [`StaticSnapshot`] fails validation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SnapshotError {
    /// Snapshot schema version is not supported by this client.
    Version,
    /// Any structural, relay-binding, or content-allowlist invariant failed.
    Invalid,
}

impl StaticSnapshot {
    /// Validates version, relay binding, expiry ordering, bounds, and the
    /// guest content allowlist.
    pub fn validate(&self, expected_relay: &str) -> Result<(), SnapshotError> {
        if self.version != VERSION {
            return Err(SnapshotError::Version);
        }
        if self.relay != expected_relay || self.expires_ms <= self.created_ms {
            return Err(SnapshotError::Invalid);
        }
        let transcript = &self.transcript;
        if !transcript.read_only
            || transcript.entries.len() > MAX_STATIC_ENTRIES
            || transcript.session.is_some()
            || !transcript.permissions.is_empty()
            || !transcript.queued.is_empty()
            || !transcript.activities.is_empty()
            || transcript.auth.is_some()
            || transcript.draft.is_some()
            || !transcript.briefs.is_empty()
            || !transcript.commands.is_empty()
            || !transcript.options.is_empty()
            || !transcript.pull_requests.is_empty()
            || !transcript.rail_panels.is_empty()
            || transcript.usage.is_some()
        {
            return Err(SnapshotError::Invalid);
        }
        if transcript
            .entries
            .windows(2)
            .any(|pair| pair[0].id >= pair[1].id)
        {
            return Err(SnapshotError::Invalid);
        }
        for entry in &transcript.entries {
            let allowed = match &entry.kind {
                EntryKind::User {
                    files, note, guest, ..
                } => *files == 0 && note.is_none() && guest.is_none(),
                EntryKind::Agent { .. } => true,
                EntryKind::Tool(tool) => {
                    tool.locations.is_empty()
                        && tool.parent.is_none()
                        && tool.started_ms.is_none()
                        && tool
                            .content
                            .iter()
                            .all(|item| matches!(item, ToolContent::Text { .. }))
                }
                EntryKind::Thought { .. }
                | EntryKind::Image { .. }
                | EntryKind::Turn(_)
                | EntryKind::Notice { .. }
                | EntryKind::Handoff(_) => false,
            };
            if !allowed {
                return Err(SnapshotError::Invalid);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Entry, EntryId, Tool, ToolKind, ToolStatus};

    fn sample() -> StaticSnapshot {
        StaticSnapshot {
            version: VERSION,
            relay: "https://relay.example.test".into(),
            created_ms: 1_000,
            expires_ms: 61_000,
            transcript: Box::new(Transcript {
                agent: "Claude".into(),
                read_only: true,
                entries: vec![
                    Entry {
                        id: EntryId(1),
                        kind: EntryKind::User {
                            text: "Hello".into(),
                            files: 0,
                            note: None,
                            guest: None,
                        },
                    },
                    Entry {
                        id: EntryId(2),
                        kind: EntryKind::Agent {
                            text: "Hi there".into(),
                        },
                    },
                ],
                ..Transcript::default()
            }),
        }
    }

    #[test]
    fn accepts_valid_snapshot_and_rejects_violations() {
        let valid = sample();
        assert_eq!(valid.validate("https://relay.example.test"), Ok(()));
        assert_eq!(
            valid.validate("https://other.example.test"),
            Err(SnapshotError::Invalid)
        );

        let mut wrong_version = sample();
        wrong_version.version = VERSION + 1;
        assert_eq!(
            wrong_version.validate("https://relay.example.test"),
            Err(SnapshotError::Version)
        );

        let mut bad_expiry = sample();
        bad_expiry.expires_ms = bad_expiry.created_ms;
        assert_eq!(
            bad_expiry.validate("https://relay.example.test"),
            Err(SnapshotError::Invalid)
        );

        let mut with_thought = sample();
        with_thought.transcript.entries.push(Entry {
            id: EntryId(3),
            kind: EntryKind::Thought {
                text: "secret".into(),
            },
        });
        assert_eq!(
            with_thought.validate("https://relay.example.test"),
            Err(SnapshotError::Invalid)
        );

        let mut with_tool_location = sample();
        with_tool_location.transcript.entries.push(Entry {
            id: EntryId(3),
            kind: EntryKind::Tool(Tool {
                call_id: "shared-3".into(),
                content: vec![ToolContent::Text { text: "ok".into() }],
                kind: ToolKind::Read,
                locations: vec!["/etc/passwd".into()],
                parent: None,
                started_ms: None,
                status: ToolStatus::Completed,
                title: "Read".into(),
            }),
        });
        assert_eq!(
            with_tool_location.validate("https://relay.example.test"),
            Err(SnapshotError::Invalid)
        );
    }
}
