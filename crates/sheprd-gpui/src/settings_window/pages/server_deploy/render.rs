//! Rendering for Settings > Remote control > Deploy Server across
//! DigitalOcean, Hetzner Cloud (ARM64 + x86), Linode (Akamai), and Vultr.
// i18n: migrated

use super::{
    SettingsWindow,
    render_widgets::{pill, preset_chip, primary_button, progress_card, size_row},
};
use crate::{config::corners, direction::Logical, i18n::fl, settings_window::ui};
use gpui::{prelude::*, *};
use sheprd_remote::server_deploy::{
    self, ArchFilter, CodingAgent, DeployStep, OAuthAvailability, ServerPreset, ServerProvider,
    ServerSummary,
};

impl SettingsWindow {
    pub(in crate::settings_window) fn render_server_deploy(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let sd = &self.remote.server_deploy;
        let provider = sd.provider;
        let provider_name = provider.display_name();
        let busy = sd.deploying.is_some();

        let mut page = div()
            .debug_selector(|| "server-deploy-page".into())
            .flex()
            .flex_col()
            .gap(px(4.));

        // 0. Cloud provider selector
        let provider_pills = div().row().flex_wrap().gap(px(6.)).py(px(8.)).children(
            ServerProvider::ALL.iter().copied().map(|p| {
                let active = p == provider;
                pill(
                    theme,
                    format!("server-deploy-provider-{}", p.id()),
                    p.display_name().to_owned(),
                    active,
                    !busy,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.select_server_provider(p, cx);
                }))
            }),
        );
        let provider_card = ui::card(theme)
            .child(
                ui::row(
                    theme,
                    "server-deploy-provider",
                    fl!("server-deploy-provider-label"),
                )
                .description(fl!("server-deploy-provider-note"))
                .last(),
            )
            .child(provider_pills);
        page = page
            .child(ui::section(
                theme,
                &fl!("server-deploy-section-provider"),
                None,
            ))
            .child(provider_card);

        // 1. Account card: OAuth (when supported & configured) + API token fallback
        let oauth_avail = server_deploy::oauth_availability(provider);
        let signing_in = sd.signing_in_cancel.is_some();
        let mut account_card = ui::card(theme);

        match oauth_avail {
            OAuthAvailability::Ready => {
                let oauth_desc = if sd.signed_in_oauth {
                    fl!("server-deploy-oauth-signed-in", provider = provider_name)
                } else if sd.token_saved {
                    fl!("server-deploy-token-saved")
                } else {
                    fl!("server-deploy-oauth-note", provider = provider_name)
                };
                let mut oauth_controls = div()
                    .row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .pb(px(10.));
                if sd.token_saved {
                    oauth_controls = oauth_controls
                        .child(
                            ui::button(
                                theme,
                                "server-deploy-oauth-refresh",
                                if sd.loading_catalog {
                                    fl!("server-deploy-token-loading")
                                } else {
                                    fl!("server-deploy-token-refresh")
                                },
                                !sd.loading_catalog && !busy,
                            )
                            .on_click(
                                cx.listener(|this, _, _, cx| this.refresh_provider_catalog(cx)),
                            ),
                        )
                        .child(
                            ui::button(
                                theme,
                                "server-deploy-oauth-sign-out",
                                fl!("server-deploy-oauth-sign-out"),
                                !busy,
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.forget_provider_token(cx))),
                        );
                } else if signing_in {
                    oauth_controls = oauth_controls
                        .child(ui::button(
                            theme,
                            "server-deploy-oauth-busy",
                            fl!("server-deploy-oauth-signing-in"),
                            false,
                        ))
                        .child(
                            ui::button(
                                theme,
                                "server-deploy-oauth-cancel",
                                fl!("server-deploy-cancel"),
                                true,
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_oauth_sign_in(cx))),
                        );
                } else {
                    oauth_controls = oauth_controls.child(
                        div()
                            .id("server-deploy-oauth-btn")
                            .px(px(12.))
                            .py(px(6.))
                            .rounded(px(corners::CONTROL))
                            .bg(crate::menu::accent(theme))
                            .text_color(rgb(theme.background))
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.9))
                            .on_click(cx.listener(|this, _, _, cx| this.sign_in_provider_oauth(cx)))
                            .child(fl!("server-deploy-oauth-button", provider = provider_name)),
                    );
                }
                oauth_controls = oauth_controls.child(
                    ui::button(
                        theme,
                        "server-deploy-token-toggle",
                        if sd.show_token_fallback {
                            fl!("server-deploy-oauth-token-toggle-hide")
                        } else {
                            fl!("server-deploy-oauth-token-toggle-show")
                        },
                        !busy && !signing_in,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.remote.server_deploy.show_token_fallback =
                            !this.remote.server_deploy.show_token_fallback;
                        cx.notify();
                    })),
                );
                account_card = account_card
                    .child(
                        ui::row(
                            theme,
                            "server-deploy-oauth",
                            fl!("server-deploy-oauth-title", provider = provider_name),
                        )
                        .description(oauth_desc)
                        .last(),
                    )
                    .child(oauth_controls);
            }
            OAuthAvailability::NeedsClientId {
                apps_url, env_var, ..
            } => {
                account_card = account_card.child(
                    ui::row(
                        theme,
                        "server-deploy-oauth-setup",
                        fl!("server-deploy-oauth-title", provider = provider_name),
                    )
                    .description(fl!(
                        "server-deploy-oauth-setup-needed",
                        provider = provider_name,
                        env = env_var
                    ))
                    .control(
                        ui::button(
                            theme,
                            "server-deploy-oauth-apps",
                            fl!("server-deploy-oauth-apps-link"),
                            true,
                        )
                        .on_click(move |_, _, cx| cx.open_url(apps_url)),
                    ),
                );
            }
            OAuthAvailability::Unsupported => {}
        }

        let show_token_row =
            sd.show_token_fallback || !matches!(oauth_avail, OAuthAvailability::Ready);
        if show_token_row {
            let tokens_url = provider.tokens_url();
            let token_desc = if sd.token_saved && !sd.signed_in_oauth {
                fl!("server-deploy-token-saved")
            } else {
                provider.token_hint().to_owned()
            };
            let mut token_controls = div()
                .row()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .pb(px(10.));
            if let Some(input) = &sd.token_input {
                token_controls =
                    token_controls.child(div().flex_1().min_w(px(180.)).child(input.clone()));
            }
            token_controls = token_controls
                .child(
                    ui::button(
                        theme,
                        "server-deploy-token-save",
                        if sd.loading_catalog {
                            fl!("server-deploy-token-loading")
                        } else {
                            fl!("server-deploy-token-save")
                        },
                        !sd.loading_catalog && !busy,
                    )
                    .on_click(
                        cx.listener(|this, _, _, cx| this.save_provider_token_and_refresh(cx)),
                    ),
                )
                .child(
                    ui::button(
                        theme,
                        "server-deploy-token-get",
                        fl!("server-deploy-token-get"),
                        true,
                    )
                    .on_click(move |_, _, cx| cx.open_url(tokens_url)),
                );
            if sd.token_saved && !sd.signed_in_oauth {
                token_controls = token_controls
                    .child(
                        ui::button(
                            theme,
                            "server-deploy-token-refresh",
                            fl!("server-deploy-token-refresh"),
                            !sd.loading_catalog && !busy,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.refresh_provider_catalog(cx))),
                    )
                    .child(
                        ui::button(
                            theme,
                            "server-deploy-token-forget",
                            fl!("server-deploy-token-forget"),
                            !busy,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.forget_provider_token(cx))),
                    );
            }
            account_card = account_card
                .child(
                    ui::row(
                        theme,
                        "server-deploy-token",
                        fl!("server-deploy-token-label"),
                    )
                    .description(token_desc)
                    .last(),
                )
                .child(token_controls);
        }

        page = page
            .child(ui::section(
                theme,
                &fl!("server-deploy-section-account", provider = provider_name),
                None,
            ))
            .child(account_card);

        // 2. Beefy presets + optional Hetzner ARM64/x86 architecture toggle + all sizes + region
        let sizes = self.available_server_sizes();
        let (effective_slug, effective_size) = self.resolved_server_size();
        let effective_detail = effective_size.map(|s| s.label()).unwrap_or_else(|| {
            ServerPreset::ALL
                .iter()
                .find(|p| p.slug_for(provider, sd.arch_filter) == effective_slug)
                .map(|p| p.fallback_size_for(provider, sd.arch_filter).label())
                .unwrap_or_else(|| effective_slug.clone())
        });
        let selected_summary = if effective_slug != sd.selected_size {
            fl!(
                "server-deploy-selected-size-fallback",
                region = sd.region.as_str(),
                detail = effective_detail.as_str(),
                requested = sd.selected_size.as_str()
            )
        } else {
            fl!(
                "server-deploy-selected-size",
                detail = effective_detail.as_str()
            )
        };
        let presets_grid = div().row().flex_wrap().gap(px(6.)).py(px(8.)).children(
            ServerPreset::ALL.iter().copied().map(|preset| {
                let selected = effective_slug == preset.slug_for(provider, sd.arch_filter);
                preset_chip(theme, provider, sd.arch_filter, preset, selected, !busy).on_click(
                    cx.listener(move |this, _, _, cx| {
                        if this.remote.server_deploy.deploying.is_none() {
                            this.select_server_preset(preset, cx);
                        }
                    }),
                )
            }),
        );

        let all_sizes_toggle_label = if sd.show_all_sizes {
            fl!("server-deploy-all-sizes-toggle-hide")
        } else {
            fl!("server-deploy-all-sizes-toggle-show", count = sizes.len())
        };
        let mut spec_card = ui::card(theme);
        if provider.supports_arch_choice() {
            let arch_pills =
                div()
                    .row()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(ArchFilter::ALL.iter().copied().map(|arch| {
                        let active = sd.arch_filter == arch;
                        pill(
                            theme,
                            format!("server-deploy-arch-{:?}", arch),
                            arch.label().to_owned(),
                            active,
                            !busy,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.remote.server_deploy.deploying.is_none() {
                                this.select_server_arch(arch, cx);
                            }
                        }))
                    }));
            spec_card = spec_card.child(
                ui::row(theme, "server-deploy-arch", fl!("server-deploy-arch-label"))
                    .description(fl!("server-deploy-arch-note"))
                    .control(arch_pills),
            );
        }
        spec_card = spec_card
            .child(
                ui::row(
                    theme,
                    "server-deploy-presets",
                    fl!("server-deploy-presets-label"),
                )
                .description(fl!("server-deploy-presets-note", provider = provider_name))
                .control(
                    ui::button(
                        theme,
                        "server-deploy-all-sizes-toggle",
                        all_sizes_toggle_label,
                        !busy,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.remote.server_deploy.show_all_sizes =
                            !this.remote.server_deploy.show_all_sizes;
                        cx.notify();
                    })),
                ),
            )
            .child(presets_grid)
            .child(
                div()
                    .pb(px(8.))
                    .text_size(px(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(theme.foreground))
                    .child(selected_summary),
            );

        if sd.show_all_sizes {
            let size_list =
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .pb(px(8.))
                    .children(sizes.iter().map(|size| {
                        let slug = size.slug.clone();
                        let active = effective_slug == slug;
                        size_row(theme, size.label(), size.tier(), active, !busy).on_click(
                            cx.listener(move |this, _, _, cx| {
                                if this.remote.server_deploy.deploying.is_none() {
                                    this.remote.server_deploy.selected_size = slug.clone();
                                    cx.notify();
                                }
                            }),
                        )
                    }));
            spec_card = spec_card.child(size_list);
        }

        let regions = self.available_server_regions();
        let region_chips =
            div()
                .row()
                .flex_wrap()
                .gap(px(5.))
                .py(px(8.))
                .children(regions.into_iter().map(|region| {
                    let slug = region.slug.clone();
                    let active = sd.region == slug;
                    pill(
                        theme,
                        format!("server-deploy-region-{slug}"),
                        format!("{} ({})", region.name, region.slug),
                        active,
                        !busy,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.remote.server_deploy.deploying.is_none() {
                            this.select_server_region(slug.clone(), cx);
                        }
                    }))
                }));

        spec_card = spec_card
            .child(
                ui::row(
                    theme,
                    "server-deploy-region",
                    fl!("server-deploy-region-label"),
                )
                .description(fl!("server-deploy-region-note"))
                .last(),
            )
            .child(region_chips);

        page = page
            .child(ui::section(theme, &fl!("server-deploy-section-spec"), None))
            .child(spec_card);

        // 3. Quick options card
        let agent_chips =
            div()
                .row()
                .flex_wrap()
                .gap(px(6.))
                .children(CodingAgent::ALL.iter().copied().map(|agent| {
                    let on = sd.agents.contains(&agent);
                    pill(
                        theme,
                        format!("server-deploy-agent-{}", agent.key()),
                        agent.label().to_owned(),
                        on,
                        !busy,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.remote.server_deploy.deploying.is_none() {
                            if !this.remote.server_deploy.agents.remove(&agent) {
                                this.remote.server_deploy.agents.insert(agent);
                            }
                            cx.notify();
                        }
                    }))
                }));

        let mut options_card = ui::card(theme);
        if let Some(name_input) = &sd.name_input {
            options_card = options_card.child(
                ui::row(theme, "server-deploy-name", fl!("server-deploy-name-label"))
                    .control(div().w(px(220.)).child(name_input.clone())),
            );
        }
        if let Some(domain_input) = &sd.domain_input {
            options_card = options_card.child(
                ui::row(
                    theme,
                    "server-deploy-domain",
                    fl!("server-deploy-domain-label"),
                )
                .description(fl!("server-deploy-domain-note"))
                .control(div().w(px(220.)).child(domain_input.clone())),
            );
        }
        options_card = options_card
            .child(
                ui::row(
                    theme,
                    "server-deploy-agents",
                    fl!("server-deploy-agents-label"),
                )
                .description(fl!("server-deploy-agents-note"))
                .control(agent_chips),
            )
            .child(
                ui::row(
                    theme,
                    "server-deploy-add-relay",
                    fl!("server-deploy-add-relay-label"),
                )
                .description(fl!("server-deploy-add-relay-note"))
                .last()
                .control(
                    ui::toggle(
                        theme,
                        "server-deploy-add-relay-switch",
                        sd.add_relay_to_desktop,
                        !busy,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.remote.server_deploy.add_relay_to_desktop =
                            !this.remote.server_deploy.add_relay_to_desktop;
                        cx.notify();
                    })),
                ),
            );

        page = page
            .child(ui::section(
                theme,
                &fl!("server-deploy-section-options"),
                None,
            ))
            .child(options_card);

        // 4. Primary Deploy CTA + live step progress / completed / error banner
        let mut actions = div().row().items_center().gap(px(10.)).mt(px(14.));
        actions = actions.child(
            primary_button(
                theme,
                "server-deploy-submit",
                if busy {
                    fl!("server-deploy-cta-deploying")
                } else {
                    fl!("server-deploy-cta")
                },
                !busy,
            )
            .on_click(cx.listener(|this, _, _, cx| this.start_server_deploy(cx))),
        );
        if busy {
            actions = actions.child(
                ui::button(
                    theme,
                    "server-deploy-cancel",
                    fl!("server-deploy-cancel"),
                    true,
                )
                .on_click(cx.listener(|this, _, _, cx| this.cancel_server_deploy(cx))),
            );
        }
        page = page.child(actions);

        if let Some(active) = &sd.deploying {
            let step = active
                .step
                .lock()
                .map(|s| s.clone())
                .unwrap_or(DeployStep::CreatingServer { provider });
            let elapsed = active.started.elapsed().as_secs();
            page = page.child(progress_card(theme, &step, elapsed));
        }

        if let Some(done) = &sd.last_deployed {
            let note = if done.desktop_saved {
                fl!(
                    "server-deploy-ready-note",
                    name = done.name.as_str(),
                    ip = done.ip.as_str(),
                    relay = done.relay_url.as_str()
                )
            } else {
                fl!(
                    "server-deploy-ready-no-desktop",
                    name = done.name.as_str(),
                    ip = done.ip.as_str(),
                    relay = done.relay_url.as_str()
                )
            };
            page = page.child(
                div()
                    .mt(px(10.))
                    .p(px(12.))
                    .rounded(px(corners::PANEL))
                    .border_1()
                    .border_color(rgb(theme.ink(theme.palette[2])))
                    .bg(rgb(theme.surface))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(theme.ink(theme.palette[2])))
                            .child(fl!("server-deploy-ready-title")),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(theme.subtext()))
                            .child(note),
                    ),
            );
        }

        if let Some(error) = &sd.error {
            page = page.child(
                div()
                    .mt(px(10.))
                    .p(px(10.))
                    .rounded(px(corners::PANEL))
                    .border_1()
                    .border_color(rgb(theme.ink(theme.palette[1])))
                    .bg(rgb(theme.surface))
                    .text_size(px(11.))
                    .text_color(rgb(theme.ink(theme.palette[1])))
                    .child(error.clone()),
            );
        }

        // 5. Running Sheprd servers on the user's cloud account
        let mut active_card = ui::card(theme);
        if sd.catalog.servers.is_empty() {
            active_card = active_card.child(
                div()
                    .py(px(10.))
                    .text_size(px(11.))
                    .text_color(rgb(theme.subtext()))
                    .child(fl!("server-deploy-active-empty", provider = provider_name)),
            );
        } else {
            let total = sd.catalog.servers.len();
            for (index, server) in sd.catalog.servers.iter().enumerate() {
                active_card = active_card.child(self.server_row(server, index + 1 == total, cx));
            }
        }
        page = page
            .child(ui::section(
                theme,
                &fl!("server-deploy-section-active", provider = provider_name),
                None,
            ))
            .child(active_card);

        page
    }

    fn server_row(&self, server: &ServerSummary, last: bool, cx: &mut Context<Self>) -> ui::Row {
        let theme = &self.theme;
        let sd = &self.remote.server_deploy;
        let id = server.id.clone();
        let destroying = sd.destroying.contains(&id);
        let confirming = sd.confirming_destroy.as_deref() == Some(id.as_str());
        let ip_part = server.ipv4.as_deref().unwrap_or("pending IP");
        let desc = format!(
            "{} · {} vCPU · {} GB · {} · {}",
            server.size_slug,
            server.vcpus,
            server.memory_gb(),
            server.region,
            ip_part
        );
        let control = if destroying {
            ui::button(
                theme,
                format!("server-deploy-destroying-{id}"),
                fl!("server-deploy-destroying"),
                false,
            )
            .into_any_element()
        } else if confirming {
            let id_confirm = id.clone();
            div()
                .row()
                .gap(px(6.))
                .child(
                    ui::button(
                        theme,
                        format!("server-deploy-destroy-confirm-{id}"),
                        fl!("server-deploy-destroy-confirm"),
                        true,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.destroy_server(id_confirm.clone(), cx);
                    })),
                )
                .child(
                    ui::button(
                        theme,
                        format!("server-deploy-destroy-cancel-{id}"),
                        fl!("server-deploy-destroy-cancel"),
                        true,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.remote.server_deploy.confirming_destroy = None;
                        cx.notify();
                    })),
                )
                .into_any_element()
        } else {
            let id_ask = id.clone();
            ui::button(
                theme,
                format!("server-deploy-destroy-{id}"),
                fl!("server-deploy-destroy"),
                true,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.remote.server_deploy.confirming_destroy = Some(id_ask.clone());
                cx.notify();
            }))
            .into_any_element()
        };
        let mut row = ui::row(
            theme,
            format!("server-deploy-server-{id}"),
            server.name.clone(),
        )
        .description(desc)
        .control(control);
        if last {
            row = row.last();
        }
        row
    }
}
