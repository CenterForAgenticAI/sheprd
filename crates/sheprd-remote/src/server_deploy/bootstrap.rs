//! Provider-agnostic HTTPS bootstrap poller for newly provisioned Sheprd
//! servers running our `#cloud-config` setup script.

use super::error::{Error, Result};
use serde::{Deserialize, Serialize};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_RESPONSE_BYTES: u64 = 4 * 1024 * 1024;
const BOOTSTRAP_POLL_INTERVAL: Duration = Duration::from_secs(3);
const BOOTSTRAP_POLL_TIMEOUT: Duration = Duration::from_secs(420);

/// Public server bootstrap metadata fetched once over Let's Encrypt HTTPS
/// (`GET https://<domain>/bootstrap/info`) with `Authorization: Bearer <secret>`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BootstrapInfo {
    pub computer: String,
    pub relay: String,
    pub fingerprint: String,
    pub route: String,
    pub identity: String,
    #[serde(default)]
    pub relays: Vec<String>,
    #[serde(default)]
    pub device: Option<String>,
    #[serde(default)]
    pub desktop: Option<serde_json::Value>,
}

/// Execution state of a single server-side bootstrap step reported by
/// `GET https://<domain>/bootstrap/status`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BootstrapStepState {
    Pending,
    Running,
    Done,
    Failed,
    #[serde(other)]
    Unknown,
}

/// One server-side setup step reported directly by the server's cloud-init.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BootstrapStep {
    pub id: String,
    pub label: String,
    pub state: BootstrapStepState,
}

/// Provider-agnostic live provisioning status fetched from
/// `GET https://<domain>/bootstrap/status` with `Authorization: Bearer <secret>`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BootstrapStatus {
    pub phase: String,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub progress: u8,
    #[serde(default)]
    pub steps: Vec<BootstrapStep>,
    #[serde(default)]
    pub error: Option<String>,
}

/// Polls a newly deployed server's `/healthz`, `/bootstrap/status`, and
/// `/bootstrap/info` endpoints regardless of which cloud provider hosts it.
#[derive(Clone, Debug)]
pub struct BootstrapPoller {
    agent: ureq::Agent,
}

impl Default for BootstrapPoller {
    fn default() -> Self {
        Self::new()
    }
}

impl BootstrapPoller {
    pub fn new() -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(REQUEST_TIMEOUT))
            .http_status_as_error(false)
            .max_redirects(0)
            .build()
            .into();
        Self { agent }
    }

    pub fn poll_bootstrap(
        &self,
        relay_url: &str,
        bootstrap_secret: &str,
        cancelled: &AtomicBool,
        on_relay_up: impl Fn(),
        on_status: impl Fn(BootstrapStatus),
    ) -> Result<BootstrapInfo> {
        let base = relay_url.trim_end_matches('/');
        let info_url = format!("{base}/bootstrap/info");
        let status_url = format!("{base}/bootstrap/status");
        let health_url = format!("{base}/healthz");
        let deadline = Instant::now() + BOOTSTRAP_POLL_TIMEOUT;
        let auth_header = format!("Bearer {bootstrap_secret}");
        let mut relay_notified = false;
        let mut last_status: Option<BootstrapStatus> = None;

        loop {
            if cancelled.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            if let Ok(mut resp) = self
                .agent
                .get(&info_url)
                .header("Authorization", &auth_header)
                .call()
                && resp.status().as_u16() == 200
            {
                let body = read_body(&mut resp);
                if let Ok(info) = serde_json::from_str::<BootstrapInfo>(&body)
                    && !info.route.is_empty()
                    && !info.identity.is_empty()
                    && !info.fingerprint.is_empty()
                {
                    return Ok(info);
                }
            }
            if let Ok(mut resp) = self
                .agent
                .get(&status_url)
                .header("Authorization", &auth_header)
                .call()
                && resp.status().as_u16() == 200
            {
                let body = read_body(&mut resp);
                if let Ok(status) = serde_json::from_str::<BootstrapStatus>(&body) {
                    if status.phase == "failed" {
                        let detail = status
                            .error
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or_else(|| {
                                if status.message.trim().is_empty() {
                                    "cloud-init reported a failure".to_owned()
                                } else {
                                    status.message.clone()
                                }
                            });
                        return Err(Error::BootstrapFailed(detail));
                    }
                    if last_status.as_ref() != Some(&status) {
                        last_status = Some(status.clone());
                        on_status(status);
                    }
                }
            }
            if !relay_notified
                && let Ok(mut resp) = self.agent.get(&health_url).call()
                && resp.status().as_u16() == 200
            {
                let text = read_body(&mut resp);
                if text.trim() == "ok" {
                    relay_notified = true;
                    on_relay_up();
                }
            }
            if Instant::now() >= deadline {
                return Err(Error::BootstrapTimeout {
                    minutes: BOOTSTRAP_POLL_TIMEOUT.as_secs() / 60,
                });
            }
            sleep_interruptible(BOOTSTRAP_POLL_INTERVAL, cancelled)?;
        }
    }
}

pub(super) fn read_body(response: &mut ureq::http::Response<ureq::Body>) -> String {
    response
        .body_mut()
        .with_config()
        .limit(MAX_RESPONSE_BYTES)
        .read_to_string()
        .unwrap_or_default()
}

pub(super) fn sleep_interruptible(duration: Duration, cancelled: &AtomicBool) -> Result<()> {
    let step = Duration::from_millis(200);
    let end = Instant::now() + duration;
    while Instant::now() < end {
        if cancelled.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let remaining = end.saturating_duration_since(Instant::now());
        thread::sleep(remaining.min(step));
    }
    Ok(())
}
