//! Backwards-compatible DigitalOcean client facade over `DigitalOceanProvider`
//! and `BootstrapPoller`. New code should use `ServerDeployProvider` and
//! `provider_client(provider)` directly.

pub use super::bootstrap::{
    BootstrapInfo, BootstrapPoller, BootstrapStatus, BootstrapStep, BootstrapStepState,
};
pub use super::provider::{AccountCatalog, CreateServerRequest};
pub use super::providers::DIGITALOCEAN_API_BASE;

use super::{
    error::Result,
    provider::{ServerDeployProvider, wait_for_public_ip},
    providers::DigitalOceanProvider,
    sizes::{ServerSummary, SshKeySummary},
};
use std::sync::atomic::AtomicBool;

/// DigitalOcean client facade with injectable base URL for tests.
#[derive(Clone, Debug)]
pub struct Client {
    provider: DigitalOceanProvider,
    poller: BootstrapPoller,
}

impl Default for Client {
    fn default() -> Self {
        Self::new(DIGITALOCEAN_API_BASE)
    }
}

impl Client {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            provider: DigitalOceanProvider::new(base_url),
            poller: BootstrapPoller::new(),
        }
    }

    pub fn provider(&self) -> &DigitalOceanProvider {
        &self.provider
    }

    pub fn poller(&self) -> &BootstrapPoller {
        &self.poller
    }

    pub fn fetch_catalog(&self, token: &str) -> Result<AccountCatalog> {
        self.provider.fetch_catalog(token)
    }

    pub fn list_droplets(&self, token: &str) -> Result<Vec<ServerSummary>> {
        self.provider.list_servers(token)
    }

    pub fn create_droplet(
        &self,
        token: &str,
        name: String,
        region: String,
        size: String,
        ssh_keys: Vec<SshKeySummary>,
        user_data: String,
    ) -> Result<ServerSummary> {
        self.provider.create_server(
            token,
            &CreateServerRequest {
                name,
                region,
                size,
                ssh_keys,
                user_data,
            },
        )
    }

    pub fn get_droplet(&self, token: &str, id: &str) -> Result<ServerSummary> {
        self.provider.get_server(token, id)
    }

    pub fn destroy_droplet(&self, token: &str, id: &str) -> Result<()> {
        self.provider.destroy_server(token, id)
    }

    pub fn wait_for_public_ip(
        &self,
        token: &str,
        server_id: &str,
        cancelled: &AtomicBool,
    ) -> Result<ServerSummary> {
        wait_for_public_ip(&self.provider, token, server_id, cancelled)
    }

    pub fn poll_bootstrap(
        &self,
        relay_url: &str,
        bootstrap_secret: &str,
        cancelled: &AtomicBool,
        on_relay_up: impl Fn(),
        on_status: impl Fn(BootstrapStatus),
    ) -> Result<BootstrapInfo> {
        self.poller.poll_bootstrap(
            relay_url,
            bootstrap_secret,
            cancelled,
            on_relay_up,
            on_status,
        )
    }
}
