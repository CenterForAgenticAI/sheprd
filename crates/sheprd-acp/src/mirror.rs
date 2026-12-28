//! A read-only view of one explicitly selected CLI transcript. No agent is
//! spawned, no Herdr reports are sent, and no transcript command is executed.

mod error;
pub(crate) mod transcript;

pub use error::{Error, Result};

use std::{
    collections::HashMap,
    io::{self, Write},
    time::{Duration, Instant},
};

use anyhow::Context as _;
use crossbeam_channel::{Sender, bounded};
use sheprd_chat_protocol::{
    Change, Command, CommandId, Cursor, EndpointId, EntryId, MAX_IMAGE_DATA, Rejection,
    ServerMessage, Transcript, VERSION,
};

use crate::{
    cli::MirrorOptions,
    session::{
        ClientCaps, ConnId, Input,
        media::{
            MediaBudget, MediaIndex, change_entry_below, change_has_image, find_in_entries_by_id,
            page_memory, tail_snapshot,
        },
    },
};

/// How often a watched transcript is checked for changes.
pub(crate) const POLL: Duration = Duration::from_secs(1);
const MAX_CLIENTS: usize = 8;

pub(crate) fn run(options: MirrorOptions) -> anyhow::Result<()> {
    let mut source = transcript::Source::new(options.path, options.agent);
    let initial = source.read()?.context("the transcript could not be read")?;
    let mut mirror = Mirror::new(initial, options.pane);
    mirror.set_holds_start(source.holds_start());
    let id = options.endpoint.unwrap_or_else(EndpointId::random);
    let address = sheprd_chat_protocol::endpoint_address(&id)
        .context("neither XDG_STATE_HOME nor HOME is set")?;
    let (inputs, receiver) = bounded(128);
    let _server = crate::attach::Server::listen(&address, inputs)?;
    // Only connection metadata goes to stdout, never transcript content.
    println!("{id}");
    io::stdout().flush()?;
    let mut next_poll = Instant::now() + POLL;
    loop {
        match receiver.recv_timeout(next_poll.saturating_duration_since(Instant::now())) {
            Ok(Input::Shutdown) | Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
            Ok(input) => mirror.input(input),
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
        }
        if Instant::now() >= next_poll {
            // A CLI that replaces its log by renaming a new file over it
            // leaves the path briefly missing. The view keeps what it last
            // showed and the next poll reads whatever file holds the path,
            // which `update` turns into a fresh snapshot when it was rewritten.
            if let Ok(Some(next)) = source.read() {
                mirror.set_holds_start(source.holds_start());
                mirror.update(next);
            }
            next_poll = Instant::now() + POLL;
        }
    }
    Ok(())
}

struct MirrorClient {
    caps: ClientCaps,
    floor: Option<EntryId>,
    media_budget: MediaBudget,
    outbox: Sender<ServerMessage>,
}

pub(crate) struct Mirror {
    clients: HashMap<ConnId, MirrorClient>,
    cursor: Cursor,
    media: MediaIndex,
    pane: Option<String>,
    /// Whether the entries reach the conversation's start even though the
    /// transcript is marked truncated, as for a long message cut.
    holds_start: bool,
    transcript: Transcript,
}

impl Mirror {
    pub(crate) fn new(mut transcript: Transcript, pane: Option<String>) -> Self {
        // A chat's saved conversation holds the notes Sheprd sent its agent,
        // which the person never wrote.
        crate::context::hide(&mut transcript);
        Self {
            clients: HashMap::new(),
            cursor: Cursor::new_epoch(),
            media: MediaIndex::default(),
            pane,
            holds_start: false,
            transcript,
        }
    }

    /// Says whether the entries reach the conversation's start; until then
    /// a truncated transcript is taken not to.
    pub(crate) fn set_holds_start(&mut self, holds: bool) {
        self.holds_start = holds;
    }

    fn snapshot_for(
        &mut self,
        caps: ClientCaps,
        same_epoch_reconnect: bool,
    ) -> (ServerMessage, Option<EntryId>) {
        let (mut transcript, floor) = if same_epoch_reconnect {
            // Refresh all live in-memory entries and clear `floor` so older
            // entries preserved by the client stay current across reconnects.
            (self.transcript.clone(), None)
        } else {
            tail_snapshot(&self.transcript, caps.initial_tail)
        };
        if caps.lazy_media {
            self.media.strip_transcript(&mut transcript);
        }
        (
            ServerMessage::Snapshot {
                cursor: self.cursor,
                transcript: Box::new(transcript),
            },
            floor,
        )
    }

