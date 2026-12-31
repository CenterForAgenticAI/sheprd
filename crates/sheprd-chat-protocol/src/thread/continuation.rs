//! One-shot, private launch data. The shell and process list see only a
//! fresh UUID. Never load a parent's thread file into a child's MCP tools.
use super::{Error, ThreadId};
use crate::{Agent, EntryId};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const OPTION: &str = "--continuation";
pub const MAX_QUOTE: usize = 48 * 1024;
/// Older programs understand quotes but would silently discard a draft.
pub const EDIT_OPTION: &str = "--edit-prompt";
// A control character can occupy six bytes when JSON encoded.
const MAX_LAUNCH: u64 = super::MAX_RECORD_SIZE + 6 * crate::MAX_PROMPT_SIZE as u64;

/// Only the reference survives the launch. Names and pane ids can change.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Parent {
    pub thread: ThreadId,
    pub through: EntryId,
}

/// A legacy clipped or multiline label has no reliable text boundary.
/// Reject it rather than copying a filename into another conversation.
pub fn prompt_body(mut text: &str, files: usize) -> Option<&str> {
    for _ in 0..files {
        let (before, line) = text.rsplit_once('\n').unwrap_or(("", text));
        line.strip_prefix(crate::ATTACHED)?;
        text = before;
    }
    // A legacy filename may itself contain a newline followed by the
    // label marker. In that case the first label is still in the body.
    if files != 0 && text.lines().any(|line| line.starts_with(crate::ATTACHED)) {
        return None;
    }
    Some(text)
}

impl crate::EntryKind {
    /// Only the person's own typed text can seed a new composer. Attachment
    /// labels and private notes belong to the original turn.
    pub fn editable_prompt(&self) -> Option<&str> {
        let Self::User {
            text,
            files,
            guest: None,
            ..
        } = self
        else {
            return None;
        };
        let body = prompt_body(text, *files)?;
        (crate::Draft::fits(body)
            && crate::Automatic::of(body).is_none()
            && !body.starts_with(crate::WorkerMessage::HEADER))
        .then_some(body)
    }
}

impl crate::SessionInfo {
    /// A resumed session can show a prompt under a different live ID.
    pub fn saved_entry(&self, live: EntryId) -> EntryId {
        self.restored_entries
            .iter()
            .find_map(|(&saved, &shown)| (live == shown).then_some(saved))
            .unwrap_or(live)
    }
}

impl super::Thread {
    /// The provider that held this saved entry, even after an agent switch.
    pub fn agent_at(&self, entry: EntryId) -> Option<Agent> {
        self.segment_at(entry).map(|s| s.agent)
    }

    fn segment_at(&self, entry: EntryId) -> Option<&super::Segment> {
        self.segments
            .iter()
            .rev()
            .find(|s| s.after.is_none_or(|after| after < entry))
    }

    /// Brief markers live outside paged transcript entries. Check the
    /// provider that owned the saved prompt, even after an agent switch.
    pub fn saved_prompt<'a>(
        &self,
        dir: &Path,
        entry: &'a crate::Entry,
    ) -> Result<Option<&'a str>, Error> {
        let Some(body) = entry.kind.editable_prompt() else {
            return Ok(None);
        };
        let Some(segment) = self.segment_at(entry.id) else {
            return Ok(None);
        };
        if let Some(session) = &segment.session {
            use crate::brief::saved;
            let known = saved::read(&dir.with_file_name("briefs"), session)?;
            let sum = saved::checksum(body);
            if known.briefs.iter().any(|b| b.sum == sum) {
                return Ok(None);
            }
        }
        Ok(Some(body))
    }
}

/// The native session and turn behind a completed Sheprd response.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CodexPoint {
    pub through: EntryId,
    pub session: uuid::Uuid,
    pub turn: uuid::Uuid,
}

#[derive(Deserialize, Serialize)]
pub struct Launch {
    #[serde(default)]
    pub fork: Option<CodexPoint>,
    pub agent: Agent,
    pub cwd: PathBuf,
    pub parent: Option<Parent>,
    pub quote: String,
    /// Selected prompt, never part of the quote or a request to send it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<String>,
}

impl Launch {
    fn path(dir: &Path, id: ThreadId) -> PathBuf {
        dir.join(format!("{id}.continuation"))
    }

    fn validate(&self) -> Result<(), Error> {
        if self.quote.len() > MAX_QUOTE
            || self
                .draft
                .as_deref()
                .is_some_and(|text| !crate::Draft::fits(text))
        {
            return Err(Error::Size);
        }
        Ok(())
    }

    pub fn write(&self, dir: &Path, id: ThreadId) -> Result<(), Error> {
        self.validate()?;
        let bytes = serde_json::to_vec(self)?;
        if bytes.len() as u64 > MAX_LAUNCH {
            return Err(Error::Size);
        }
        crate::private::write(dir, &Self::path(dir, id), &bytes)?;
        Ok(())
    }

    pub fn take(dir: &Path, id: ThreadId) -> Result<Self, Error> {
        let path = Self::path(dir, id);
        let bytes = crate::private::read_up_to(&path, MAX_LAUNCH)?;
        std::fs::remove_file(path)?;
        if bytes.len() as u64 > MAX_LAUNCH {
            return Err(Error::Size);
        }
        let launch: Self = serde_json::from_slice(&bytes)?;
        launch.validate()?;
        Ok(launch)
    }

    pub fn discard(dir: &Path, id: ThreadId) {
        let _ = std::fs::remove_file(Self::path(dir, id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_complete_attachment_labels_can_be_removed() {
        assert_eq!(prompt_body("typed\n📎 a\n📎 b", 2), Some("typed"));
        assert_eq!(prompt_body("📎 a", 1), Some(""));
        assert_eq!(prompt_body("typed\n📎 secret\nname", 1), None);
        assert_eq!(prompt_body("typed\n📎 partial\n… (truncated)", 1), None);
        assert_eq!(prompt_body("typed\n📎 secret\n📎 forged", 1), None);
        assert_eq!(prompt_body("typed", usize::MAX), None);
    }

    #[test]
    fn launch_is_consumed_once() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let id = ThreadId::random();
        let mut start = Launch {
            draft: Some("x".repeat(crate::MAX_PROMPT_SIZE)),
            fork: None,
            agent: Agent::Claude,
            cwd: dir.path().into(),
            parent: None,
            quote: "prior text".into(),
        };
        start.write(dir.path(), id)?;
        let launch = Launch::take(dir.path(), id)?;
        assert_eq!(launch.quote, start.quote);
        assert_eq!(launch.draft, start.draft);
        start.draft = Some("x".repeat(crate::MAX_PROMPT_SIZE + 1));
        assert!(matches!(start.write(dir.path(), id), Err(Error::Size)));
        assert!(Launch::take(dir.path(), id).is_err());
        Ok(())
    }
}
