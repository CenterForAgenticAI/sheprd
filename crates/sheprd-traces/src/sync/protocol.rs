use super::{
    Batch, Error, MAX_EVENTS, MAX_RECORDS, MAX_USAGE, PROTOCOL, Peer, retention,
    snapshot::{self, Stream},
    storage, tags,
};
use crate::{Result, Store};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::io::{BufRead, Read, Write};

/// Bounds both stdin and stdout, including JSON escaping and metadata.
pub const MAX_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    protocol: u32,
    id: String,
    sender: String,
    receiver: Option<String>,
    pull: i64,
    push: Batch,
    tags_pull: i64,
    tags_push: tags::Batch,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    protocol: u32,
    id: String,
    replica: String,
    host_id: Option<String>,
    body: Reply,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Reply {
    Reset,
    Exchanged {
        accepted: i64,
        batch: Batch,
        tags_accepted: i64,
        tags: tags::Batch,
    },
}

pub fn encode(value: &impl Serialize) -> std::result::Result<Vec<u8>, Error> {
    let bytes = serde_json::to_vec(value)?;
    if bytes.len() > MAX_BYTES {
        return Err(Error::Limit);
    }
    Ok(bytes)
}

pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> std::result::Result<T, Error> {
    if bytes.len() > MAX_BYTES {
        return Err(Error::Limit);
    }
    Ok(serde_json::from_slice(bytes)?)
}

/// One exchange over the caller's authenticated channel. Never listens on a port.
pub fn serve(store: &mut Store, input: impl Read, mut output: impl Write) -> Result<()> {
    let mut bytes = Vec::new();
    input
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(Error::Io)?;
    let response = store.sync_respond(decode(&bytes)?)?;
    output.write_all(&encode(&response)?).map_err(Error::Io)?;
    output.flush().map_err(Error::Io)?;
    Ok(())
}

/// Multiple exchanges over one long-lived authenticated channel, framed as
/// newline-delimited JSON (one request line, one response line) until EOF.
pub fn serve_stream(store: &mut Store, input: impl BufRead, output: impl Write) -> Result<()> {
    serve_stream_while(store, input, output, || Ok(true))
}

/// Recheck the host policy after each blocking read, before importing a
/// request or disclosing any data to a previously connected peer.
pub fn serve_stream_while(
    store: &mut Store,
    mut input: impl BufRead,
    mut output: impl Write,
    mut allowed: impl FnMut() -> Result<bool>,
) -> Result<()> {
    let mut line = Vec::new();
    loop {
        line.clear();
        let read = (&mut input)
            .take(MAX_BYTES as u64 + 1)
            .read_until(b'\n', &mut line)
            .map_err(Error::Io)?;
        if read == 0 {
            return Ok(());
        }
        if line.len() > MAX_BYTES {
            return Err(Error::Limit.into());
        }
        while matches!(line.last(), Some(b'\n' | b'\r')) {
            line.pop();
        }
        if line.is_empty() {
            continue;
        }
        if !allowed()? {
            return Ok(());
        }
        let response = store.sync_respond(decode(&line)?)?;
        let mut encoded = encode(&response)?;
        encoded.push(b'\n');
        output.write_all(&encoded).map_err(Error::Io)?;
        output.flush().map_err(Error::Io)?;
    }
}