    pub(crate) fn input(&mut self, input: Input) {
        match input {
            Input::Attach(attach) => {
                if self.clients.len() >= MAX_CLIENTS {
                    return;
                }
                let welcome = ServerMessage::Welcome {
                    agent: self.transcript.agent.clone(),
                    pane: self.pane.clone(),
                    version: VERSION,
                };
                let same_epoch = attach.since.is_some_and(|since| {
                    since.epoch == self.cursor.epoch && since.seq <= self.cursor.seq
                });
                let (snapshot, floor) = self.snapshot_for(attach.caps, same_epoch);
                if attach.outbox.try_send(welcome).is_ok()
                    && attach.outbox.try_send(snapshot).is_ok()
                {
                    self.clients.insert(
                        attach.conn,
                        MirrorClient {
                            caps: attach.caps,
                            floor,
                            media_budget: MediaBudget::default(),
                            outbox: attach.outbox,
                        },
                    );
                }
            }
            Input::Detach(conn) => {
                self.clients.remove(&conn);
            }
            Input::Command {
                command: Command::LoadHistory { before, limit },
                conn,
                id,
            } => {
                let lazy_media = self
                    .clients
                    .get(&conn)
                    .is_some_and(|client| client.caps.lazy_media);
                let mut page = page_memory(&self.transcript.entries, before, limit, lazy_media);
                if lazy_media {
                    for entry in &mut page.entries {
                        self.media.strip_entry(entry, None);
                    }
                }
                let trimmed = !page.has_more && self.transcript.truncated && !self.holds_start;
                if let Some(client) = self.clients.get_mut(&conn) {
                    if !page.has_more {
                        client.floor = None;
                    } else if let (Some(floor), Some(oldest)) = (
                        &mut client.floor,
                        page.entries.first().map(|entry| entry.id),
                    ) {
                        *floor = (*floor).min(oldest);
                    }
                }
                self.send_to(
                    conn,
                    ServerMessage::History {
                        id,
                        entries: page.entries,
                        has_more: page.has_more,
                        trimmed,
                    },
                );
                self.ack(conn, id, None);
            }
            Input::Command {
                command: Command::LoadMedia { id: media_id },
                conn,
                id,
            } => {
                let Some(client) = self.clients.get_mut(&conn) else {
                    return;
                };
                if !client.caps.lazy_media {
                    self.ack(conn, id, Some(Rejection::Unsupported));
                    return;
                }
                if !client.media_budget.allow(Instant::now()) {
                    self.ack(conn, id, Some(Rejection::Other));
                    return;
                }
                let image = self
                    .media
                    .get(&media_id)
                    .or_else(|| {
                        let entry_id = self.media.live_entry(&media_id)?;
                        let found =
                            find_in_entries_by_id(&self.transcript.entries, entry_id, &media_id)?;
                        self.media.insert_full(media_id.clone(), found.clone());
                        Some(found)
                    })
                    .filter(|image| image.validate_inline() && image.data.len() <= MAX_IMAGE_DATA);
                self.send_to(
                    conn,
                    ServerMessage::Media {
                        id,
                        media_id,
                        image,
                    },
                );
                self.ack(conn, id, None);
            }
            Input::Command { conn, id, .. } | Input::Unsupported { conn, id } => {
                // This applies to every mutating command, including Cancel and
                // Answer: old log records never become actionable permission
                // requests.
                self.ack(conn, id, Some(Rejection::NotReady));
            }
            Input::SteerPop { reply, .. } => {
                let _ = reply.send(crate::session::SteerLease::default());
            }
            Input::SteerConfirm { .. } => {}
            Input::Agent(..) | Input::AgentExited { .. } | Input::Shutdown => {}
        }
    }

    fn send_to(&mut self, conn: ConnId, message: ServerMessage) {
        if let Some(client) = self.clients.get(&conn)
            && client.outbox.try_send(message).is_err()
        {
            self.clients.remove(&conn);
        }
    }

    /// Tells client `conn` its command `id` was taken, or why not.
    pub(crate) fn ack(&mut self, conn: ConnId, id: CommandId, rejected: Option<Rejection>) {
        self.send_to(conn, ServerMessage::Ack { id, rejected });
    }

    fn broadcast_snapshot(&mut self) {
        let conns: Vec<(ConnId, ClientCaps)> = self
            .clients
            .iter()
            .map(|(conn, client)| (*conn, client.caps))
            .collect();
        for (conn, caps) in conns {
            let (snapshot, floor) = self.snapshot_for(caps, false);
            if let Some(client) = self.clients.get_mut(&conn) {
                client.floor = floor;
                if client.outbox.try_send(snapshot).is_err() {
                    self.clients.remove(&conn);
                }
            }
        }
    }

