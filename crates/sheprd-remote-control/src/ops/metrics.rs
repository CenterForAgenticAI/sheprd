//! `metrics.history`: what this host's daemon recorded, read from its files,
//! so the history also answers while the daemon is down.

use crate::load::metrics::{History, recorded_in};
use sheprd_client::link::{
    Refusal, RefusalKind,
    ops::{Metrics, MetricsRange},
};
use std::time::SystemTime;

pub(super) fn history(range: MetricsRange) -> Result<Metrics, Refusal> {
    let dir = crate::app::enroll::default_state_dir().ok_or_else(|| {
        Refusal::new(
            RefusalKind::Failed,
            "this host has no state directory".to_owned(),
        )
    })?;
    let dir = recorded_in(&dir);
    let now = SystemTime::now();
    let history = History::read(&dir);
    let mut metrics = history.view(range, now);
    crate::load::history::Store::open(&dir).fill(range, now, history.loads(), &mut metrics);
    Ok(metrics)
}
