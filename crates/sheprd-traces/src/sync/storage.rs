//! Durable journal, migration, and idempotent import, all under SQLite transactions.
use crate::sync::{Batch, Error, MAX_EVENTS, MAX_USAGE, Record, Stamp, journal, snapshot};
use crate::{
    Event, Host, Result,
    store::{
        events_on, insert_events, session_on,
        usage::{self, usage_on},
    },
    usage::Usage,
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

pub(crate) const OWNS_SESSION: &str =
    "SELECT EXISTS(SELECT 1 FROM file_cursors WHERE session_id=?1)";

const SCHEMA: &str = "
CREATE TABLE trace_replica (id INTEGER PRIMARY KEY CHECK(id = 1), replica TEXT NOT NULL, clock INTEGER NOT NULL);
CREATE TABLE trace_heads (origin TEXT PRIMARY KEY, sequence INTEGER NOT NULL);
CREATE TABLE trace_versions (
    session_id TEXT PRIMARY KEY, gen_clock INTEGER NOT NULL, gen_replica TEXT NOT NULL,
    clock INTEGER NOT NULL, replica TEXT NOT NULL
);
CREATE TABLE trace_peers (
    route TEXT PRIMARY KEY, replica TEXT NOT NULL, received INTEGER NOT NULL,
    sent INTEGER NOT NULL, synced_at INTEGER
);
";

pub(crate) fn migrate(tx: &Transaction<'_>, replicate: bool) -> Result<()> {
    tx.execute_batch(SCHEMA)?;
    tx.execute_batch(journal::SCHEMA)?;
    tx.execute(
        "INSERT INTO trace_replica VALUES (1, ?1, 0)",
        [uuid::Uuid::new_v4().to_string()],
    )?;
    if !replicate {
        tx.execute_batch(PENDING)?;
        tx.execute(
            "INSERT OR IGNORE INTO trace_pending SELECT session_id FROM sessions",
            [],
        )?;
        return Ok(());
    }
    // Seed schema-1 history in bounded pages, atomically with the migration.
    let mut after = String::new();
    loop {
        let id: Option<String> = tx
            .query_row(
                "SELECT session_id FROM sessions WHERE session_id > ?1 ORDER BY session_id LIMIT 1",
                [&after],
                |row| row.get(0),
            )
            .optional()?;
        let Some(id) = id else { break };
        republish_session(tx, &id)?;
        after = id;
    }
    Ok(())
}

// Only local-only indexes need this table. Keep one id per changed session,
// even for a replacement, without copying its transcript into the journal.
pub(crate) const PENDING: &str = "
    CREATE TABLE IF NOT EXISTS trace_pending(session_id TEXT PRIMARY KEY) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS trace_local_revision(id INTEGER PRIMARY KEY CHECK(id=1), revision INTEGER NOT NULL);";

pub(crate) fn defer(tx: &Transaction<'_>, id: &str) -> Result<()> {
    tx.execute("INSERT OR IGNORE INTO trace_pending VALUES (?1)", [id])?;
    // Invalidate cached peaks on appends and replacements without advancing
    // the causal clock or generating a record that could reach a peer.
    tx.execute(
        "INSERT INTO trace_local_revision VALUES (1, 1)
         ON CONFLICT(id) DO UPDATE SET revision = revision + 1",
        [],
    )?;
    Ok(())
}

/// Start a fresh generation for each changed session when sharing resumes.
/// Each committed session is removed atomically so interrupted work can resume.
pub(crate) fn resume(connection: &mut Connection) -> Result<()> {
    if !connection.table_exists(None, "trace_pending")? {
        return Ok(());
    }
    loop {
        let tx = connection.transaction()?;
        let id: Option<String> = tx
            .query_row("SELECT session_id FROM trace_pending LIMIT 1", [], |row| {
                row.get(0)
            })
            .optional()?;
        let Some(id) = id else { break };
        republish_session(&tx, &id)?;
        tx.execute("DELETE FROM trace_pending WHERE session_id=?1", [id])?;
        crate::sync::retention::maintain(&tx)?;
        tx.commit()?;
        crate::sync::retention::reclaim(connection);
    }
    Ok(())
}

fn republish_session(tx: &Transaction<'_>, id: &str) -> Result<()> {
    let Some(session) = session_on(tx, id)? else {
        return Ok(());
    };
    let os = tx.query_row(
        "SELECT os FROM hosts WHERE host_id = ?1",
        [&session.host_id],
        |row| row.get(0),
    )?;
    let host = Host {
        id: session.host_id,
        label: session.host,
        user: session.user,
        os,
    };
    republish(tx, &host, id)
}

/// Journals everything kept of `id` again: its events, then its usage.
fn republish(tx: &Transaction<'_>, host: &Host, id: &str) -> Result<()> {
    let mut from = 0;
    loop {
        let events = events_on(tx, id, from, MAX_EVENTS)?;
        record_local(tx, host, id, &events, &[], from == 0)?;
        let Some(last) = events.last() else { break };
        from = last.seq.checked_add(1).ok_or(Error::Limit)?;
        if events.len() < MAX_EVENTS {
            break;
        }
    }
    let mut from = 0;
    loop {
        let rows = usage_on(tx, id, from, MAX_USAGE)?;
        let Some(last) = rows.last() else { break };
        from = last.seq.checked_add(1).ok_or(Error::Limit)?;
        record_local(tx, host, id, &[], &rows, false)?;
        if rows.len() < MAX_USAGE {
            break;
        }
    }
    Ok(())
}

pub(crate) fn identity(connection: &Connection) -> Result<String> {
    Ok(connection.query_row(
        "SELECT replica FROM trace_replica WHERE id = 1",
        [],
        |row| row.get(0),
    )?)
}

pub(super) fn versions(connection: &Connection, id: &str) -> Result<Option<(Stamp, Stamp)>> {
    Ok(connection.query_row(
        "SELECT gen_clock, gen_replica, clock, replica FROM trace_versions WHERE session_id = ?1",
        [id], |row| Ok((
            Stamp { clock: row.get(0)?, replica: row.get(1)? },
            Stamp { clock: row.get(2)?, replica: row.get(3)? },
        )),
    ).optional()?)
}

fn set_versions(tx: &Transaction<'_>, id: &str, generation: &Stamp, version: &Stamp) -> Result<()> {
    tx.execute(
        "INSERT INTO trace_versions VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(session_id) DO UPDATE SET gen_clock=?2, gen_replica=?3, clock=?4, replica=?5",
        params![
            id,
            generation.clock,
            generation.replica,
            version.clock,
            version.replica
        ],
    )?;
    Ok(())
}

pub(crate) fn record_local(
    tx: &Transaction<'_>,
    host: &Host,
    id: &str,
    events: &[Event],
    usage: &[Usage],
    reset: bool,
) -> Result<()> {
    let replica = identity(tx)?;
    let clock: i64 = tx.query_row("SELECT clock FROM trace_replica WHERE id = 1", [], |row| {
        row.get(0)
    })?;
    let clock = clock.checked_add(1).ok_or(Error::Limit)?;
    tx.execute("UPDATE trace_replica SET clock=?1 WHERE id=1", [clock])?;
    let version = Stamp {
        clock,
        replica: replica.clone(),
    };
    let generation = match versions(tx, id)? {
        Some((generation, _)) if !reset => generation,
        _ => version.clone(),
    };
    let Some(session) = session_on(tx, id)? else {
        return Err(Error::Invalid("missing local session").into());
    };
    set_versions(tx, id, &generation, &version)?;
    let write = |events: &[Event], usage: &[Usage]| -> Result<()> {
        let sequence = head(tx, &replica)?.checked_add(1).ok_or(Error::Limit)?;
        let record = Record {
            origin: replica.clone(),
            sequence,
            version: version.clone(),
            generation: generation.clone(),
            host: host.clone(),
            session: session.clone(),
            events: events.to_vec(),
            usage: usage.to_vec(),
        };
        append(tx, &record)
    };
    // Keep the common case in one record. Split large imports into the same
    // bounded pieces as before, including usage backfills without events.
    if events.len() <= MAX_EVENTS && usage.len() <= MAX_EVENTS {
        return write(events, usage);
    }
    for chunk in events.chunks(MAX_EVENTS) {
        write(chunk, &[])?;
    }
    for chunk in usage.chunks(MAX_USAGE) {
        write(&[], chunk)?;
    }
    Ok(())
}

fn head(connection: &Connection, origin: &str) -> Result<i64> {
    Ok(connection
        .query_row(
            "SELECT sequence FROM trace_heads WHERE origin=?1",
            [origin],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(0))
}

fn append(tx: &Transaction<'_>, record: &Record) -> Result<()> {
    journal::insert(tx, record.clone(), None)?;
    set_head(tx, record)
}

fn set_head(tx: &Transaction<'_>, record: &Record) -> Result<()> {
    tx.execute(
        "INSERT INTO trace_heads VALUES (?1, ?2) ON CONFLICT(origin) DO UPDATE SET sequence=?2",
        params![record.origin, record.sequence],
    )?;
    Ok(())
}

pub(crate) fn journal_end(connection: &Connection) -> Result<i64> {
    Ok(connection.query_row(
        "SELECT coalesce((SELECT seq FROM sqlite_sequence WHERE name='trace_journal'),0)",
        [],
        |row| row.get(0),
    )?)
}

pub(crate) fn import(tx: &Transaction<'_>, batch: &Batch) -> Result<()> {
    crate::sync::protocol::validate(batch)?;
    let local = identity(tx)?;
    let forward = snapshot::origin(uuid::Uuid::new_v5(
        &uuid::Uuid::NAMESPACE_OID,
        local.as_bytes(),
    ));
    let mut rebase = std::collections::BTreeSet::new();
    let mut owns_session = tx.prepare_cached(OWNS_SESSION)?;
    for record in &batch.records {
        let sequence = head(tx, &record.origin)?;
        if record.sequence <= sequence {
            // Heads survive compaction. Never apply a replay, even if
            // the original bytes have aged out of the delivery window.
            if let Some(accepted) = journal::lookup(tx, &record.origin, record.sequence)?
                && accepted != *record
            {
                return Err(Error::Conflict.into());
            }
            continue;
        }
        if record.origin == local || record.origin == forward {
            return Err(Error::Conflict.into());
        }
        if record.sequence != sequence.checked_add(1).ok_or(Error::Limit)? {
            return Err(Error::Gap.into());
        }
        let clock: i64 = tx.query_row("SELECT clock FROM trace_replica WHERE id=1", [], |row| {
            row.get(0)
        })?;
        // Forwarded journals retain causal order. A new clock can only be the
        // successor of a clock already received, not an arbitrary peer value
        // that could exhaust the local counter and prevent future writes.
        if record.version.clock > clock.saturating_add(1) {
            return Err(Error::Gap.into());
        }
        let projected = snapshot::projected(&record.origin);
        let witness = projected && record.generation.replica == uuid::Uuid::nil().to_string();
        let mut changed = false;
        if witness {
            if !record.events.is_empty() || !record.usage.is_empty() || record.generation.clock != 1
            {
                return Err(Error::Invalid("clock witness").into());
            }
            // An interrupted first snapshot can leave us with a clock but
            // no sessions. Keep one metadata-only record so the next peer
            // can still reconstruct that clock after the prefix expires.
            if clock == 0 {
                tx.execute(
                    "UPDATE trace_retention SET witness=?1",
                    [serde_json::to_string(record).map_err(Error::Json)?],
                )?;
            }
        } else if owns_session.query_row([&record.session.id], |row| row.get::<_, bool>(0))? {
            // After an index rebuild the local files remain authoritative.
            // Learn the old clock, then republish their current contents above
            // it rather than letting a stale replica restore a truncated file.
            if versions(tx, &record.session.id)?.is_some_and(|(generation, version)| {
                record.generation > generation
                    || (record.generation == generation
                        && (record.version.clock > version.clock
                            || (!projected && record.version > version)))
            }) {
                rebase.insert(record.session.id.clone());
            }
        } else {
            changed = apply(tx, record)?;
        }
        tx.execute(
            "UPDATE trace_replica SET clock=max(clock, ?1) WHERE id=1",
            [record.version.clock],
        )?;
        if projected {
            // A snapshot can overlap arbitrarily with previous deliveries.
            // Forward only new state on a contiguous local stream, otherwise
            // two recovering peers could keep re-originating each other's echoes.
            set_head(tx, record)?;
            if changed || clock < record.version.clock {
                let mut copy = record.clone();
                copy.origin.clone_from(&forward);
                copy.version.replica.clone_from(&forward);
                copy.sequence = head(tx, &forward)?.checked_add(1).ok_or(Error::Limit)?;
                append(tx, &copy)?;
            }
        } else {
            append(tx, record)?;
        }
    }
    for id in rebase {
        republish_session(tx, &id)?;
    }
    Ok(())
}

fn apply(tx: &Transaction<'_>, record: &Record) -> Result<bool> {
    let s = &record.session;
    let known = versions(tx, &s.id)?;
    if known
        .as_ref()
        .is_some_and(|(generation, _)| record.generation < *generation)
    {
        return Ok(false);
    }
    if let Some(existing) = session_on(tx, &s.id)?
        && (existing.host_id != s.host_id
            || existing.agent != s.agent
            || crate::sync::account(&existing.user) != crate::sync::account(&s.user))
    {
        return Err(Error::Conflict.into());
    }
    let newer_generation = known
        .as_ref()
        .is_none_or(|(generation, _)| record.generation > *generation);
    if newer_generation {
        if known.is_some() {
            journal::freeze(tx, &s.id)?;
        }
        tx.execute("DELETE FROM events WHERE session_id=?1", [&s.id])?;
        usage::delete(tx, &s.id)?;
    }
    let newer_version = newer_generation
        || known
            .as_ref()
            .is_none_or(|(_, v)| record.version.clock > v.clock);
    if newer_generation
        || known
            .as_ref()
            .is_none_or(|(_, version)| record.version >= *version)
    {
        tx.execute(
            "INSERT INTO hosts(host_id,label,os,kind) VALUES (?1,?2,?3,'peer')
             ON CONFLICT(host_id) DO UPDATE SET label=?2,os=?3 WHERE kind != 'local'",
            params![record.host.id, record.host.label, record.host.os],
        )?;
        tx.execute(
            "INSERT INTO sessions(session_id,host_id,agent,native_id,user,title,model,cwd,branch,agent_version,started_at,updated_at,tokens_in,tokens_out,visibility)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)
             ON CONFLICT(session_id) DO UPDATE SET native_id=?4,title=?6,model=?7,cwd=?8,branch=?9,agent_version=?10,started_at=?11,updated_at=?12,tokens_in=?13,tokens_out=?14,visibility=?15",
            params![s.id,s.host_id,s.agent.name(),s.native_id,s.user,s.title,s.model,s.cwd,s.branch,s.agent_version,s.started_at,s.updated_at,s.tokens_in,s.tokens_out,s.visibility.as_str()],
        )?;
        set_versions(tx, &s.id, &record.generation, &record.version)?;
    }
    let added = insert_events(tx, &s.id, &record.events, newer_generation)?;
    let before = tx.total_changes();
    usage::insert(tx, &s.id, &record.usage)?;
    Ok(newer_version || added > 0 || tx.total_changes() > before)
}
