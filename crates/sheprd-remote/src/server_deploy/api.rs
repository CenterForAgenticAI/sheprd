//! DigitalOcean REST API v2 client and HTTPS bootstrap poller.
//! Runs blocking `ureq` calls; callers run them on a background worker.

use super::{
    error::{Error, Result},
    sizes::{
        DROPLET_IMAGE, DropletRegion, DropletSize, DropletSummary, RELAY_TAG, SERVER_TAG,
        SshKeySummary,
    },
};
use serde::{Deserialize, Serialize};
use std::{
    net::{IpAddr, ToSocketAddrs},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

pub const DIGITALOCEAN_API_BASE: &str = "https://api.digitalocean.com/v2";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_RESPONSE_BYTES: u64 = 4 * 1024 * 1024;
const IP_POLL_INTERVAL: Duration = Duration::from_secs(3);
const IP_POLL_TIMEOUT: Duration = Duration::from_secs(180);
const BOOTSTRAP_POLL_INTERVAL: Duration = Duration::from_secs(3);
const BOOTSTRAP_POLL_TIMEOUT: Duration = Duration::from_secs(420);

/// Account catalog loaded once a DigitalOcean token is saved or entered.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccountCatalog {
    pub sizes: Vec<DropletSize>,
    pub regions: Vec<DropletRegion>,
    pub ssh_keys: Vec<SshKeySummary>,
    pub droplets: Vec<DropletSummary>,
}

/// Request to create one DigitalOcean droplet.
#[derive(Clone, Debug, Serialize)]
pub struct CreateDropletRequest {
    pub name: String,
    pub region: String,
    pub size: String,
    pub image: String,
    pub monitoring: bool,
    pub tags: Vec<String>,
    pub ssh_keys: Vec<u64>,
    pub user_data: String,
}

impl CreateDropletRequest {
    pub fn new(
        name: String,
        region: String,
        size: String,
        ssh_keys: Vec<u64>,
        user_data: String,
    ) -> Self {
        Self {
            name,
            region,
            size,
            image: DROPLET_IMAGE.to_owned(),
            monitoring: true,
            tags: vec![SERVER_TAG.to_owned(), RELAY_TAG.to_owned()],
            ssh_keys,
            user_data,
        }
    }
}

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
    #[serde(default)]
    pub listen_token: String,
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

/// One server-side setup step reported directly by the droplet's cloud-init.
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

/// Minimal DigitalOcean client with injectable base URL for tests.
#[derive(Clone, Debug)]
pub struct Client {
    base_url: String,
    agent: ureq::Agent,
}

impl Default for Client {
    fn default() -> Self {
        Self::new(DIGITALOCEAN_API_BASE)
    }
}

