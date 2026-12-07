//! One-click deployment of a full, persistent Sheprd server (`herdr-core` +
//! `sheprd-acp` + `sheprd-remote-control`) plus its own private `sheprd-relay`
//! across DigitalOcean, Hetzner Cloud, Linode (Akamai), and Vultr.

pub mod api;
pub mod bootstrap;
pub mod cloud_init;
pub mod credentials;
pub mod error;
pub mod oauth;
pub mod provider;
pub mod provider_oauth;
pub mod providers;
pub mod sizes;

pub use api::Client;
pub use bootstrap::{
    BootstrapInfo, BootstrapPoller, BootstrapStatus, BootstrapStep, BootstrapStepState,
};
pub use cloud_init::{
    ClientEnrollment, CloudInitParams, default_server_name, gzip_cloud_init, normalize_domain,
    normalize_server_name, random_secret, render_cloud_init,
};
pub use credentials::{
    StoredAuth, load_auth, load_auth_for, load_token, resolve_bearer_token,
    resolve_bearer_token_for, save_auth, save_auth_for, save_token, validate_token,
};
pub use error::{Error, Result};
pub use oauth::{OAuthClient, OAuthTokens, PendingSignIn};
pub use provider::{
    AccountCatalog, CreateServerRequest, ServerDeployProvider, provider_client, wait_for_public_ip,
};
pub use provider_oauth::{
    LINODE_DESKTOP_REDIRECT_URI, LINODE_MOBILE_REDIRECT_URI, LINODE_OAUTH_BASE,
    LINODE_OAUTH_CLIENT_ID, LINODE_OAUTH_SCOPE, OAuthAvailability, VULTR_DESKTOP_REDIRECT_URI,
    VULTR_MOBILE_REDIRECT_URI, VULTR_OAUTH_BASE, VULTR_OAUTH_CLIENT_ID, VULTR_OAUTH_SCOPE,
    VultrOAuthClient, build_linode_authorize_url, build_vultr_authorize_url, oauth_availability,
    oauth_client_id, parse_linode_fragment, refresh_provider_oauth, revoke_provider_oauth,
    sign_in_provider,
};
pub use providers::{
    DIGITALOCEAN_API_BASE, DigitalOceanProvider, HETZNER_API_BASE, HetznerProvider,
    LINODE_API_BASE, LinodeProvider, VULTR_API_BASE, VultrProvider,
};
pub use sizes::{
    ArchFilter, CodingAgent, CpuArch, Currency, DROPLET_IMAGE, DropletRegion, DropletSize,
    DropletSummary, RELAY_TAG, SERVER_TAG, ServerPreset, ServerProvider, ServerRegion, ServerSize,
    ServerSummary, SshKeySummary, default_regions, default_regions_for, resolve_size_for_region,
    resolve_size_for_region_and_arch, sizes_for_region, sizes_for_region_and_arch,
};

use std::sync::atomic::{AtomicBool, Ordering};

/// Named progress steps reported during a server deploy (no bare spinners).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeployStep {
    CreatingServer {
        provider: ServerProvider,
    },
    WaitingForIp {
        server: ServerSummary,
    },
    BootingAndInstalling {
        server: ServerSummary,
        ip: String,
        relay_url: String,
        status: Option<BootstrapStatus>,
    },
    WaitingForServer {
        server: ServerSummary,
        ip: String,
        relay_url: String,
        status: Option<BootstrapStatus>,
    },
    Finishing,
}

impl DeployStep {
    pub fn progress(&self) -> f32 {
        match self {
            Self::CreatingServer { .. } => 0.12,
            Self::WaitingForIp { .. } => 0.28,
            Self::BootingAndInstalling { status, .. } => match status {
                Some(s) => 0.30 + 0.62 * (f32::from(s.progress.min(100)) / 100.0),
                None => 0.42,
            },
            Self::WaitingForServer { status, .. } => match status {
                Some(s) => (0.30 + 0.62 * (f32::from(s.progress.min(100)) / 100.0)).max(0.75),
                None => 0.82,
            },
            Self::Finishing => 0.94,
        }
    }

    pub fn bootstrap_status(&self) -> Option<&BootstrapStatus> {
        match self {
            Self::BootingAndInstalling { status, .. } | Self::WaitingForServer { status, .. } => {
                status.as_ref()
            }
            _ => None,
        }
    }

    pub fn server(&self) -> Option<&ServerSummary> {
        match self {
            Self::WaitingForIp { server }
            | Self::BootingAndInstalling { server, .. }
            | Self::WaitingForServer { server, .. } => Some(server),
            Self::CreatingServer { .. } | Self::Finishing => None,
        }
    }
}

/// Complete deploy request from Desktop or CLI for any supported provider.
#[derive(Clone, Debug)]
pub struct DeployRequest {
    pub provider: ServerProvider,
    pub token: String,
    pub server_name: String,
    pub region: String,
    pub size_slug: String,
    pub arch_filter: ArchFilter,
    pub custom_domain: Option<String>,
    pub ssh_keys: Vec<SshKeySummary>,
    pub enrollment: Option<ClientEnrollment>,
    pub agents: Vec<CodingAgent>,
    pub live_sizes: Vec<ServerSize>,
}

