//! Each SSH device's pull requests as that device reads them: its own
//! daemon's badges, from Sheprd's lookups there or the daemon's own, made
//! with the accounts signed in there. So a device signed in to another
//! GitHub account than this computer, or to another forge, still shows its
//! pull requests here, and no credential leaves it.
//!
//! A host is asked over SSH, as `remote::host_push` is, by running its
//! `sheprd-remote-control pull-requests`, which asks the daemon running
//! there. Nothing is installed to ask: a host without the program, with one
//! too old to know the verb, or without a daemon prints nothing, and its
//! rows keep this computer's own lookups. So do those of a host whose report
//! nothing keeps current (`PullRequests::stands`). Windows copy each fresh report
//! into the pull request store (`apply`).

pub(crate) mod apply;
mod error;

use crate::teleport::Host;
pub(crate) use error::Error;
use gpui::{App, BorrowAppContext, EntityId, Global};
use sheprd_client::{ConnectTarget, ScriptLimits};
use sheprd_remote_control::control::pull_requests::PullRequests;
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

/// What `pull-requests` may print: at most 128 entries of each kind, each
/// bounded by `PullRequests::valid`.
const OUTPUT: u64 = 2 * 1024 * 1024;
/// How long a host may say nothing.
const IDLE: Duration = Duration::from_secs(20);
/// How often a host that answered is asked again.
const INTERVAL: Duration = Duration::from_secs(60);
/// How often a host that printed nothing is asked again: one without a
/// daemon rarely gains one.
const QUIET_INTERVAL: Duration = Duration::from_secs(300);
/// How long a report stands without a fresher one, through failed asks.
pub(crate) const FRESH: Duration = Duration::from_secs(300);
/// How long a window's reach counts without another: a closed window
/// stops telling.
const WINDOW_SILENCE: Duration = Duration::from_secs(30);

/// Finds the program as `host_push` does, without installing it.
pub(crate) const SCRIPT: &str = concat!(
    crate::remote::program::find_program!(),
    "\
if [ -x \"$program\" ]; then \"$program\" pull-requests 2>/dev/null || true; fi
"
);

/// Asks the host `target` reaches; `None` when no daemon there answered.
pub(crate) fn ask(
    target: &ConnectTarget,
    cancelled: &AtomicBool,
) -> Result<Option<PullRequests>, Error> {
    let host = Host::new(target).map_err(|_| Error::Unsupported)?;
    let mut output = Vec::new();
    host.stream(
        SCRIPT,
        &[][..],
        &mut output,
        ScriptLimits {
            output: OUTPUT,
            idle: IDLE,
        },
        cancelled,
    )
    .map_err(Error::Run)?;
    parse(&output)
}

/// The host's answer, validated; `None` when it printed nothing.
pub(crate) fn parse(output: &[u8]) -> Result<Option<PullRequests>, Error> {
    if output.iter().all(u8::is_ascii_whitespace) {
        return Ok(None);
    }
    let shown: PullRequests = serde_json::from_slice(output).map_err(Error::Answer)?;
    if !shown.valid() {
        return Err(Error::Invalid);
    }
    Ok(Some(shown))
}

/// A host's latest answer and when it came.
#[derive(Clone, Debug)]
pub(crate) struct Report {
    pub(crate) at: Instant,
    pub(crate) shown: Arc<PullRequests>,
}

/// The SSH devices one window reaches, and when it last said so.
struct Reach {
    targets: BTreeMap<String, ConnectTarget>,
    at: Instant,
}

#[derive(Debug, Default)]
struct Link {
    last: Option<Instant>,
    running: bool,
    /// The host printed nothing last time.
    quiet: bool,
}

/// Every reachable SSH device's latest report, shared by the windows.
#[derive(Default)]
pub(crate) struct HostPullRequests {
    /// The SSH devices each window can reach now, by endpoint ID. Windows
    /// connect at their own pace, so each keeps its own and devices are
    /// asked for when any window reaches them.
    windows: HashMap<EntityId, Reach>,
    links: HashMap<String, Link>,
    reports: HashMap<String, Report>,
}

impl Global for HostPullRequests {}

impl HostPullRequests {
    pub(crate) fn install(cx: &mut App) {
        cx.set_global(Self::default());
    }

    /// `id`'s report while it is fresh.
    pub(crate) fn report(cx: &App, id: &str) -> Option<Report> {
        let report = cx.try_global::<Self>()?.reports.get(id)?;
        (report.at.elapsed() < FRESH).then(|| report.clone())
    }

