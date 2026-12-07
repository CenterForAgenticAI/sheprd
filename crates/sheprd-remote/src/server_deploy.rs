//! One-click deployment of a full, persistent Sheprd server (`herdr-core` +
//! `sheprd-acp` + `sheprd-remote-control`) plus its own private `sheprd-relay`
//! on beefy DigitalOcean droplets (up to the largest available SKUs).

pub mod api;
pub mod cloud_init;
pub mod credentials;
pub mod error;
pub mod oauth;
pub mod sizes;

pub use api::{
    AccountCatalog, BootstrapInfo, BootstrapStatus, BootstrapStep, BootstrapStepState, Client,
    CreateDropletRequest,
};
pub use cloud_init::{
    ClientEnrollment, CloudInitParams, default_server_name, normalize_domain,
    normalize_server_name, random_secret, render_cloud_init,
};
pub use credentials::{
    StoredAuth, load_auth, load_token, resolve_bearer_token, save_auth, save_token, validate_token,
};
pub use error::{Error, Result};
pub use oauth::{OAuthClient, OAuthTokens, PendingSignIn};
pub use sizes::{
    CodingAgent, DROPLET_IMAGE, DropletRegion, DropletSize, DropletSummary, RELAY_TAG, SERVER_TAG,
    ServerPreset, SshKeySummary, default_regions, resolve_size_for_region, sizes_for_region,
};

use std::sync::atomic::{AtomicBool, Ordering};

/// Named progress steps reported during a server deploy (no bare spinners).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeployStep {
    CreatingDroplet,
    WaitingForIp {
        droplet: DropletSummary,
    },
    BootingAndInstalling {
        droplet: DropletSummary,
        ip: String,
        relay_url: String,
        status: Option<BootstrapStatus>,
    },
    WaitingForServer {
        droplet: DropletSummary,
        ip: String,
        relay_url: String,
        status: Option<BootstrapStatus>,
    },
    Finishing,
}

impl DeployStep {
    pub fn progress(&self) -> f32 {
        match self {
            Self::CreatingDroplet => 0.12,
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

    pub fn droplet(&self) -> Option<&DropletSummary> {
        match self {
            Self::WaitingForIp { droplet }
            | Self::BootingAndInstalling { droplet, .. }
            | Self::WaitingForServer { droplet, .. } => Some(droplet),
            Self::CreatingDroplet | Self::Finishing => None,
        }
    }
}

/// Complete deploy request from Desktop or CLI.
#[derive(Clone, Debug)]
pub struct DeployRequest {
    pub token: String,
    pub server_name: String,
    pub region: String,
    pub size_slug: String,
    pub custom_domain: Option<String>,
    pub ssh_key_ids: Vec<u64>,
    pub enrollment: Option<ClientEnrollment>,
    pub agents: Vec<CodingAgent>,
    pub live_sizes: Vec<DropletSize>,
}

/// Completed server deployment result, ready to connect immediately.
#[derive(Clone, Debug)]
pub struct DeployedServer {
    pub droplet: DropletSummary,
    pub ip: String,
    pub relay_url: String,
    pub listen_token: String,
    pub bootstrap: BootstrapInfo,
}

/// Deploys a full Sheprd server + private relay on a DigitalOcean droplet and
/// waits until it is reachable over HTTPS and ready to connect. Blocking: run
/// on a background worker.
pub fn deploy_server(
    client: &Client,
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
    let size_slug =
        resolve_size_for_region(&request.size_slug, &request.region, &request.live_sizes)
            .ok_or_else(|| Error::UnavailableSize {
                region: request.region.clone(),
            })?;

    let bootstrap_secret = random_secret()?;
    let user_data = render_cloud_init(&CloudInitParams {
        server_name: server_name.clone(),
        custom_domain: custom_domain.clone(),
        bootstrap_secret: bootstrap_secret.clone(),
        enrollment: request.enrollment.clone(),
        agents: request.agents.clone(),
    })?;

    if cancelled.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }

    on_step(DeployStep::CreatingDroplet);
    let create_req = CreateDropletRequest::new(
        server_name.clone(),
        request.region.clone(),
        size_slug,
        request.ssh_key_ids.clone(),
        user_data,
    );
    let created = client.create_droplet(&token, &create_req)?;
    if cancelled.load(Ordering::Acquire) {
        let _ = client.destroy_droplet(&token, created.id);
        return Err(Error::Cancelled);
    }

    on_step(DeployStep::WaitingForIp {
        droplet: created.clone(),
    });
    let active = match client.wait_for_public_ip(&token, created.id, cancelled) {
        Ok(droplet) => droplet,
        Err(Error::Cancelled) => {
            let _ = client.destroy_droplet(&token, created.id);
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
        droplet: active.clone(),
        ip: ip.clone(),
        relay_url: relay_url.clone(),
        status: None,
    });

    let step_droplet = active.clone();
    let step_ip = ip.clone();
    let step_relay = relay_url.clone();
    let relay_up = AtomicBool::new(false);
    let last_status: std::sync::Mutex<Option<BootstrapStatus>> = std::sync::Mutex::new(None);
    let expected_ip = if custom_domain.is_none() {
        Some(ip.as_str())
    } else {
        None
    };
    let bootstrap = match client.poll_bootstrap(
        &relay_url,
        &bootstrap_secret,
        expected_ip,
        cancelled,
        || {
            relay_up.store(true, Ordering::Release);
            let current = last_status.lock().ok().and_then(|g| g.clone());
            on_step(DeployStep::WaitingForServer {
                droplet: step_droplet.clone(),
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
                    droplet: step_droplet.clone(),
                    ip: step_ip.clone(),
                    relay_url: step_relay.clone(),
                    status: Some(status),
                });
            } else {
                on_step(DeployStep::BootingAndInstalling {
                    droplet: step_droplet.clone(),
                    ip: step_ip.clone(),
                    relay_url: step_relay.clone(),
                    status: Some(status),
                });
            }
        },
    ) {
        Ok(info) => info,
        Err(Error::Cancelled) => {
            let _ = client.destroy_droplet(&token, created.id);
            return Err(Error::Cancelled);
        }
        Err(err) => return Err(err),
    };

    if cancelled.load(Ordering::Acquire) {
        let _ = client.destroy_droplet(&token, created.id);
        return Err(Error::Cancelled);
    }

    on_step(DeployStep::Finishing);
    let listen_token = bootstrap.listen_token.clone();
    Ok(DeployedServer {
        droplet: active,
        ip,
        relay_url,
        listen_token,
        bootstrap,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