/// Completed server deployment result, ready to connect immediately.
#[derive(Clone, Debug)]
pub struct DeployedServer {
    pub server: ServerSummary,
    pub ip: String,
    pub relay_url: String,
    pub listen_token: String,
    pub bootstrap: BootstrapInfo,
}

/// Deploys a full Sheprd server + private relay on `request.provider` using
/// the default production provider client. Blocking: run on a background worker.
pub fn deploy_server(
    request: &DeployRequest,
    cancelled: &AtomicBool,
    on_step: impl Fn(DeployStep),
) -> Result<DeployedServer> {
    let client = provider_client(request.provider);
    let poller = BootstrapPoller::default();
    deploy_server_with(client.as_ref(), &poller, request, cancelled, on_step)
}

/// Provider-agnostic deployment orchestrator with injectable provider client
/// and bootstrap poller for deterministic tests.
pub fn deploy_server_with(
    provider: &dyn ServerDeployProvider,
    poller: &BootstrapPoller,
    request: &DeployRequest,
    cancelled: &AtomicBool,
    on_step: impl Fn(DeployStep),
) -> Result<DeployedServer> {
    let token = validate_token(&request.token)?;
    let server_name = normalize_server_name(&request.server_name)?;
    let custom_domain = request
        .custom_domain
        .as_deref()
        .map(normalize_domain)
        .transpose()?
        .flatten();
    let size_slug = resolve_size_for_region_and_arch(
        provider.kind(),
        &request.size_slug,
        &request.region,
        request.arch_filter,
        &request.live_sizes,
    )
    .ok_or_else(|| Error::UnavailableSize {
        region: request.region.clone(),
    })?;

    let listen_token = random_secret()?;
    let bootstrap_secret = random_secret()?;
    let user_data = render_cloud_init(&CloudInitParams {
        server_name: server_name.clone(),
        custom_domain: custom_domain.clone(),
        listen_token: listen_token.clone(),
        bootstrap_secret: bootstrap_secret.clone(),
        enrollment: request.enrollment.clone(),
        agents: request.agents.clone(),
    })?;

    if cancelled.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }

    on_step(DeployStep::CreatingServer {
        provider: provider.kind(),
    });
    let create_req = CreateServerRequest {
        name: server_name,
        region: request.region.clone(),
        size: size_slug,
        ssh_keys: request.ssh_keys.clone(),
        user_data,
    };
    let created = provider.create_server(&token, &create_req)?;
    if cancelled.load(Ordering::Acquire) {
        let _ = provider.destroy_server(&token, &created.id);
        return Err(Error::Cancelled);
    }

    on_step(DeployStep::WaitingForIp {
        server: created.clone(),
    });
    let active = match wait_for_public_ip(provider, &token, &created.id, cancelled) {
        Ok(server) => server,
        Err(Error::Cancelled) => {
            let _ = provider.destroy_server(&token, &created.id);
            return Err(Error::Cancelled);
        }
        Err(err) => return Err(err),
    };
    let ip = active.ipv4.clone().ok_or(Error::NoPublicIp)?;
    let relay_url = match &custom_domain {
        Some(domain) => format!("https://{domain}"),
        None => format!("https://{}.sslip.io", ip.replace('.', "-")),
    };

    on_step(DeployStep::BootingAndInstalling {
        server: active.clone(),
        ip: ip.clone(),
        relay_url: relay_url.clone(),
        status: None,
    });

    let step_server = active.clone();
    let step_ip = ip.clone();
    let step_relay = relay_url.clone();
    let relay_up = AtomicBool::new(false);
    let last_status: std::sync::Mutex<Option<BootstrapStatus>> = std::sync::Mutex::new(None);
    let bootstrap = match poller.poll_bootstrap(
        &relay_url,
        &bootstrap_secret,
        cancelled,
        || {
            relay_up.store(true, Ordering::Release);
            let current = last_status.lock().ok().and_then(|g| g.clone());
            on_step(DeployStep::WaitingForServer {
                server: step_server.clone(),
                ip: step_ip.clone(),
                relay_url: step_relay.clone(),
                status: current,
            });
        },
        |status| {
            if let Ok(mut guard) = last_status.lock() {
                *guard = Some(status.clone());
            }
            if relay_up.load(Ordering::Acquire) {
                on_step(DeployStep::WaitingForServer {
                    server: step_server.clone(),
                    ip: step_ip.clone(),
                    relay_url: step_relay.clone(),
                    status: Some(status),
                });
            } else {
                on_step(DeployStep::BootingAndInstalling {
                    server: step_server.clone(),
                    ip: step_ip.clone(),
                    relay_url: step_relay.clone(),
                    status: Some(status),
                });
            }
        },
    ) {
        Ok(info) => info,
        Err(Error::Cancelled) => {
            let _ = provider.destroy_server(&token, &created.id);
            return Err(Error::Cancelled);
        }
        Err(err) => return Err(err),
    };

    if cancelled.load(Ordering::Acquire) {
        let _ = provider.destroy_server(&token, &created.id);
        return Err(Error::Cancelled);
    }

    on_step(DeployStep::Finishing);
    Ok(DeployedServer {
        server: active,
        ip,
        relay_url,
        listen_token,
        bootstrap,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
