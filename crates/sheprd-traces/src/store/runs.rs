//! When each session worked: runs from a prompt to the end of its answer.
use super::{COLUMNS, Store, read_transaction, session};
use crate::{Result, Session, model::EventKind};
use rusqlite::params;
use serde::Serialize;
use sheprd_client::herdr::AgentKind;
use std::collections::HashMap;

/// A session silent for longer than this was cut off, or its computer slept.
/// A tool may well take minutes.
const SILENT: i64 = 20 * 60_000;
/// A session whose last event is a reply has finished its turn once this
/// passes with no tool call after it.
const SETTLED: i64 = 60_000;
/// Turns this close are one run.
const CLOSE: i64 = 5_000;
/// The most sessions one read returns, the latest first to be kept.
pub(crate) const MOST: usize = 5_000;

/// Which sessions [`Store::runs`] reads.
#[derive(Clone, Copy, Debug, Default)]
pub struct RunsQuery<'a> {
    /// Unix milliseconds: work from here to `now`.
    pub since: i64,
    pub now: i64,
    pub host: Option<&'a str>,
    pub agent: Option<AgentKind>,
    /// This computer's id. Any host indexed here counts as this computer too.
    pub local: Option<&'a str>,
    /// Leave out this computer's own sessions.
    pub remote: bool,
}

/// One stretch of work, in Unix milliseconds.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Run {
    pub start: i64,
    /// `None` while it goes on.
    pub end: Option<i64>,
}

/// A session and when it worked, oldest run first.
#[derive(Clone, Debug, Serialize)]
pub struct SessionRuns {
    #[serde(flatten)]
    pub session: Session,
    /// Whether it ran on this computer.
    pub local: bool,
    pub runs: Vec<Run>,
}

/// What [`Store::runs`] found.
#[derive(Clone, Debug, Default, Serialize)]
pub struct FoundRuns {
    /// In order of their first run.
    pub sessions: Vec<SessionRuns>,
    /// Whether more sessions matched than one read returns: those updated
    /// longest ago are missing.
    pub truncated: bool,
}

#[derive(Default)]
struct Runs {
    done: Vec<Run>,
    /// The run under way: its start, its last event, and whether that was a
    /// reply.
    open: Option<(i64, i64, bool)>,
}

impl Runs {
    fn event(&mut self, at: i64, kind: EventKind) {
        let replied = kind == EventKind::Agent;
        if let Some((start, last, ended)) = self.open {
            let next_turn = kind == EventKind::User && ended && at - last > CLOSE;
            if at - last <= SILENT && !next_turn {
                self.open = Some((start, at, replied));
                return;
            }
            self.close(start, last);
        }
        self.open = Some((at, at, replied));
    }

    fn close(&mut self, start: i64, last: i64) {
        self.done.push(Run {
            start,
            // One second at least, so a lone prompt is seen at all.
            end: Some(last.max(start + 1000)),
        });
    }

    fn finish(mut self, now: i64) -> Vec<Run> {
        if let Some((start, last, replied)) = self.open {
            if now - last > if replied { SETTLED } else { SILENT } {
                self.close(start, last);
            } else {
                self.done.push(Run { start, end: None });
            }
        }
        self.done
    }
}

impl Store {
    /// The sessions with events in the query's window and when each worked,
    /// in order of their first run. Only event times and kinds are read,
    /// which one index covers.
    pub fn runs(&self, query: &RunsQuery<'_>) -> Result<FoundRuns> {
        let tx = read_transaction(&self.connection)?;
        let mut statement = tx.prepare_cached(&format!(
            "SELECT {COLUMNS}, h.kind = 'local' OR s.host_id IS ?3
             FROM sessions s JOIN hosts h USING (host_id)
             WHERE s.updated_at >= ?1 AND (?2 IS NULL OR s.host_id = ?2)
             AND (?4 IS NULL OR s.agent = ?4)
             AND NOT (?5 AND (h.kind = 'local' OR s.host_id IS ?3))
             ORDER BY s.updated_at DESC LIMIT {MOST} + 1"
        ))?;
        let rows = statement.query_map(
            params![
                query.since,
                query.host,
                query.local,
                query.agent.map(AgentKind::name),
                query.remote,
            ],
            |row| Ok((session(row)?, row.get::<_, bool>(20)?)),
        )?;
        let mut sessions = HashMap::new();
        let mut truncated = false;
        for (at, row) in rows.enumerate() {
            if at >= MOST {
                truncated = true;
                break;
            }
            if let (Some(session), local) = row? {
                sessions.insert(session.id.clone(), (session, local, Runs::default()));
            }
        }
        if sessions.is_empty() {
            return Ok(FoundRuns::default());
        }
        // The blocks of one message share a time: `id` keeps them in the order
        // they were written, and that index has it, unlike `seq`.
        let mut statement = tx.prepare_cached(
            "SELECT session_id, at, kind FROM events
             WHERE at >= ?1 AND at <= ?2 ORDER BY at, id",
        )?;
        let mut rows = statement.query(params![query.since, query.now])?;
        while let Some(row) = rows.next()? {
            let id = row.get_ref(0)?.as_str().unwrap_or_default();
            let Some((_, _, runs)) = sessions.get_mut(id) else {
                continue;
            };
            let kind = row.get_ref(2)?.as_str().unwrap_or_default();
            if let Some(kind) = EventKind::parse(kind) {
                runs.event(row.get(1)?, kind);
            }
        }
        let mut found: Vec<SessionRuns> = sessions
            .into_values()
            .map(|(session, local, runs)| SessionRuns {
                session,
                local,
                runs: runs.finish(query.now),
            })
            .filter(|session| !session.runs.is_empty())
            .collect();
        found.sort_by(|a, b| {
            (a.runs[0].start, &a.session.id).cmp(&(b.runs[0].start, &b.session.id))
        });
        Ok(FoundRuns {
            sessions: found,
            truncated,
        })
    }
}
