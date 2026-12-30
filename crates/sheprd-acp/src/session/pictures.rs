//! Pictures the agent points at, added to the transcript as it goes. A line
//! of an agent's message that is only a local picture shows as that picture,
//! where it stands and as soon as it is written: the message ends there and
//! the text after it starts another. Pictures linked within a line follow
//! the message once it closes, and a finished tool call shows the images it
//! wrote or read. See [`crate::pictures`] for what counts as one.
//!
//! A message closes when the next entry starts. An agent that a background
//! task woke, with no prompt running, may end on a message nothing follows,
//! so that one also closes once it has been quiet for [`QUIET`].

use std::path::PathBuf;
use std::time::{Duration, Instant};

use sheprd_chat_protocol::{Author, Change, EntryId, EntryKind, Image};

use super::{Session, Update};
use crate::pictures::{Linked, MAX_PICTURES, stream::Piece};
use crate::project::Stream;

/// How long a message outside a prompt's turn goes without more text before
/// its pictures show. Text after that starts a message of its own.
pub(super) const QUIET: Duration = Duration::from_secs(2);

/// What the session remembers so each message and tool call is looked at
/// once.
#[derive(Debug, Default)]
pub(super) struct Pictures {
    /// The agent message still open, whose links are read when it closes.
    open: Option<EntryId>,
    /// When the open message counts as closed, outside a prompt's turn.
    quiet: Option<Instant>,
    /// The files this message already shows, at most [`MAX_PICTURES`].
    shown: Vec<PathBuf>,
    /// The agent's text, cut at its picture lines.
    stream: crate::pictures::stream::Stream,
    /// The message `stream` reads, by the id the agent gave it.
    message: Option<String>,
    /// Tool calls already looked at.
    tools: std::collections::HashSet<String>,
}

impl Pictures {
    pub(super) fn deadline(&self) -> Option<Instant> {
        self.quiet
    }
}

impl<R: FnMut(Update)> Session<R> {
    /// Before `change` lands: when it starts an entry after an agent
    /// message, the pictures that message linked go between them, and the
    /// entry takes an id after theirs, as ids only grow.
    pub(super) fn pictures_before(&mut self, change: Change) -> Change {
        let Change::Push { mut entry } = change else {
            if let Change::Append { id, .. } = &change
                && self.pictures.open == Some(*id)
            {
                self.await_quiet();
            }
            return change;
        };
        if self.pictures.open == Some(entry.id) {
            return Change::Push { entry };
        }
        if self.show_linked() {
            entry.id = self.projector.renumber(entry.id);
        }
        match &entry.kind {
            EntryKind::Agent { .. } => {
                self.pictures.open = Some(entry.id);
                self.await_quiet();
            }
            // A picture may stand in the middle of a message.
            EntryKind::Image { .. } => {}
            _ => self.pictures.shown.clear(),
        }
        Change::Push { entry }
    }

    /// Adds what the agent just said, each picture line as its picture.
    pub(super) fn agent_text(&mut self, message: Option<String>, text: &str) {
        if self.pictures.message != message {
            self.end_agent_text();
            self.pictures.shown.clear();
            self.pictures.message = message;
        }
        let mut stream = std::mem::take(&mut self.pictures.stream);
        let pieces = stream.push(text, |line| self.picture_line(line));
        self.pictures.stream = stream;
        self.add_pieces(pieces);
        if self.pictures.stream.holds() {
            self.await_quiet();
        }
    }

    /// Adds the line still held back, before something else follows the
    /// agent's text.
    pub(super) fn end_agent_text(&mut self) {
        let mut stream = std::mem::take(&mut self.pictures.stream);
        let pieces = stream.finish(|line| self.picture_line(line));
        self.add_pieces(pieces);
    }

    fn picture_line(&mut self, line: &str) -> Option<(Image, Option<String>)> {
        if !crate::pictures::is_alone(line) {
            return None;
        }
        let link = crate::pictures::linked(line, &self.config.cwd).pop()?;
        self.read_once(link)
    }

    /// Reads a linked picture, unless the message shows it already or shows
    /// as many as it may.
    fn read_once(&mut self, link: Linked) -> Option<(Image, Option<String>)> {
        if self.pictures.shown.len() >= MAX_PICTURES || self.pictures.shown.contains(&link.path) {
            return None;
        }
        let image = crate::pictures::read(&link.path)?;
        self.pictures.shown.push(link.path);
        Some((image, link.caption))
    }