impl Store {
    /// Last acknowledged exchange for every host route this index has contacted.
    pub fn sync_peers(&self) -> Result<Vec<Peer>> {
        let mut statement = self.connection.prepare_cached("SELECT route,replica,received,sent,synced_at,host_id,tags_received,tags_sent FROM trace_peers ORDER BY route LIMIT 256")?;
        Ok(statement
            .query_map([], peer_row)?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn sync_request(&self, route: &str) -> Result<Request> {
        if !self.replicate {
            return Err(crate::Error::ReplicationDisabled);
        }
        if route.len() > 4096 {
            return Err(Error::Limit.into());
        }
        let tx = crate::store::read_transaction(&self.connection)?;
        let peer = peer(&tx, route)?;
        let sent = peer.as_ref().map_or(0, |p| p.sent);
        let stream =
            snapshot::load(&tx, &format!("out:{route}"))?.unwrap_or_else(|| Stream::direct(sent));
        let push = if stream.position < retention::floor(&tx)? {
            // The read-only lane cannot create a snapshot. Complete this
            // exchange without advancing, then prepare page one on the writer.
            Batch {
                start: sent,
                through: sent,
                more: true,
                records: vec![],
            }
        } else {
            stream.export(&tx)?
        };
        let request = Request {
            protocol: PROTOCOL,
            id: uuid::Uuid::new_v4().to_string(),
            sender: storage::identity(&tx)?,
            receiver: peer.as_ref().map(|peer| peer.replica.clone()),
            pull: peer.as_ref().map_or(0, |peer| peer.received),
            push,
            tags_pull: peer.as_ref().map_or(0, |peer| peer.tags_received),
            tags_push: tags::export(&tx, peer.as_ref().map_or(0, |peer| peer.tags_sent))?,
        };
        tx.commit()?;
        Ok(request)
    }

    pub fn sync_respond(&mut self, request: Request) -> Result<Response> {
        if !self.replicate {
            return Err(crate::Error::ReplicationDisabled);
        }
        if request.protocol != PROTOCOL {
            return Err(Error::Protocol(request.protocol).into());
        }
        uuid(&request.id)?;
        uuid(&request.sender)?;
        if let Some(receiver) = &request.receiver {
            uuid(receiver)?
        }
        validate(&request.push)?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let replica = storage::identity(&tx)?;
        if request.sender == replica {
            return Err(Error::Invalid("cannot sync a store with itself").into());
        }
        let key = format!(
            "in:{}:{}",
            request.sender,
            request.receiver.as_deref().unwrap_or_default()
        );
        let current = snapshot::load(&tx, &key)?;
        // A per-caller receiver UUID binds acknowledgements to this handshake
        // and lets a legacy caller recognise a reset after history expires.
        let (replica, body) = if let Some(stream) = current
            && request.pull >= stream.ack
        {
            if request.pull != stream.ack && request.pull != stream.offered {
                return Err(Error::Invalid("unoffered journal cursor").into());
            }
            storage::import(&tx, &request.push)?;
            tags::import(&tx, &request.tags_push)?;
            // Import may have frozen references in this retry page.
            let mut stream = snapshot::load(&tx, &key)?.ok_or(Error::Correlation)?;
            stream.advance(&tx, request.pull)?;
            let batch = stream.export(&tx)?;
            stream.offered = batch.through;
            stream.save(&tx, &key)?;
            (
                stream.receiver,
                Reply::Exchanged {
                    accepted: request.push.through,
                    batch,
                    tags_accepted: request.tags_push.through,
                    tags: tags::export(&tx, request.tags_pull)?,
                },
            )
        } else {
            if request.pull < 0 {
                return Err(Error::Invalid("journal cursor").into());
            }
            let mut stream = Stream::start(&tx)?;
            stream.receiver = uuid::Uuid::new_v4().to_string();
            let key = format!("in:{}:{}", request.sender, stream.receiver);
            stream.save(&tx, &key)?;
            // Each authenticated channel can name arbitrary caller UUIDs.
            // Bound their retained retry pages, even without local writes.
            tx.execute(
                "DELETE FROM trace_streams WHERE key IN (
                SELECT key FROM trace_streams WHERE key GLOB 'in:*' AND key!=?1
                ORDER BY touched DESC,key LIMIT -1 OFFSET 255)",
                [&key],
            )?;
            (stream.receiver, Reply::Reset)
        };
        let response = Response {
            protocol: PROTOCOL,
            id: request.id,
            replica,
            host_id: tags::local_host(&tx)?,
            body,
        };
        // Never commit a response that cannot be sent within the wire bound.
        encode(&response)?;
        if matches!(response.body, Reply::Exchanged { .. }) {
            retention::maintain(&tx)?;
        }
        tx.commit()?;
        retention::reclaim(&self.connection);
        Ok(response)
    }

    pub fn sync_complete(
        &mut self,
        route: &str,
        request: &Request,
        response: Response,
        now: i64,
    ) -> Result<bool> {
        if !self.replicate {
            return Err(crate::Error::ReplicationDisabled);
        }
        validate(&request.push)?;
        if response.protocol != PROTOCOL {
            return Err(Error::Protocol(response.protocol).into());
        }
        uuid(&response.replica)?;
        if let Some(id) = &response.host_id {
            text(id, 512)?;
        }
        if response.id != request.id || response.replica == request.sender {
            return Err(Error::Correlation.into());
        }
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current = peer(&tx, route)?;
        if current.as_ref().map(|peer| peer.replica.as_str()) != request.receiver.as_deref()
            || current.as_ref().map_or(0, |peer| peer.sent) != request.push.start
            || current.as_ref().map_or(0, |peer| peer.received) != request.pull
            || current.as_ref().map_or(0, |peer| peer.tags_received) != request.tags_pull
            || current.as_ref().map_or(0, |peer| peer.tags_sent) != request.tags_push.start
        {
            return Err(Error::Correlation.into());
        }
        if storage::identity(&tx)? != request.sender {
            return Err(Error::Correlation.into());
        }
        let key = format!("out:{route}");
        let (received, sent, tags_received, tags_sent, synced_at, more) = match response.body {
            Reply::Reset => {
                if request.receiver.as_deref() == Some(response.replica.as_str()) {
                    return Err(Error::Correlation.into());
                }
                Stream::start(&tx)?.save(&tx, &key)?;
                (0, 0, 0, 0, None, true)
            }
            Reply::Exchanged {
                accepted,
                batch,
                tags_accepted,
                tags,
            } => {
                if request.receiver.as_deref() != Some(response.replica.as_str())
                    || accepted != request.push.through
                    || batch.start != request.pull
                    || tags_accepted != request.tags_push.through
                    || tags.start != request.tags_pull
                {
                    return Err(Error::Correlation.into());
                }
                let mut stream = snapshot::load(&tx, &key)?
                    .unwrap_or_else(|| Stream::direct(request.push.start));
                if stream.position < retention::floor(&tx)? {
                    stream = Stream::start(&tx)?;
                } else {
                    // The request may have crossed a reset or an index rebuild.
                    let expected = stream.export(&tx)?;
                    if expected.start != request.push.start
                        || accepted > expected.through
                        || !expected.records.starts_with(&request.push.records)
                        || accepted - request.push.start != request.push.records.len() as i64
                    {
                        return Err(Error::Correlation.into());
                    }
                    stream.advance(&tx, accepted)?;
                }
                stream.save(&tx, &key)?;
                storage::import(&tx, &batch)?;
                tags::import(&tx, &tags)?;
                (
                    batch.through,
                    stream.ack,
                    tags.through,
                    tags_accepted,
                    Some(now),
                    batch.more || request.push.more || tags.more || request.tags_push.more,
                )
            }
        };
        tx.execute(
            "INSERT INTO trace_peers(route,replica,received,sent,synced_at,host_id,tags_received,tags_sent) VALUES (?1,?2,?3,?4,?5,?6,?7,?8) ON CONFLICT(route) DO UPDATE SET replica=?2,received=?3,sent=?4,synced_at=?5,host_id=?6,tags_received=?7,tags_sent=?8",
            params![route,response.replica,received,sent,synced_at,response.host_id,tags_received,tags_sent],
        )?;
        let stream = snapshot::load(&tx, &key)?.ok_or(Error::Correlation)?;
        let pending = stream.position < storage::journal_end(&tx)?;
        let tags_pending: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM trace_host_tags WHERE position > ?1)",
            [tags_sent],
            |row| row.get(0),
        )?;
        retention::maintain(&tx)?;
        tx.commit()?;
        retention::reclaim(&self.connection);
        Ok(more || pending || tags_pending)
    }
}

