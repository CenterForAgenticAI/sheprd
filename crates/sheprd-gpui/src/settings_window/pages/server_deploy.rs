//! Settings > Remote control > Deploy Server: one-click deployment of a full,
//! persistent Sheprd server (`herdr-core` + `sheprd-acp` + `sheprd-remote-control`)
//! plus its own private `sheprd-relay` across DigitalOcean, Hetzner Cloud,
//! Linode (Akamai), and Vultr, with live named steps and automatic desktop +
//! relay registration.
// i18n: migrated

mod render;
mod render_widgets;

use super::SettingsWindow;
use crate::{
    config::remote::{Edit, Relay},
    i18n::fl,
    remote::{nearby::desktop, relay_token},
    search_input::SearchInput,
    settings_window::Section,
};
use gpui::{prelude::*, *};
use sheprd_remote::server_deploy::{
    self, AccountCatalog, ArchFilter, ClientEnrollment, CodingAgent, DeployRequest, DeployStep,
    DeployedServer, ServerPreset, ServerProvider, ServerRegion, ServerSize, ServerSummary,
    StoredAuth, default_regions_for, default_server_name, provider_client,
    resolve_size_for_region_and_arch, sizes_for_region_and_arch,
};
use sheprd_remote_control::control::desktop::DesktopEnrolled;
use std::{
    collections::HashSet,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const STEP_POLL: Duration = Duration::from_millis(300);

/// Persistent state of the Deploy Server page while Settings is open.
pub(in crate::settings_window) struct ServerDeployState {
    pub(super) provider: ServerProvider,
    pub(super) arch_filter: ArchFilter,
    pub(super) token_input: Option<Entity<SearchInput>>,
    pub(super) name_input: Option<Entity<SearchInput>>,
    pub(super) domain_input: Option<Entity<SearchInput>>,
    pub(super) token_saved: bool,
    pub(super) signed_in_oauth: bool,
    pub(super) active_bearer: Option<String>,
    pub(super) signing_in_cancel: Option<Arc<AtomicBool>>,
    pub(super) show_token_fallback: bool,
    pub(super) token_loaded: bool,
    pub(super) load_generation: u64,
    pub(super) loading_catalog: bool,
    pub(super) catalog: AccountCatalog,
    pub(super) selected_size: String,
    pub(super) show_all_sizes: bool,
    pub(super) region: String,
    pub(super) agents: HashSet<CodingAgent>,
    pub(super) add_relay_to_desktop: bool,
    pub(super) error: Option<String>,
    pub(super) deploying: Option<ActiveDeploy>,
    pub(super) deploy_generation: u64,
    pub(super) last_deployed: Option<CompletedDeploy>,
    pub(super) confirming_destroy: Option<String>,
    pub(super) destroying: HashSet<String>,
}

pub(super) struct ActiveDeploy {
    pub(super) started: Instant,
    pub(super) step: Arc<Mutex<DeployStep>>,
    pub(super) cancel: Arc<AtomicBool>,
    pub(super) task: Task<()>,
}

#[derive(Clone, Debug)]
pub(super) struct CompletedDeploy {
    pub(super) name: String,
    pub(super) ip: String,
    pub(super) relay_url: String,
    pub(super) desktop_saved: bool,
}

impl Default for ServerDeployState {
    fn default() -> Self {
        let mut agents = HashSet::new();
        agents.insert(CodingAgent::Claude);
        agents.insert(CodingAgent::Codex);
        let provider = ServerProvider::DigitalOcean;
        Self {
            provider,
            arch_filter: ArchFilter::All,
            token_input: None,
            name_input: None,
            domain_input: None,
            token_saved: false,
            signed_in_oauth: false,
            active_bearer: None,
            signing_in_cancel: None,
            show_token_fallback: false,
            token_loaded: false,
            load_generation: 0,
            loading_catalog: false,
            catalog: AccountCatalog {
                regions: default_regions_for(provider),
                ..AccountCatalog::default()
            },
            selected_size: ServerPreset::Fast
                .slug_for(provider, ArchFilter::All)
                .to_owned(),
            show_all_sizes: false,
            region: provider.default_region().to_owned(),
            agents,
            add_relay_to_desktop: true,
            error: None,
            deploying: None,
            deploy_generation: 0,
            last_deployed: None,
            confirming_destroy: None,
            destroying: HashSet::new(),
        }
    }
}

/// Opens Settings directly at the Deploy Server page.
pub(crate) fn open(source: WeakEntity<crate::SheprdWindow>, cx: &mut App) {
    crate::settings_window::open(source, cx);
    cx.defer(|cx| {
        let Some(handle) = cx
            .default_global::<crate::settings_window::SettingsWindowHandle>()
            .window
        else {
            return;
        };
        let _ = handle.update(cx, |view, window, cx| {
            view.select_section(Section::ServerDeploy, window, cx);
        });
    });
}

impl SettingsWindow {
    pub(in crate::settings_window) fn refresh_server_deploy_appearance(
        &self,
        cx: &mut Context<Self>,
    ) {
        let sd = &self.remote.server_deploy;
        for input in [&sd.token_input, &sd.name_input, &sd.domain_input]
            .into_iter()
            .flatten()
        {
            input.update(cx, |input, cx| {
                input.set_appearance(self.config.ui.clone(), self.theme.clone(), cx);
            });
        }
    }

    /// Initializes inputs and loads saved credentials + catalog for the active
    /// provider off the UI thread when entering `Section::ServerDeploy`.
    pub(in crate::settings_window) fn open_server_deploy(&mut self, cx: &mut Context<Self>) {
        self.ensure_server_deploy_inputs(cx);
        if self.remote.server_deploy.token_loaded {
            return;
        }
        self.load_provider_account(cx);
    }

    /// Switches the active cloud provider and loads its saved credentials and
    /// live catalog.
    pub(super) fn select_server_provider(
        &mut self,
        provider: ServerProvider,
        cx: &mut Context<Self>,
    ) {
        if self.remote.server_deploy.provider == provider
            || self.remote.server_deploy.deploying.is_some()
        {
            return;
        }
        if let Some(cancel) = self.remote.server_deploy.signing_in_cancel.take() {
            cancel.store(true, Ordering::Release);
        }
        let sd = &mut self.remote.server_deploy;
        sd.provider = provider;
        sd.arch_filter = ArchFilter::All;
        sd.token_saved = false;
        sd.signed_in_oauth = false;
        sd.active_bearer = None;
        sd.show_token_fallback = !matches!(
            server_deploy::oauth_availability(provider),
            server_deploy::OAuthAvailability::Ready
        );
        sd.show_all_sizes = false;
        sd.region = provider.default_region().to_owned();
        sd.selected_size = ServerPreset::Fast
            .slug_for(provider, sd.arch_filter)
            .to_owned();
        sd.catalog = AccountCatalog {
            regions: default_regions_for(provider),
            ..AccountCatalog::default()
        };
        sd.error = None;
        sd.confirming_destroy = None;
        sd.destroying.clear();
        if let Some(input) = &sd.token_input {
            let ph = provider.token_placeholder();
            input.update(cx, |input, cx| {
                input.clear(cx);
                input.set_placeholder(ph, cx);
            });
        }
        if let Ok(suggested) = default_server_name(&sd.region)
            && let Some(input) = &sd.name_input
        {
            input.update(cx, |input, cx| input.set_text_at(&suggested, 0, cx));
        }
        self.load_provider_account(cx);
    }

    pub(super) fn select_server_arch(&mut self, arch: ArchFilter, cx: &mut Context<Self>) {
        let sd = &mut self.remote.server_deploy;
        if sd.arch_filter == arch {
            return;
        }
        sd.arch_filter = arch;
        let preferred = ServerPreset::Fast.slug_for(sd.provider, arch);
        sd.selected_size = resolve_size_for_region_and_arch(
            sd.provider,
            preferred,
            &sd.region,
            arch,
            &sd.catalog.sizes,
        )
        .unwrap_or_else(|| preferred.to_owned());
        cx.notify();
    }

    fn load_provider_account(&mut self, cx: &mut Context<Self>) {
        let provider = self.remote.server_deploy.provider;
        self.remote.server_deploy.token_loaded = true;
        self.remote.server_deploy.load_generation =
            self.remote.server_deploy.load_generation.wrapping_add(1);
        let generation = self.remote.server_deploy.load_generation;
        self.remote.server_deploy.loading_catalog = true;
        cx.notify();

        let loaded = cx.background_executor().spawn(async move {
            let resolved = server_deploy::resolve_bearer_token_for(provider)
                .ok()
                .flatten();
            let catalog = resolved
                .as_ref()
                .map(|(_, tok)| provider_client(provider).fetch_catalog(tok));
            (resolved, catalog)
        });
        cx.spawn(async move |this, cx| {
            let (resolved, catalog) = loaded.await;
            let _ = this.update(cx, |this, cx| {
                if this.remote.server_deploy.load_generation != generation
                    || this.remote.server_deploy.provider != provider
                {
                    return;
                }
                let sd = &mut this.remote.server_deploy;
                sd.loading_catalog = false;
                if let Some((auth, bearer)) = resolved {
                    sd.token_saved = true;
                    sd.signed_in_oauth = auth.is_oauth();
                    sd.active_bearer = Some(bearer.clone());
                    if !auth.is_oauth()
                        && let Some(input) = &sd.token_input
                    {
                        input.update(cx, |input, cx| input.set_text_at(&bearer, 0, cx));
                    }
                }
                if let Some(result) = catalog {
                    this.apply_server_deploy_catalog(result, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn ensure_server_deploy_inputs(&mut self, cx: &mut Context<Self>) {
        let ui_cfg = self.config.ui.clone();
        let theme = self.theme.clone();
        if self.remote.server_deploy.token_input.is_none() {
            let ph = self.remote.server_deploy.provider.token_placeholder();
            let input = cx.new(SearchInput::new);
            let ui_c = ui_cfg.clone();
            let th_c = theme.clone();
            input.update(cx, |input, cx| {
                input.set_appearance(ui_c, th_c, cx);
                input.set_placeholder(ph, cx);
                input.set_masked(true, cx);
            });
            self.remote.server_deploy.token_input = Some(input);
        }
        if self.remote.server_deploy.name_input.is_none() {
            let suggested = default_server_name(&self.remote.server_deploy.region)
                .unwrap_or_else(|_| "sheprd-nyc3-box".to_owned());
            let input = cx.new(SearchInput::new);
            let ui_c = ui_cfg.clone();
            let th_c = theme.clone();
            input.update(cx, |input, cx| {
                input.set_appearance(ui_c, th_c, cx);
                input.set_placeholder(&fl!("server-deploy-name-placeholder"), cx);
                input.set_text_at(&suggested, 0, cx);
            });
            self.remote.server_deploy.name_input = Some(input);
        }
        if self.remote.server_deploy.domain_input.is_none() {
            let input = cx.new(SearchInput::new);
            input.update(cx, |input, cx| {
                input.set_appearance(ui_cfg, theme, cx);
                input.set_placeholder(&fl!("server-deploy-domain-placeholder"), cx);
            });
            self.remote.server_deploy.domain_input = Some(input);
        }
    }

    pub(super) fn sign_in_provider_oauth(&mut self, cx: &mut Context<Self>) {
        if self.remote.server_deploy.signing_in_cancel.is_some() {
            return;
        }
        let provider = self.remote.server_deploy.provider;
        let cancel = Arc::new(AtomicBool::new(false));
        self.remote.server_deploy.signing_in_cancel = Some(Arc::clone(&cancel));
        self.remote.server_deploy.error = None;
        cx.notify();

        let (url_tx, url_rx) = std::sync::mpsc::channel::<String>();
        let cancel_bg = Arc::clone(&cancel);
        let finished = cx.background_executor().spawn(async move {
            let auth = server_deploy::sign_in_provider(provider, &cancel_bg, |url| {
                let _ = url_tx.send(url.to_owned());
                Ok(())
            })?;
            let bearer = auth.bearer().to_owned();
            let _ = server_deploy::save_auth_for(provider, Some(&auth));
            let catalog = provider_client(provider).fetch_catalog(&bearer)?;
            Ok::<(String, AccountCatalog), server_deploy::Error>((bearer, catalog))
        });
        let open_url_task = cx
            .background_executor()
            .spawn(async move { url_rx.recv().ok() });
        cx.spawn(async move |_, cx| {
            if let Some(auth_url) = open_url_task.await {
                cx.update(|cx| cx.open_url(&auth_url));
            }
        })
        .detach();

        cx.spawn(async move |this, cx| {
            let result = finished.await;
            let _ = this.update(cx, |this, cx| {
                if this.remote.server_deploy.provider != provider {
                    return;
                }
                this.remote.server_deploy.signing_in_cancel = None;
                match result {
                    Ok((bearer, catalog)) => {
                        this.remote.server_deploy.token_saved = true;
                        this.remote.server_deploy.signed_in_oauth = true;
                        this.remote.server_deploy.active_bearer = Some(bearer);
                        this.remote.server_deploy.show_token_fallback = false;
                        this.apply_server_deploy_catalog(Ok(catalog), cx);
                    }
                    Err(server_deploy::Error::Cancelled) => {}
                    Err(err) => {
                        this.remote.server_deploy.error = Some(err.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn cancel_oauth_sign_in(&mut self, cx: &mut Context<Self>) {
        if let Some(cancel) = self.remote.server_deploy.signing_in_cancel.take() {
            cancel.store(true, Ordering::Release);
        }
        cx.notify();
    }

    pub(super) fn refresh_provider_catalog(&mut self, cx: &mut Context<Self>) {
        let Some(fallback) = self.current_provider_bearer(cx) else {
            return;
        };
        let provider = self.remote.server_deploy.provider;
        let signed_in_oauth = self.remote.server_deploy.signed_in_oauth;
        self.remote.server_deploy.error = None;
        self.remote.server_deploy.loading_catalog = true;
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let token = resolve_fresh_bearer(provider, signed_in_oauth, fallback)?;
            let catalog = provider_client(provider).fetch_catalog(&token)?;
            Ok::<(String, AccountCatalog), server_deploy::Error>((token, catalog))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.remote.server_deploy.provider != provider {
                    return;
                }
                this.remote.server_deploy.loading_catalog = false;
                match result {
                    Ok((fresh_token, catalog)) => {
                        this.remote.server_deploy.active_bearer = Some(fresh_token);
                        this.apply_server_deploy_catalog(Ok(catalog), cx);
                    }
                    Err(error) => {
                        this.apply_server_deploy_catalog(Err(error), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn current_provider_bearer(&self, cx: &App) -> Option<String> {
        let sd = &self.remote.server_deploy;
        if let Some(bearer) = sd.active_bearer.as_deref().filter(|s| !s.is_empty()) {
            return Some(bearer.to_owned());
        }
        sd.token_input
            .as_ref()
            .map(|i| i.read(cx).text().trim().to_owned())
            .filter(|s| !s.is_empty())
    }

    pub(super) fn save_provider_token_and_refresh(&mut self, cx: &mut Context<Self>) {
        let Some(input) = self.remote.server_deploy.token_input.clone() else {
            return;
        };
        let raw = input.read(cx).text().trim().to_owned();
        if raw.is_empty() {
            self.remote.server_deploy.error = Some(server_deploy::Error::InvalidToken.to_string());
            cx.notify();
            return;
        }
        let provider = self.remote.server_deploy.provider;
        self.remote.server_deploy.error = None;
        self.remote.server_deploy.loading_catalog = true;
        cx.notify();

        let saved_raw = raw.clone();
        let task = cx.background_executor().spawn(async move {
            let catalog = provider_client(provider).fetch_catalog(&raw)?;
            let auth = StoredAuth::PersonalToken { token: raw };
            let _ = server_deploy::save_auth_for(provider, Some(&auth));
            Ok::<AccountCatalog, server_deploy::Error>(catalog)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.remote.server_deploy.provider != provider {
                    return;
                }
                this.remote.server_deploy.loading_catalog = false;
                if result.is_ok() {
                    this.remote.server_deploy.token_saved = true;
                    this.remote.server_deploy.signed_in_oauth = false;
                    this.remote.server_deploy.active_bearer = Some(saved_raw);
                }
                this.apply_server_deploy_catalog(result, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn forget_provider_token(&mut self, cx: &mut Context<Self>) {
        let provider = self.remote.server_deploy.provider;
        let old_bearer = self.remote.server_deploy.active_bearer.take();
        let was_oauth = self.remote.server_deploy.signed_in_oauth;
        self.remote.server_deploy.token_saved = false;
        self.remote.server_deploy.signed_in_oauth = false;
        self.remote.server_deploy.error = None;
        self.remote.server_deploy.catalog = AccountCatalog {
            regions: default_regions_for(provider),
            ..AccountCatalog::default()
        };
        if let Some(input) = &self.remote.server_deploy.token_input {
            input.update(cx, |input, cx| input.clear(cx));
        }
        cx.background_executor()
            .spawn(async move {
                if was_oauth && let Some(tok) = old_bearer {
                    server_deploy::revoke_provider_oauth(provider, &tok);
                }
                let _ = server_deploy::save_auth_for(provider, None);
            })
            .detach();
        cx.notify();
    }

    fn apply_server_deploy_catalog(
        &mut self,
        result: server_deploy::Result<AccountCatalog>,
        _cx: &mut Context<Self>,
    ) {
        let sd = &mut self.remote.server_deploy;
        match result {
            Ok(mut catalog) => {
                if catalog.regions.is_empty() {
                    catalog.regions = default_regions_for(sd.provider);
                }
                if !catalog.regions.iter().any(|r| r.slug == sd.region)
                    && let Some(first) = catalog.regions.first()
                {
                    sd.region = first.slug.clone();
                }
                if let Some(resolved) = resolve_size_for_region_and_arch(
                    sd.provider,
                    &sd.selected_size,
                    &sd.region,
                    sd.arch_filter,
                    &catalog.sizes,
                ) {
                    sd.selected_size = resolved;
                }
                sd.catalog = catalog;
                sd.error = None;
            }
            Err(error) => {
                sd.error = Some(error.to_string());
            }
        }
    }

    pub(super) fn select_server_preset(&mut self, preset: ServerPreset, cx: &mut Context<Self>) {
        let sd = &mut self.remote.server_deploy;
        let desired = preset.slug_for(sd.provider, sd.arch_filter);
        sd.selected_size = resolve_size_for_region_and_arch(
            sd.provider,
            desired,
            &sd.region,
            sd.arch_filter,
            &sd.catalog.sizes,
        )
        .unwrap_or_else(|| desired.to_owned());
        cx.notify();
    }

    pub(super) fn select_server_region(&mut self, region: String, cx: &mut Context<Self>) {
        let sd = &mut self.remote.server_deploy;
        sd.region = region;
        if let Some(resolved) = resolve_size_for_region_and_arch(
            sd.provider,
            &sd.selected_size,
            &sd.region,
            sd.arch_filter,
            &sd.catalog.sizes,
        ) {
            sd.selected_size = resolved;
        }
        if let Ok(suggested) = default_server_name(&sd.region)
            && let Some(input) = &sd.name_input
        {
            input.update(cx, |input, cx| input.set_text_at(&suggested, 0, cx));
        }
        cx.notify();
    }

    pub(super) fn resolved_server_size(&self) -> (String, Option<&ServerSize>) {
        let sd = &self.remote.server_deploy;
        let slug = resolve_size_for_region_and_arch(
            sd.provider,
            &sd.selected_size,
            &sd.region,
            sd.arch_filter,
            &sd.catalog.sizes,
        )
        .unwrap_or_else(|| sd.selected_size.clone());
        let size = sd.catalog.sizes.iter().find(|s| s.slug == slug);
        (slug, size)
    }

    pub(super) fn upsert_server(&mut self, server: ServerSummary) {
        let list = &mut self.remote.server_deploy.catalog.servers;
        if let Some(existing) = list.iter_mut().find(|d| d.id == server.id) {
            *existing = server;
        } else {
            list.insert(0, server);
        }
    }

    pub(super) fn start_server_deploy(&mut self, cx: &mut Context<Self>) {
        if self.remote.server_deploy.deploying.is_some() {
            return;
        }
        let Some(token) = self.current_provider_bearer(cx) else {
            self.remote.server_deploy.error = Some(server_deploy::Error::InvalidToken.to_string());
            cx.notify();
            return;
        };
        let provider = self.remote.server_deploy.provider;
        let arch_filter = self.remote.server_deploy.arch_filter;
        let server_name = self
            .remote
            .server_deploy
            .name_input
            .as_ref()
            .map(|i| i.read(cx).text().trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                default_server_name(&self.remote.server_deploy.region)
                    .unwrap_or_else(|_| "sheprd-server".to_owned())
            });
        let custom_domain = self
            .remote
            .server_deploy
            .domain_input
            .as_ref()
            .map(|i| i.read(cx).text().trim().to_owned())
            .filter(|s| !s.is_empty());

        let region = self.remote.server_deploy.region.clone();
        let size_slug = self.remote.server_deploy.selected_size.clone();
        let ssh_keys = self.remote.server_deploy.catalog.ssh_keys.clone();
        let agents: Vec<CodingAgent> = CodingAgent::ALL
            .iter()
            .copied()
            .filter(|a| self.remote.server_deploy.agents.contains(a))
            .collect();
        let live_sizes = self.remote.server_deploy.catalog.sizes.clone();
        let add_relay = self.remote.server_deploy.add_relay_to_desktop;
        let signed_in_oauth = self.remote.server_deploy.signed_in_oauth;

        // Immediate UI acknowledgement before any await or network round trip.
        self.remote.server_deploy.deploy_generation =
            self.remote.server_deploy.deploy_generation.wrapping_add(1);
        let generation = self.remote.server_deploy.deploy_generation;
        let step = Arc::new(Mutex::new(DeployStep::CreatingServer { provider }));
        let created_server: Arc<Mutex<Option<ServerSummary>>> = Arc::new(Mutex::new(None));
        let cancel = Arc::new(AtomicBool::new(false));
        self.remote.server_deploy.error = None;
        self.remote.server_deploy.last_deployed = None;

        let step_bg = Arc::clone(&step);
        let created_bg = Arc::clone(&created_server);
        let cancel_bg = Arc::clone(&cancel);
        let work = cx.background_executor().spawn(async move {
            let token = resolve_fresh_bearer(provider, signed_in_oauth, token)?;
            if !signed_in_oauth {
                let auth = StoredAuth::PersonalToken {
                    token: token.clone(),
                };
                let _ = server_deploy::save_auth_for(provider, Some(&auth));
            }
            let fresh_token = token.clone();
            let enrollment = desktop::keys().ok().map(|keys| {
                let host = crate::remote::nearby::host_name();
                ClientEnrollment::Desktop {
                    name: host,
                    dial: keys.dial,
                    tunnel: keys.tunnel,
                    ssh_key: keys.ssh_key,
                }
            });
            let request = DeployRequest {
                provider,
                token,
                server_name,
                region,
                size_slug,
                arch_filter,
                custom_domain,
                ssh_keys,
                enrollment,
                agents,
                live_sizes,
            };
            let deployed = server_deploy::deploy_server(&request, &cancel_bg, |next| {
                if let Some(srv) = next.server()
                    && let Ok(mut guard) = created_bg.lock()
                {
                    *guard = Some(srv.clone());
                }
                if let Ok(mut guard) = step_bg.lock() {
                    *guard = next;
                }
            })?;

            let mut desktop_saved = false;
            if let Some(raw_desktop) = &deployed.bootstrap.desktop
                && let Ok(enrolled) = serde_json::from_value::<DesktopEnrolled>(raw_desktop.clone())
                && let Ok(saved) = desktop::save_enrolled(&enrolled)
            {
                let host = sheprd_client::SavedHost {
                    id: uuid::Uuid::new_v4().simple().to_string(),
                    label: saved.label,
                    target: saved.target,
                    session: "default".to_owned(),
                    enabled: true,
                };
                if sheprd_client::store_saved_host(false, &host).is_ok() {
                    desktop_saved = true;
                }
            }
            if add_relay
                && let Ok(parsed_token) = relay_token::ListenToken::parse(&deployed.listen_token)
            {
                let _ = relay_token::save(&deployed.relay_url, Some(parsed_token));
            }
            Ok::<(String, DeployedServer, bool), server_deploy::Error>((
                fresh_token,
                deployed,
                desktop_saved,
            ))
        });

        let created_tick = Arc::clone(&created_server);
        let ticker = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(STEP_POLL).await;
                let keep = this
                    .update(cx, |this, cx| {
                        let active = this.remote.server_deploy.deploy_generation == generation
                            && this.remote.server_deploy.deploying.is_some();
                        if active {
                            if let Ok(guard) = created_tick.lock()
                                && let Some(srv) = guard.as_ref()
                            {
                                this.upsert_server(srv.clone());
                            }
                            cx.notify();
                        }
                        active
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        });
        let created_done = Arc::clone(&created_server);
        let task = cx.spawn(async move |this, cx| {
            let outcome = work.await;
            drop(ticker);
            let _ = this.update(cx, |this, cx| {
                let is_current = this.remote.server_deploy.deploy_generation == generation;
                match outcome {
                    Ok((fresh_token, deployed, desktop_saved)) => {
                        this.remote.server_deploy.active_bearer = Some(fresh_token);
                        this.upsert_server(deployed.server.clone());
                        if !is_current {
                            cx.notify();
                            return;
                        }
                        this.remote.server_deploy.deploying = None;
                        this.remote.server_deploy.token_saved = true;
                        if add_relay
                            && let Ok(addr) =
                                crate::config::remote::relay_address(&deployed.relay_url)
                        {
                            let mut relays = this.config.remote.relays().to_vec();
                            if !relays.iter().any(|r| r.endpoint == addr) {
                                relays.push(Relay::from(addr));
                                this.save_remote(Edit::Relays(relays), cx);
                            }
                        }
                        this.remote.server_deploy.last_deployed = Some(CompletedDeploy {
                            name: deployed.server.name.clone(),
                            ip: deployed.ip,
                            relay_url: deployed.relay_url,
                            desktop_saved,
                        });
                        this.remote.server_deploy.error = None;
                    }
                    Err(server_deploy::Error::Cancelled) => {
                        if let Ok(guard) = created_done.lock()
                            && let Some(srv) = guard.as_ref()
                        {
                            this.remote
                                .server_deploy
                                .catalog
                                .servers
                                .retain(|d| d.id != srv.id);
                        }
                        if is_current {
                            this.remote.server_deploy.deploying = None;
                            this.remote.server_deploy.error = None;
                        }
                    }
                    Err(error) => {
                        if let Ok(guard) = created_done.lock()
                            && let Some(srv) = guard.as_ref()
                        {
                            this.upsert_server(srv.clone());
                        }
                        if is_current {
                            this.remote.server_deploy.deploying = None;
                            this.remote.server_deploy.error = Some(error.to_string());
                        }
                    }
                }
                cx.notify();
            });
        });

        self.remote.server_deploy.deploying = Some(ActiveDeploy {
            started: Instant::now(),
            step,
            cancel,
            task,
        });
        cx.notify();
    }

    pub(super) fn cancel_server_deploy(&mut self, cx: &mut Context<Self>) {
        self.remote.server_deploy.deploy_generation =
            self.remote.server_deploy.deploy_generation.wrapping_add(1);
        if let Some(active) = self.remote.server_deploy.deploying.take() {
            active.cancel.store(true, Ordering::Release);
            active.task.detach();
        }
        cx.notify();
    }

    pub(super) fn destroy_server(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(fallback) = self.current_provider_bearer(cx) else {
            return;
        };
        let provider = self.remote.server_deploy.provider;
        let signed_in_oauth = self.remote.server_deploy.signed_in_oauth;
        self.remote.server_deploy.confirming_destroy = None;
        self.remote.server_deploy.destroying.insert(id.clone());
        cx.notify();

        let id_bg = id.clone();
        let task = cx.background_executor().spawn(async move {
            let token = resolve_fresh_bearer(provider, signed_in_oauth, fallback)?;
            provider_client(provider).destroy_server(&token, &id_bg)?;
            Ok::<String, server_deploy::Error>(token)
        });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            let _ = this.update(cx, |this, cx| {
                this.remote.server_deploy.destroying.remove(&id);
                match outcome {
                    Ok(fresh_token) => {
                        this.remote.server_deploy.active_bearer = Some(fresh_token);
                        this.remote
                            .server_deploy
                            .catalog
                            .servers
                            .retain(|d| d.id != id);
                    }
                    Err(error) => {
                        this.remote.server_deploy.error = Some(error.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn available_server_sizes(&self) -> Vec<ServerSize> {
        let sd = &self.remote.server_deploy;
        let live = sizes_for_region_and_arch(&sd.catalog.sizes, &sd.region, sd.arch_filter);
        if live.is_empty() {
            ServerPreset::ALL
                .iter()
                .map(|p| p.fallback_size_for(sd.provider, sd.arch_filter))
                .collect()
        } else {
            live
        }
    }

    pub(super) fn available_server_regions(&self) -> Vec<ServerRegion> {
        let regions = &self.remote.server_deploy.catalog.regions;
        if regions.is_empty() {
            default_regions_for(self.remote.server_deploy.provider)
        } else {
            regions.clone()
        }
    }
}

fn resolve_fresh_bearer(
    provider: ServerProvider,
    signed_in_oauth: bool,
    fallback: String,
) -> server_deploy::Result<String> {
    if signed_in_oauth {
        let resolved = server_deploy::resolve_bearer_token_for(provider)
            .map_err(|err| server_deploy::Error::OAuth(err.to_string()))?;
        if let Some((_, token)) = resolved {
            return Ok(token);
        }
        return Err(server_deploy::Error::Auth);
    }
    Ok(fallback)
}
