//! Provider-agnostic cloud VM lifecycle trait, shared catalog/request types,
//! and common JSON HTTP helper used by DigitalOcean, Hetzner, Linode, and Vultr.

use super::{
    bootstrap::{read_body, sleep_interruptible},
    error::{Error, Result},
    providers::{DigitalOceanProvider, HetznerProvider, LinodeProvider, VultrProvider},
    sizes::{ServerProvider, ServerRegion, ServerSize, ServerSummary, SshKeySummary},
};
use serde::{Deserialize, Serialize};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const IP_POLL_INTERVAL: Duration = Duration::from_secs(3);
const IP_POLL_TIMEOUT: Duration = Duration::from_secs(180);

/// Account catalog loaded once a provider credential is saved or entered.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccountCatalog {
    pub sizes: Vec<ServerSize>,
    pub regions: Vec<ServerRegion>,
    pub ssh_keys: Vec<SshKeySummary>,
    pub servers: Vec<ServerSummary>,
}

/// Provider-agnostic request to provision one Ubuntu 24.04 VM with `cloud-init`.
#[derive(Clone, Debug)]
pub struct CreateServerRequest {
    pub name: String,
    pub region: String,
    pub size: String,
    pub ssh_keys: Vec<SshKeySummary>,
    pub user_data: String,
}

/// Uniform cloud VM lifecycle contract implemented by each VPS provider.
pub trait ServerDeployProvider: Send + Sync {
    fn kind(&self) -> ServerProvider;
    fn fetch_catalog(&self, token: &str) -> Result<AccountCatalog>;
    fn list_servers(&self, token: &str) -> Result<Vec<ServerSummary>>;
    fn create_server(&self, token: &str, req: &CreateServerRequest) -> Result<ServerSummary>;
    fn get_server(&self, token: &str, id: &str) -> Result<ServerSummary>;
    fn destroy_server(&self, token: &str, id: &str) -> Result<()>;
}

/// Returns the production client implementation for `provider`.
pub fn provider_client(provider: ServerProvider) -> Box<dyn ServerDeployProvider> {
    match provider {
        ServerProvider::DigitalOcean => Box::new(DigitalOceanProvider::default()),
        ServerProvider::Hetzner => Box::new(HetznerProvider::default()),
        ServerProvider::Linode => Box::new(LinodeProvider::default()),
        ServerProvider::Vultr => Box::new(VultrProvider::default()),
    }
}

/// Polls any provider until the server is running/active with a valid public IPv4.
pub fn wait_for_public_ip(
    provider: &dyn ServerDeployProvider,
    token: &str,
    server_id: &str,
    cancelled: &AtomicBool,
) -> Result<ServerSummary> {
    let deadline = Instant::now() + IP_POLL_TIMEOUT;
    loop {
        if cancelled.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let server = provider.get_server(token, server_id)?;
        if server.is_ready() {
            return Ok(server);
        }
        if Instant::now() >= deadline {
            return Err(Error::NoPublicIp);
        }
        sleep_interruptible(IP_POLL_INTERVAL, cancelled)?;
    }
}

/// Minimal bearer-authenticated JSON HTTP helper shared by all 4 providers.
#[derive(Clone, Debug)]
pub(super) struct HttpClient {
    base_url: String,
    agent: ureq::Agent,
}

impl HttpClient {
    pub(super) fn new(base_url: impl Into<String>) -> Self {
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

    pub(super) fn get_json<T: for<'de> Deserialize<'de>>(
        &self,
        token: &str,
        path: &str,
    ) -> Result<T> {
        let url = format!("{}{path}", self.base_url);
        let mut response = self
            .agent
            .get(&url)
            .header("Authorization", &format!("Bearer {token}"))
            .header("Accept", "application/json")
            .call()
            .map_err(|e| Error::Network(e.to_string()))?;
        decode_json(&mut response)
    }

    pub(super) fn post_json<B: Serialize, T: for<'de> Deserialize<'de>>(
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
            .header("Accept", "application/json")
            .send(&payload)
            .map_err(|e| Error::Network(e.to_string()))?;
        decode_json(&mut response)
    }

    pub(super) fn delete(&self, token: &str, path: &str) -> Result<()> {
        let url = format!("{}{path}", self.base_url);
        let mut response = self
            .agent
            .delete(&url)
            .header("Authorization", &format!("Bearer {token}"))
            .call()
            .map_err(|e| Error::Network(e.to_string()))?;
        let status = response.status().as_u16();
        if status == 204 || status == 200 || status == 202 || status == 404 {
            return Ok(());
        }
        let body = read_body(&mut response);
        Err(Error::provider(status, parse_error_message(&body, status)))
    }
}

fn decode_json<T: for<'de> Deserialize<'de>>(
    response: &mut ureq::http::Response<ureq::Body>,
) -> Result<T> {
    let status = response.status().as_u16();
    let body = read_body(response);
    if !(200..300).contains(&status) {
        return Err(Error::provider(status, parse_error_message(&body, status)));
    }
    serde_json::from_str(&body).map_err(|e| Error::Format(e.to_string()))
}

/// Extracts human-readable error messages across DigitalOcean (`message`),
/// Hetzner (`error.message`), Linode (`errors[0].reason`), and Vultr (`error`).
pub(super) fn parse_error_message(body: &str, status: u16) -> String {
    #[derive(Deserialize)]
    struct NestedError {
        #[serde(default)]
        message: Option<String>,
    }
    #[derive(Deserialize)]
    struct LinodeReason {
        #[serde(default)]
        reason: Option<String>,
    }
    #[derive(Deserialize)]
    struct AnyError {
        #[serde(default)]
        message: Option<String>,
        #[serde(default)]
        error: Option<serde_json::Value>,
        #[serde(default)]
        errors: Vec<LinodeReason>,
    }
    if let Ok(parsed) = serde_json::from_str::<AnyError>(body) {
        if let Some(msg) = parsed.message.filter(|m| !m.trim().is_empty()) {
            return msg;
        }
        if let Some(err_val) = parsed.error {
            if let Some(s) = err_val.as_str().filter(|s| !s.trim().is_empty()) {
                return s.to_owned();
            }
            if let Ok(nested) = serde_json::from_value::<NestedError>(err_val)
                && let Some(m) = nested.message.filter(|m| !m.trim().is_empty())
            {
                return m;
            }
        }
        if let Some(reason) = parsed
            .errors
            .into_iter()
            .find_map(|e| e.reason)
            .filter(|m| !m.trim().is_empty())
        {
            return reason;
        }
    }
    format!("HTTP {status}")
}