fn peer(connection: &rusqlite::Connection, route: &str) -> Result<Option<Peer>> {
    Ok(connection
        .query_row(
            "SELECT route,replica,received,sent,synced_at,host_id,tags_received,tags_sent FROM trace_peers WHERE route=?1",
            [route],
            peer_row,
        )
        .optional()?)
}

fn peer_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Peer> {
    Ok(Peer {
        route: row.get(0)?,
        replica: row.get(1)?,
        received: row.get(2)?,
        sent: row.get(3)?,
        synced_at: row.get(4)?,
        host_id: row.get(5)?,
        tags_received: row.get(6)?,
        tags_sent: row.get(7)?,
    })
}

fn uuid(text: &str) -> std::result::Result<(), Error> {
    if text.len() != 36 || uuid::Uuid::parse_str(text).is_err() {
        return Err(Error::Invalid("replica identity"));
    }
    Ok(())
}

fn text(value: &str, limit: usize) -> std::result::Result<(), Error> {
    if value.len() > limit || value.contains('\0') {
        return Err(Error::Limit);
    }
    Ok(())
}

pub(super) fn validate(batch: &Batch) -> std::result::Result<(), Error> {
    if batch.records.len() > MAX_RECORDS
        || batch.start < 0
        || batch.start.checked_add(batch.records.len() as i64) != Some(batch.through)
    {
        return Err(Error::Invalid("batch cursor or length"));
    }
    for record in &batch.records {
        uuid(&record.origin)?;
        uuid(&record.generation.replica)?;
        if record.sequence <= 0
            || record.version.clock <= 0
            || record.generation.clock <= 0
            || record.version.replica != record.origin
            || record.generation > record.version
            || record.events.len() > MAX_EVENTS
            || record.usage.len() > MAX_USAGE
        {
            return Err(Error::Invalid("record version"));
        }
        for usage in &record.usage {
            let t = &usage.tokens;
            if usage.model.len() > crate::usage::MAX_MODEL
                || usage.at < 0
                || [
                    t.input,
                    t.cache_write_5m,
                    t.cache_write_1h,
                    t.cache_read,
                    t.output,
                    t.reasoning,
                ]
                .into_iter()
                .any(|count| !(0..=1_000_000_000_000).contains(&count))
            {
                return Err(Error::Limit);
            }
        }
        let s = &record.session;
        if [
            s.messages,
            s.user_messages,
            s.tool_calls,
            s.errors,
            s.tokens_in,
            s.tokens_out,
        ]
        .into_iter()
        .any(|count| !(0..=1_000_000_000_000).contains(&count))
        {
            return Err(Error::Limit);
        }
        if s.id.is_empty()
            || s.host_id != record.host.id
            || s.host != record.host.label
            || super::account(&s.user) != super::account(&record.host.user)
        {
            return Err(Error::Invalid("session host"));
        }
        for value in [&s.id, &s.host_id, &s.host, &s.user, &record.host.os] {
            text(value, 512)?
        }
        text(&s.native_id, 4096)?;
        for value in [&s.title, &s.model, &s.cwd, &s.branch, &s.agent_version]
            .into_iter()
            .flatten()
        {
            text(value, 512)?
        }
        for event in &record.events {
            if event.seq < 0 || event.seq == i64::MAX {
                return Err(Error::Invalid("event sequence"));
            }
            text(&event.text, crate::parse::MAX_TEXT)?;
            if let Some(tool) = &event.tool {
                text(tool, 512)?
            }
        }
        if record
            .events
            .windows(2)
            .any(|pair| pair[0].seq >= pair[1].seq)
        {
            return Err(Error::Invalid("event order"));
        }
    }
    Ok(())
}