    /// Tells which SSH devices `window` can reach. Windows report every
    /// poll.
    pub(crate) fn reach(cx: &mut App, window: EntityId, targets: BTreeMap<String, ConnectTarget>) {
        if !cx.has_global::<Self>() {
            return;
        }
        let now = Instant::now();
        cx.update_global::<Self, _>(|this, _| this.reach_at(window, targets, now));
        Self::tick(cx);
    }

    fn reach_at(
        &mut self,
        window: EntityId,
        targets: BTreeMap<String, ConnectTarget>,
        now: Instant,
    ) {
        self.windows.insert(window, Reach { targets, at: now });
        self.windows
            .retain(|_, reach| now.duration_since(reach.at) < WINDOW_SILENCE);
        let reached = self.reached();
        // A link keeps its last ask while any window reaches its device or
        // an ask runs, so another window's narrower reach does not ask
        // again early. A device out of reach keeps its report until it
        // goes stale.
        self.links
            .retain(|id, link| link.running || reached.contains_key(id));
    }

    /// Every device some window reaches.
    fn reached(&self) -> BTreeMap<String, ConnectTarget> {
        self.windows
            .values()
            .flat_map(|reach| reach.targets.clone())
            .collect()
    }

    /// Starts the asks that are due.
    fn tick(cx: &mut App) {
        let Some(this) = cx.try_global::<Self>() else {
            return;
        };
        let due: Vec<(String, ConnectTarget)> = this
            .reached()
            .into_iter()
            .filter(|(id, _)| {
                let link = this.links.get(id);
                let interval = if link.is_some_and(|link| link.quiet) {
                    QUIET_INTERVAL
                } else {
                    INTERVAL
                };
                link.is_none_or(|link| {
                    !link.running
                        && link.last.is_none_or(|last| {
                            last.elapsed() >= crate::stagger::period(id, interval)
                        })
                })
            })
            .collect();
        for (id, target) in due {
            let link = cx.global_mut::<Self>().links.entry(id.clone()).or_default();
            link.running = true;
            link.last = Some(Instant::now());
            let task = cx
                .background_executor()
                .spawn(async move { ask(&target, &AtomicBool::new(false)) });
            cx.spawn(async move |cx| {
                let answer = task.await;
                cx.update(|cx| Self::answered(cx, &id, answer));
            })
            .detach();
        }
    }

    fn answered(cx: &mut App, id: &str, answer: Result<Option<PullRequests>, Error>) {
        if let Err(error) = &answer {
            tracing::debug!(id, %error, "Could not read a device's pull requests");
        }
        let now = Instant::now();
        let windows = cx.update_global::<Self, _>(|this, _| this.accept(id, answer, now));
        if windows.is_empty() {
            crate::redraw::count(cx, "skip.remote_pr");
        }
        for window in windows {
            crate::redraw::count(cx, "request.remote_pr");
            cx.notify(window);
        }
    }

    /// Renew freshness even when the badges and uncommitted file counts
    /// match. Only a changed report needs to wake windows using this host.
    fn accept(
        &mut self,
        id: &str,
        answer: Result<Option<PullRequests>, Error>,
        now: Instant,
    ) -> Vec<EntityId> {
        let link = self.links.entry(id.to_owned()).or_default();
        link.running = false;
        link.quiet = matches!(answer, Ok(None));
        // A report nothing there keeps current would hide the pull requests
        // this computer can read itself.
        // A signed-out host can still report a pencil. Keep those marks
        // without making that host the source of PR lookups.
        let answer = answer.map(|shown| {
            shown.filter(|report| {
                report.stands() || (report.live != Some(false) && !report.uncommitted.is_empty())
            })
        });
        let changed = match answer {
            Ok(Some(shown)) => {
                if let Some(old) = self.reports.get_mut(id)
                    && *old.shown == shown
                {
                    let stale = now.saturating_duration_since(old.at) >= FRESH;
                    old.at = now;
                    stale
                } else {
                    self.reports.insert(
                        id.to_owned(),
                        Report {
                            at: now,
                            shown: Arc::new(shown),
                        },
                    );
                    true
                }
            }
            Ok(None) => self.reports.remove(id).is_some(),
            // The per-window poll handles expiry even if every ask fails.
            Err(_) => false,
        };
        if !changed {
            return Vec::new();
        }
        self.windows
            .iter()
            .filter(|(_, reach)| {
                reach.targets.contains_key(id)
                    && now.saturating_duration_since(reach.at) < WINDOW_SILENCE
            })
            .map(|(window, _)| *window)
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn seed(cx: &mut App, id: &str, shown: PullRequests) {
        if !cx.has_global::<Self>() {
            Self::install(cx);
        }
        cx.global_mut::<Self>().reports.insert(
            id.to_owned(),
            Report {
                at: Instant::now(),
                shown: Arc::new(shown),
            },
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