    fn add_pieces(&mut self, pieces: Vec<Piece<(Image, Option<String>)>>) {
        for piece in pieces {
            let change = match piece {
                Piece::Text(text) => self.projector.text(
                    &self.transcript,
                    Stream::Agent,
                    self.pictures.message.as_deref(),
                    text,
                ),
                Piece::Picture((image, caption)) => {
                    Some(self.projector.image(Author::Agent, image, caption))
                }
                Piece::Title(title) => {
                    self.name_space(&title);
                    None
                }
            };
            if let Some(change) = change {
                self.emit(change);
            }
        }
    }

    /// Keeps the title the agent gave the chat's space, for the desktop app
    /// to name it with. History read back gives none: its record holds it.
    /// Nor does an answer to a guest, who names nothing of the person's.
    fn name_space(&mut self, text: &str) {
        if self.loading.is_some() || self.answers_guest() {
            return;
        }
        let Some(title) = sheprd_chat_protocol::space::title(text) else {
            return;
        };
        let over = self.context.replaced_title();
        let named = Some(sheprd_chat_protocol::SpaceTitle { title, over });
        if let Some(thread) = &mut self.transcript.thread
            && thread.space_title != named
        {
            thread.space_title = named;
            self.thread_changed();
        }
    }

    /// Whether the last prompt was a guest's.
    fn answers_guest(&self) -> bool {
        let mut entries = self.transcript.entries.iter().rev();
        entries
            .find_map(|entry| match &entry.kind {
                EntryKind::User { guest, .. } => Some(guest.is_some()),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// Outside a turn, gives the open message until [`QUIET`] from now. In
    /// one, the entry that ends the turn closes it.
    fn await_quiet(&mut self) {
        self.pictures.quiet = self.turn.is_none().then(|| Instant::now() + QUIET);
    }

    /// Shows the pictures of a message that went quiet outside a turn.
    pub(super) fn poll_pictures(&mut self, now: Instant) {
        if self.pictures.quiet.is_none_or(|at| now < at) {
            return;
        }
        if self.loading.is_some() {
            self.await_quiet();
            return;
        }
        self.pictures.quiet = None;
        if self.turn.is_some() {
            return;
        }
        let held = self.pictures.stream.holds();
        if held {
            self.end_agent_text();
            self.pictures.quiet = None;
        }
        let open = self.pictures.open;
        let added = self.show_linked();
        if added || held {
            self.save_history(true);
        }
        if !added {
            // More text may still come to this message, with a picture.
            self.pictures.open = open;
        }
    }

    /// Ends the agent's message now, with every picture it shows.
    pub(super) fn close_message(&mut self) {
        self.end_agent_text();
        self.show_linked();
    }

    /// Closes the open message and adds the pictures it links after it.
    /// Whether it added any.
    fn show_linked(&mut self) -> bool {
        self.pictures.quiet = None;
        let Some(open) = self.pictures.open.take() else {
            return false;
        };
        let linked = self
            .transcript
            .entry(open)
            .and_then(|entry| match &entry.kind {
                EntryKind::Agent { text } => Some(crate::pictures::linked(text, &self.config.cwd)),
                _ => None,
            })
            .unwrap_or_default();
        let mut added = false;
        for link in linked {
            let Some((image, caption)) = self.read_once(link) else {
                continue;
            };
            let picture = self.projector.picture(Author::Agent, image, caption);
            self.emit(picture);
            added = true;
        }
        added
    }

    /// After `change` landed: a tool call it finished shows the images it
    /// wrote or read.
    pub(super) fn pictures_after(&mut self, change: &Change) {
        let (Change::Push { entry } | Change::Replace { entry }) = change else {
            return;
        };
        let EntryKind::Tool(tool) = &entry.kind else {
            return;
        };
        if tool.status != sheprd_chat_protocol::ToolStatus::Completed
            || !self.pictures.tools.insert(tool.call_id.clone())
        {
            return;
        }
        let images = crate::pictures::of_tool(tool, &self.config.cwd);
        if images.is_empty() {
            return;
        }
        let mut entry = entry.clone();
        if let EntryKind::Tool(tool) = &mut entry.kind {
            tool.content.extend(images);
        }
        self.emit(Change::Replace { entry });
    }
}
