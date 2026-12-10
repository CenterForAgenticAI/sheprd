//! `GET /api/v2/usage/activity`: token usage and its estimated cost over a
//! range, read from this computer's traces index, for the phones' Usage
//! screens. The index holds this computer's sessions and those replicated
//! from the machines it connects to. Without an index yet the summary is
//! empty, never an error.

use super::{ApiError, Device, Shared};
use axum::{
    Json,
    extract::{Query as Params, State},
    http::StatusCode,
};
use serde::Deserialize;
use sheprd_traces::{
    Store,
    usage::summary::{Query, Range, Summary},
};

/// The widest offset from UTC any time zone has, in minutes.
const MAX_OFFSET_MINUTES: i64 = 14 * 60;
/// The longest host id a phone may filter by.
const MAX_HOST: usize = 256;

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error("range must be 24h, 7d, 30d, or 90d")]
    Range,
    #[error("tz must be an offset from UTC in minutes")]
    Offset,
    #[error("host is too long")]
    Host,
    #[error("no state directory for the traces index")]
    NoIndex,
    #[error("could not read token usage: {0}")]
    Read(#[from] sheprd_traces::Error),
    #[error("reading token usage stopped")]
    Stopped,
}

impl Error {
    pub(super) fn status(&self) -> StatusCode {
        match self {
            Self::Range | Self::Offset | Self::Host => StatusCode::BAD_REQUEST,
            Self::NoIndex | Self::Read(_) | Self::Stopped => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct Request {
    range: Option<String>,
    /// The phone's offset from UTC in minutes, east positive.
    tz: Option<i64>,
    host: Option<String>,
}

impl Request {
    fn query(self, now: i64) -> Result<Query, Error> {
        let range = match self.range.as_deref() {
            Some(name) => Range::parse(name).ok_or(Error::Range)?,
            None => Range::default(),
        };
        let minutes = self.tz.unwrap_or_default();
        if !(-MAX_OFFSET_MINUTES..=MAX_OFFSET_MINUTES).contains(&minutes) {
            return Err(Error::Offset);
        }
        let host = self.host.filter(|host| !host.is_empty());
        if host.as_ref().is_some_and(|host| host.len() > MAX_HOST) {
            return Err(Error::Host);
        }
        Ok(Query::ending(range, now, minutes * 60_000, host))
    }
}

pub(super) async fn get(
    State(_state): State<Shared>,
    _device: Device,
    Params(request): Params<Request>,
) -> Result<Json<Summary>, ApiError> {
    let query = request.query(super::now_ms() as i64)?;
    let summary = tokio::task::spawn_blocking(move || read(&query))
        .await
        .map_err(|_| Error::Stopped)??;
    Ok(Json(summary))
}

fn read(query: &Query) -> Result<Summary, Error> {
    let path = sheprd_traces::path().ok_or(Error::NoIndex)?;
    match Store::open_read_only(&path)? {
        Some(store) => Ok(store.usage_summary(query)?),
        None => Ok(Summary::empty(query)),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn request(range: Option<&str>, tz: Option<i64>, host: Option<&str>) -> Request {
        Request {
            range: range.map(Into::into),
            tz,
            host: host.map(Into::into),
        }
    }

    #[test]
    fn requests_name_a_range_an_offset_and_maybe_a_machine() {
        let now = 1_794_916_800_000;
        let query = request(Some("7d"), Some(60), Some("box"))
            .query(now)
            .unwrap();
        assert_eq!(
            query,
            Query::ending(Range::Week, now, 3_600_000, Some("box".into()))
        );
        let query = request(None, None, Some("")).query(now).unwrap();
        assert_eq!(query, Query::ending(Range::Month, now, 0, None));
        assert!(matches!(
            request(Some("1y"), None, None).query(now),
            Err(Error::Range)
        ));
        assert!(matches!(
            request(None, Some(15 * 60), None).query(now),
            Err(Error::Offset)
        ));
        let long = "h".repeat(MAX_HOST + 1);
        assert!(matches!(
            request(None, None, Some(&long)).query(now),
            Err(Error::Host)
        ));
    }

    #[test]
    fn an_empty_summary_has_every_point() {
        let query = Query::ending(Range::Week, 1_794_916_800_000, 0, None);
        let summary = Summary::empty(&query);
        assert_eq!(summary.totals.processed, 0);
        assert_eq!(summary.series.len(), 7);
    }
}