impl Client {
    pub fn new(base_url: impl Into<String>) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(REQUEST_TIMEOUT))
            .http_status_as_error(false)
            .max_redirects(0)
            .build()
            .into();
        Self {
            base_url: base_url.into().trim_end_matches('/').to_owned(),
            agent,
        }
    }

    /// Verifies `token` and fetches live sizes (up to the biggest droplets),
    /// regions, SSH keys, and existing `sheprd-server` droplets.
    pub fn fetch_catalog(&self, token: &str) -> Result<AccountCatalog> {
        #[derive(Deserialize)]
        struct SizesResp {
            #[serde(default)]
            sizes: Vec<DropletSize>,
        }
        #[derive(Deserialize)]
        struct RegionsResp {
            #[serde(default)]
            regions: Vec<DropletRegion>,
        }
        #[derive(Deserialize)]
        struct KeysResp {
            #[serde(default)]
            ssh_keys: Vec<SshKeySummary>,
        }
        #[derive(Deserialize)]
        struct DropletsResp {
            #[serde(default)]
            droplets: Vec<RawDroplet>,
        }

        let sizes: SizesResp = self.get_json(token, "/sizes?per_page=200")?;
        let regions: RegionsResp = self.get_json(token, "/regions?per_page=200")?;
        let ssh_keys = self
            .get_json::<KeysResp>(token, "/account/keys?per_page=200")
            .map(|r| r.ssh_keys)
            .unwrap_or_default();
        let droplets = self
            .get_json::<DropletsResp>(
                token,
                &format!("/droplets?tag_name={SERVER_TAG}&per_page=100"),
            )
            .map(|r| {
                r.droplets
                    .into_iter()
                    .map(RawDroplet::into_summary)
                    .collect()
            })
            .unwrap_or_default();

        let mut available_regions: Vec<DropletRegion> = regions
            .regions
            .into_iter()
            .filter(|r| r.available)
            .collect();
        available_regions.sort_by(|a, b| a.slug.cmp(&b.slug));

        Ok(AccountCatalog {
            sizes: sizes.sizes,
            regions: available_regions,
            ssh_keys,
            droplets,
        })
    }

    pub fn list_droplets(&self, token: &str) -> Result<Vec<DropletSummary>> {
        #[derive(Deserialize)]
        struct DropletsResp {
            #[serde(default)]
            droplets: Vec<RawDroplet>,
        }
        let resp: DropletsResp = self.get_json(
            token,
            &format!("/droplets?tag_name={SERVER_TAG}&per_page=100"),
        )?;
        Ok(resp
            .droplets
            .into_iter()
            .map(RawDroplet::into_summary)
            .collect())
    }

    pub fn create_droplet(
        &self,
        token: &str,
        request: &CreateDropletRequest,
    ) -> Result<DropletSummary> {
        #[derive(Deserialize)]
        struct Resp {
            droplet: RawDroplet,
        }
        let resp: Resp = self.post_json(token, "/droplets", request)?;
        Ok(resp.droplet.into_summary())
    }

    pub fn get_droplet(&self, token: &str, id: u64) -> Result<DropletSummary> {
        #[derive(Deserialize)]
        struct Resp {
            droplet: RawDroplet,
        }
        let resp: Resp = self.get_json(token, &format!("/droplets/{id}"))?;
        Ok(resp.droplet.into_summary())
    }

    pub fn destroy_droplet(&self, token: &str, id: u64) -> Result<()> {
        let url = format!("{}/droplets/{id}", self.base_url);
        let mut response = self
            .agent
            .delete(&url)
            .header("Authorization", &format!("Bearer {token}"))
            .call()
            .map_err(|e| Error::Network(e.to_string()))?;
        let status = response.status().as_u16();
        if status == 204 || status == 200 || status == 404 {
            return Ok(());
        }
        let body = read_body(&mut response);
        Err(Error::provider(status, parse_error_message(&body, status)))
    }

    /// Polls DigitalOcean until the droplet is active with a public IPv4 address.
    pub fn wait_for_public_ip(
        &self,
        token: &str,
        droplet_id: u64,
        cancelled: &AtomicBool,
    ) -> Result<DropletSummary> {
        let deadline = Instant::now() + IP_POLL_TIMEOUT;
        loop {
            if cancelled.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            let droplet = self.get_droplet(token, droplet_id)?;
            if droplet.status == "active" && droplet.ipv4.is_some() {
                return Ok(droplet);
            }
            if Instant::now() >= deadline {
                return Err(Error::NoPublicIp);
            }
            sleep_interruptible(IP_POLL_INTERVAL, cancelled)?;
        }
    }

    /// Polls `GET {relay_url}/bootstrap/info` and `/bootstrap/status` with
    /// `Authorization: Bearer {secret}` until the server finishes installing
    /// Sheprd + relay and publishes its public bootstrap payload. When
    /// `expected_ip` is `Some`, verifies DNS for `relay_url`'s host resolves
    /// exclusively to that droplet IP before sending the bootstrap secret or
    /// trusting `/bootstrap/info` (defending against `sslip.io` DNS hijacking).
    pub fn poll_bootstrap(
        &self,
        relay_url: &str,
        bootstrap_secret: &str,
        expected_ip: Option<&str>,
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
            if let Some(ip) = expected_ip
                && !verify_host_resolves_to_ip(base, ip)?
            {
                if Instant::now() >= deadline {
                    return Err(Error::BootstrapTimeout {
                        minutes: BOOTSTRAP_POLL_TIMEOUT.as_secs() / 60,
                    });
                }
                sleep_interruptible(BOOTSTRAP_POLL_INTERVAL, cancelled)?;
                continue;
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

    fn get_json<T: for<'de> Deserialize<'de>>(&self, token: &str, path: &str) -> Result<T> {
        let url = format!("{}{path}", self.base_url);
        let mut response = self
            .agent
            .get(&url)
            .header("Authorization", &format!("Bearer {token}"))
            .call()
            .map_err(|e| Error::Network(e.to_string()))?;
        decode_json_response(&mut response)
    }

    fn post_json<B: Serialize, T: for<'de> Deserialize<'de>>(
        &self,
        token: &str,
        path: &str,
        body: &B,
    ) -> Result<T> {
        let url = format!("{}{path}", self.base_url);
        let payload = serde_json::to_vec(body).map_err(|e| Error::Format(e.to_string()))?;
        let mut response = self
            .agent
            .post(&url)
            .header("Authorization", &format!("Bearer {token}"))
            .header("Content-Type", "application/json")
            .send(&payload)
            .map_err(|e| Error::Network(e.to_string()))?;
        decode_json_response(&mut response)
    }
}

fn decode_json_response<T: for<'de> Deserialize<'de>>(
    response: &mut ureq::http::Response<ureq::Body>,
) -> Result<T> {
    let status = response.status().as_u16();
    let body = read_body(response);
    if !(200..300).contains(&status) {
        return Err(Error::provider(status, parse_error_message(&body, status)));
    }
    serde_json::from_str(&body).map_err(|e| Error::Format(e.to_string()))
}

fn read_body(response: &mut ureq::http::Response<ureq::Body>) -> String {
    response
        .body_mut()
        .with_config()
        .limit(MAX_RESPONSE_BYTES)
        .read_to_string()
        .unwrap_or_default()
}

fn parse_error_message(body: &str, status: u16) -> String {
    #[derive(Deserialize)]
    struct DoError {
        message: Option<String>,
    }
    serde_json::from_str::<DoError>(body)
        .ok()
        .and_then(|e| e.message)
        .filter(|m| !m.trim().is_empty())
        .unwrap_or_else(|| format!("HTTP {status}"))
}

fn sleep_interruptible(duration: Duration, cancelled: &AtomicBool) -> Result<()> {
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

/// Ensures every DNS answer for `host` matches the expected droplet IP.
pub(crate) fn verify_resolved_ips(host: &str, expected: IpAddr, resolved: &[IpAddr]) -> Result<()> {
    if let Some(bad) = resolved.iter().find(|addr| **addr != expected) {
        return Err(Error::BootstrapFailed(format!(
            "DNS for {host} resolved to {bad}, expected droplet IP {expected}"
        )));
    }
    Ok(())
}

/// Resolves `relay_url`'s host and verifies all returned IPs match `expected_ip`.
/// Returns `Ok(false)` on transient DNS unavailability (retryable), `Ok(true)` when
/// verified, or `Err(Error::BootstrapFailed)` if DNS points to any unexpected IP.
fn verify_host_resolves_to_ip(relay_url: &str, expected_ip: &str) -> Result<bool> {
    let expected: IpAddr = expected_ip
        .parse()
        .map_err(|_| Error::BootstrapFailed(format!("invalid droplet IP: {expected_ip}")))?;
    let host = relay_url
        .split("://")
        .nth(1)
        .unwrap_or(relay_url)
        .split('/')
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("");
    if host.is_empty() {
        return Err(Error::BootstrapFailed("missing relay hostname".to_owned()));
    }
    let Ok(addrs) = (host, 443).to_socket_addrs() else {
        return Ok(false);
    };
    let ips: Vec<IpAddr> = addrs.map(|a| a.ip()).collect();
    if ips.is_empty() {
        return Ok(false);
    }
    verify_resolved_ips(host, expected, &ips)?;
    Ok(true)
}

#[derive(Deserialize)]
struct RawDroplet {
    id: u64,
    name: String,
    status: String,
    #[serde(default)]
    memory: u32,
    #[serde(default)]
    vcpus: u32,
    #[serde(default)]
    size_slug: String,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    region: Option<RawRegion>,
    #[serde(default)]
    networks: Option<RawNetworks>,
}

#[derive(Deserialize)]
struct RawRegion {
    slug: String,
}

#[derive(Deserialize)]
struct RawNetworks {
    #[serde(default)]
    v4: Vec<RawNetworkV4>,
}

#[derive(Deserialize)]
struct RawNetworkV4 {
    ip_address: String,
    #[serde(rename = "type")]
    kind: String,
}

impl RawDroplet {
    fn into_summary(self) -> DropletSummary {
        let ipv4 = self
            .networks
            .and_then(|n| n.v4.into_iter().find(|net| net.kind == "public"))
            .map(|net| net.ip_address);
        DropletSummary {
            id: self.id,
            name: self.name,
            status: self.status,
            region: self.region.map(|r| r.slug).unwrap_or_default(),
            size_slug: self.size_slug,
            vcpus: self.vcpus,
            memory_mb: self.memory,
            ipv4,
            created_at: self.created_at,
        }
    }
}