    fn broadcast_change(&mut self, change: Change) {
        if let Change::Truncate { before } = &change {
            self.media.prune_live_before(*before, |_| None);
        }
        let cursor = self.cursor;
        let has_lazy = self.clients.values().any(|c| c.caps.lazy_media);
        let stripped = (has_lazy && change_has_image(&change)).then(|| {
            let mut stripped = change.clone();
            self.media.strip_change(&mut stripped);
            ServerMessage::Change {
                change: stripped,
                cursor,
            }
        });
        let full = ServerMessage::Change {
            change: change.clone(),
            cursor,
        };
        let clients_noop = ServerMessage::Change {
            change: Change::Clients {
                count: self.transcript.clients,
            },
            cursor,
        };
        self.clients.retain(|_, client| {
            let message = if client
                .floor
                .is_some_and(|floor| change_entry_below(&change, floor))
            {
                &clients_noop
            } else if client.caps.lazy_media {
                stripped.as_ref().unwrap_or(&full)
            } else {
                &full
            };
            client.outbox.try_send(message.clone()).is_ok()
        });
    }

    pub(crate) fn update(&mut self, mut next: Transcript) {
        crate::context::hide(&mut next);
        if next == self.transcript {
            return;
        }
        let Some(changes) = changes(&self.transcript, &next) else {
            // Rewrites/rotation can remove or reorder history. A new epoch
            // makes every client replace it instead of merging two histories.
            self.cursor = Cursor::new_epoch();
            self.transcript = next;
            self.media.clear_live();
            self.broadcast_snapshot();
            return;
        };
        self.transcript = next;
        for change in changes {
            self.cursor.seq += 1;
            self.broadcast_change(change);
        }
    }
}

/// The existing reducer keeps scroll position and prepared bodies stable on
/// ordinary appends; only a rewritten file needs another snapshot.
fn changes(previous: &Transcript, next: &Transcript) -> Option<Vec<Change>> {
    let mut changes = Vec::new();
    let first = next.entries.first()?.id;
    let retained: Vec<_> = previous
        .entries
        .iter()
        .filter(|entry| entry.id >= first)
        .collect();
    if retained.len() > next.entries.len()
        || retained
            .iter()
            .zip(&next.entries)
            .any(|(old, new)| old.id != new.id)
        || (previous.truncated && !next.truncated)
    {
        return None;
    }
    if retained.len() < previous.entries.len() {
        changes.push(Change::Truncate { before: first });
    }
    for (old, new) in retained.iter().zip(&next.entries) {
        if **old != *new {
            changes.push(Change::Replace { entry: new.clone() });
        }
    }
    for entry in next.entries.iter().skip(retained.len()) {
        changes.push(Change::Push {
            entry: entry.clone(),
        });
    }
    if previous.status != next.status {
        changes.push(Change::Status {
            status: next.status.clone(),
        });
    }
    if previous.session != next.session {
        changes.push(Change::Session {
            session: next.session.clone(),
        });
    }
    if previous.options != next.options {
        changes.push(Change::Options {
            options: next.options.clone(),
        });
    }
    // A view's composer follows `read_only` from its snapshot alone.
    if previous.read_only != next.read_only || previous.service != next.service {
        return None;
    }
    for asked in &previous.permissions {
        match next
            .permissions
            .iter()
            .find(|permission| permission.id == asked.id)
        {
            None => changes.push(Change::PermissionResolved { id: asked.id }),
            // The reducer only adds and removes requests.
            Some(permission) if permission != asked => return None,
            Some(_) => {}
        }
    }
    for permission in &next.permissions {
        if !previous
            .permissions
            .iter()
            .any(|asked| asked.id == permission.id)
        {
            changes.push(Change::PermissionAsked {
                permission: permission.clone(),
            });
        }
    }
    if previous.usage != next.usage {
        changes.push(Change::Usage {
            usage: next.usage.clone(),
        });
    }
    // The reducer only adds and replaces activities; one that is gone needs
    // a snapshot.
    if previous
        .activities
        .iter()
        .any(|old| next.activity(&old.call_id).is_none())
    {
        return None;
    }
    for activity in &next.activities {
        if previous.activity(&activity.call_id) != Some(activity) {
            changes.push(Change::Activity {
                activity: activity.clone(),
            });
        }
    }
    // If truncation was caused by skipping a record, rather than dropping an
    // entry, only a snapshot can carry the flag accurately.
    if next.truncated
        && !previous.truncated
        && !changes
            .iter()
            .any(|change| matches!(change, Change::Truncate { .. }))
    {
        return None;
    }
    Some(changes)
}

#[cfg(test)]
mod tests;
