//! A reset starts an independent protocol-3 origin. Older receivers require
//! consecutive origin sequences AND a witness for each logical clock tick.
//! Walk the live index by key, keeping one retryable page per recovering peer.
//! Replay the tail from the position captured before the walk, including any
//! changes to sessions already visited.
use crate::sync::{
    BATCH_BYTES, Batch, Error, MAX_EVENTS, MAX_RECORDS, MAX_USAGE, Record, Stamp,
    journal::{self, Entry},
    storage,
};
use crate::{
    Host, Result,
    store::{events_on, session_on, usage::usage_on},
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

#[derive(Default, Serialize, Deserialize)]
struct Walk {
    id: String,
    events: Option<i64>,
    usage: Option<i64>,
    clock: i64,
    target: i64,
    page: Vec<Entry>,
}

impl Walk {
    // Only the sequence and clock change across a run of metadata records.
    // Reuse the session and host instead of fetching both for every tick.
    fn push_witnesses(
        &mut self,
        mut record: Record,
        ack: i64,
        through: i64,
        bytes: &mut usize,
    ) -> Result<()> {
        while self.page.len() < MAX_RECORDS && self.clock < through {
            record.sequence = ack + self.page.len() as i64 + 1;
            record.version.clock = self.clock + 1;
            let size = serde_json::to_vec(&record).map_err(Error::Json)?.len();
            if size > BATCH_BYTES {
                return Err(Error::Limit.into());
            }
            if *bytes + size > BATCH_BYTES {
                break;
            }
            *bytes += size;
            self.clock += 1;
            self.page.push(Entry::frozen(record.clone()));
        }
        Ok(())
    }
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Stream {
    pub(super) receiver: String,
    origin: Option<String>,
    walk: Option<Walk>,
    #[serde(skip)]
    pub(super) ack: i64,
    #[serde(skip)]
    pub(super) offered: i64,
    #[serde(skip)]
    pub(super) position: i64,
}

pub(super) fn load(db: &Connection, key: &str) -> Result<Option<Stream>> {
    let row: Option<(i64, i64, i64, String)> = db
        .query_row(
            "SELECT ack,offered,position,stream FROM trace_streams WHERE key=?1",
            [key],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let Some((ack, offered, position, json)) = row else {
        return Ok(None);
    };
    Ok(Some(Stream {
        ack,
        offered,
        position,
        ..serde_json::from_str(&json).map_err(Error::Json)?
    }))
}

// All native generations come from v4 UUIDs. A synthetic version at the same
// clock must sort above its generation even for a high-valued v4 identity.
pub(super) fn origin(id: uuid::Uuid) -> String {
    uuid::Uuid::from_u128(id.as_u128() | 0xffff_ffff_ffff_8000_0000_0000_0000_0000).to_string()
}

pub(super) fn projected(id: &str) -> bool {
    id.starts_with("ffffffff-ffff-") && matches!(id.as_bytes().get(14), Some(b'c' | b'd'))
}

impl Stream {
    pub(super) fn direct(position: i64) -> Self {
        Self {
            ack: position,
            offered: position,
            position,
            ..Self::default()
        }
    }

    pub(super) fn start(tx: &Transaction<'_>) -> Result<Self> {
        let mut stream = Self::direct(0);
        if crate::sync::retention::floor(tx)? > 0 {
            stream.position = storage::journal_end(tx)?;
            stream.origin = Some(origin(uuid::Uuid::new_v4()));
            stream.walk = Some(Walk {
                target: tx.query_row("SELECT clock FROM trace_replica", [], |r| r.get(0))?,
                ..Walk::default()
            });
            stream.fill(tx)?;
        }
        Ok(stream)
    }

    pub(super) fn save(&self, tx: &Transaction<'_>, key: &str) -> Result<()> {
        tx.execute(
            "INSERT INTO trace_streams VALUES(?1,?2,?3,?4,?5,unixepoch(),?6)
            ON CONFLICT(key) DO UPDATE SET ack=?2,offered=?3,position=?4,recovering=?5,stream=?6,touched=unixepoch()
            WHERE (ack,offered,position,stream) IS NOT (?2,?3,?4,?6)",
            params![
                key,
                self.ack,
                self.offered,
                self.position,
                self.walk.is_some(),
                serde_json::to_string(self).map_err(Error::Json)?
            ],
        )?;
        Ok(())
    }

    pub(super) fn advance(&mut self, tx: &Transaction<'_>, through: i64) -> Result<()> {
        if through == self.ack {
            return Ok(());
        }
        if let Some(walk) = &self.walk {
            if through - self.ack != walk.page.len() as i64 {
                return Err(Error::Correlation.into());
            }
            self.ack = through;
            self.fill(tx)?;
        } else {
            self.position = self
                .position
                .checked_add(through - self.ack)
                .ok_or(Error::Limit)?;
            self.ack = through;
        }
        Ok(())
    }

    pub(super) fn export(&self, db: &Connection) -> Result<Batch> {
        let mut batch = Batch {
            start: self.ack,
            through: self.ack,
            more: false,
            records: vec![],
        };
        if let Some(walk) = &self.walk {
            for entry in &walk.page {
                batch.records.push(entry.clone().read(db)?);
            }
            batch.through += batch.records.len() as i64;
            batch.more = true;
            return Ok(batch);
        }
        let end = storage::journal_end(db)?;
        let mut bytes = 0;
        let mut position = self.position;
        // A delayed acknowledgement must still name the page offered,
        // even if the sender appended between a lost reply and its retry.
        let retry = self.offered > self.ack;
        while position < end
            && batch.records.len() < MAX_RECORDS
            && (!retry || batch.through < self.offered)
        {
            let mut record = journal::at(db, position + 1)?;
            if let Some(origin) = &self.origin {
                record.origin.clone_from(origin);
                record.version.replica.clone_from(origin);
                record.sequence = batch.through + 1;
            }
            bytes += serde_json::to_vec(&record).map_err(Error::Json)?.len();
            if bytes > BATCH_BYTES {
                if batch.records.is_empty() {
                    return Err(Error::Limit.into());
                }
                break;
            }
            batch.records.push(record);
            batch.through += 1;
            position += 1;
        }
        batch.more = position < end;
        Ok(batch)
    }

    fn fill(&mut self, tx: &Transaction<'_>) -> Result<()> {
        let (Some(walk), Some(origin)) = (&mut self.walk, &self.origin) else {
            return Ok(());
        };
        walk.page.clear();
        let mut bytes = 0;
        while walk.page.len() < MAX_RECORDS {
            if walk.events.is_none() && walk.usage.is_none() {
                let next: Option<String> = tx.query_row(
                    "SELECT session_id FROM trace_versions WHERE session_id>?1 ORDER BY session_id LIMIT 1",
                    [&walk.id], |r| r.get(0),
                ).optional()?;
                let Some(next) = next else {
                    if walk.id.is_empty() && walk.clock < walk.target {
                        let raw: String =
                            tx.query_row("SELECT witness FROM trace_retention", [], |r| r.get(0))?;
                        let mut witness: Record =
                            serde_json::from_str(&raw).map_err(Error::Json)?;
                        witness.origin.clone_from(origin);
                        witness.version.replica.clone_from(origin);
                        walk.push_witnesses(witness, self.ack, walk.target, &mut bytes)?;
                    }
                    break;
                };
                walk.id = next;
                walk.events = Some(0);
                walk.usage = Some(0);
            }
            let session = session_on(tx, &walk.id)?.ok_or(Error::Gap)?;
            let host = Host {
                id: session.host_id.clone(),
                label: session.host.clone(),
                user: session.user.clone(),
                os: tx.query_row(
                    "SELECT os FROM hosts WHERE host_id=?1",
                    [&session.host_id],
                    |r| r.get(0),
                )?,
            };
            let (generation, version) = storage::versions(tx, &walk.id)?.ok_or(Error::Gap)?;
            let mut record = Record {
                origin: origin.clone(),
                sequence: self.ack + walk.page.len() as i64 + 1,
                version: Stamp {
                    replica: origin.clone(),
                    clock: version.clock,
                },
                generation,
                host,
                session,
                events: vec![],
                usage: vec![],
            };
            let mut events = walk.events;
            let mut usage = walk.usage;
            // The real record can supply the last tick if it reaches the target.
            let through = if version.clock < walk.target {
                walk.target
            } else {
                version.clock.saturating_sub(1)
            };
            if walk.clock < through {
                record.generation = Stamp {
                    clock: 1,
                    replica: uuid::Uuid::nil().to_string(),
                };
                walk.push_witnesses(record.without_nul(), self.ack, through, &mut bytes)?;
                if walk.clock < through {
                    break;
                }
                continue;
            }
            let clock = walk.clock.max(version.clock);
            if let Some(from) = events {
                record.events = events_on(tx, &walk.id, from, MAX_EVENTS)?;
                events = if record.events.len() == MAX_EVENTS {
                    record.events.last().and_then(|e| e.seq.checked_add(1))
                } else {
                    None
                };
            }
            if events.is_none()
                && record.events.is_empty()
                && let Some(from) = usage
            {
                record.usage = usage_on(tx, &walk.id, from, MAX_USAGE)?;
                usage = if record.usage.len() == MAX_USAGE {
                    record.usage.last().and_then(|u| u.seq.checked_add(1))
                } else {
                    None
                };
            }
            // An exact multiple of the chunk size needs a lookahead, but
            // no extra metadata record once this session has been sent.
            if record.events.is_empty()
                && record.usage.is_empty()
                && events.is_none()
                && usage.is_none()
                && (walk.events != Some(0) || walk.usage != Some(0))
            {
                walk.events = None;
                walk.usage = None;
                continue;
            }
            let mut record = record.without_nul();
            // A page can combine rows originally sent in separate records.
            // Escaping control characters can multiply their encoded size.
            let mut size = serde_json::to_vec(&record).map_err(Error::Json)?.len();
            while size > BATCH_BYTES {
                if record.events.len() > 1 {
                    let split = record.events.len() / 2;
                    events = Some(record.events[split].seq);
                    record.events.truncate(split);
                } else if record.usage.len() > 1 {
                    let split = record.usage.len() / 2;
                    usage = Some(record.usage[split].seq);
                    record.usage.truncate(split);
                } else {
                    return Err(Error::Limit.into());
                }
                size = serde_json::to_vec(&record).map_err(Error::Json)?.len();
            }
            bytes += size;
            if bytes > BATCH_BYTES && !walk.page.is_empty() {
                break;
            }
            walk.page.push(Entry::new(tx, record)?);
            walk.clock = clock;
            walk.events = events;
            walk.usage = usage;
        }
        if walk.page.is_empty() {
            self.walk = None
        }
        Ok(())
    }
}

pub(super) fn freeze(tx: &Transaction<'_>, id: &str) -> Result<()> {
    let mut query = tx.prepare("SELECT key FROM trace_streams WHERE recovering=1")?;
    let keys = query.query_map([], |row| row.get::<_, String>(0))?;
    for key in keys {
        let key = key?;
        let Some(mut stream) = load(tx, &key)? else {
            continue;
        };
        if let Some(walk) = &mut stream.walk
            && walk.page.iter().any(|e| e.references(id))
        {
            for entry in &mut walk.page {
                if entry.references(id) {
                    *entry = Entry::frozen(entry.clone().read(tx)?)
                }
            }
            stream.save(tx, &key)?;
        }
    }
    Ok(())
}
