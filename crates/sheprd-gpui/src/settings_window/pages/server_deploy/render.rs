//! Rendering for Settings > Remote control > Deploy Server.
// i18n: migrated

use super::{DO_TOKENS_URL, SettingsWindow};
use crate::{
    config::{Theme, corners},
    direction::Logical,
    i18n::fl,
    settings_window::ui,
};
use gpui::{prelude::*, *};
use sheprd_remote::server_deploy::{
    BootstrapStepState, CodingAgent, DeployStep, DropletSummary, ServerPreset,
};

impl SettingsWindow {
    pub(in crate::settings_window) fn render_server_deploy(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let sd = &self.remote.server_deploy;
        let busy = sd.deploying.is_some();

        let mut page = div()
            .debug_selector(|| "server-deploy-page".into())
            .flex()
            .flex_col()
            .gap(px(4.));

        // 1. Account card: 1-click DigitalOcean OAuth + collapsible API token fallback
        let signing_in = sd.signing_in_cancel.is_some();
        let oauth_desc = if sd.signed_in_oauth {
            fl!("server-deploy-oauth-signed-in")
        } else if sd.token_saved {
            fl!("server-deploy-token-saved")
        } else {
            fl!("server-deploy-oauth-note")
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
                    .on_click(cx.listener(|this, _, _, cx| this.refresh_do_catalog(cx))),
                )
                .child(
                    ui::button(
                        theme,
                        "server-deploy-oauth-sign-out",
                        fl!("server-deploy-oauth-sign-out"),
                        !busy,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.forget_do_token(cx))),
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
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_do_sign_in(cx))),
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
                    .on_click(cx.listener(|this, _, _, cx| this.sign_in_digitalocean(cx)))
                    .child(fl!("server-deploy-oauth-button")),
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

        let mut account_card = ui::card(theme)
            .child(
                ui::row(
                    theme,
                    "server-deploy-oauth",
                    fl!("server-deploy-oauth-title"),
                )
                .description(oauth_desc)
                .last(),
            )
            .child(oauth_controls);

        if sd.show_token_fallback {
            let token_desc = if sd.token_saved && !sd.signed_in_oauth {
                fl!("server-deploy-token-saved")
            } else {
                fl!("server-deploy-token-needed")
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
                    .on_click(cx.listener(|this, _, _, cx| this.save_do_token_and_refresh(cx))),
                )
                .child(
                    ui::button(
                        theme,
                        "server-deploy-token-get",
                        fl!("server-deploy-token-get"),
                        true,
                    )
                    .on_click(|_, _, cx| cx.open_url(DO_TOKENS_URL)),
                );
            if sd.token_saved && !sd.signed_in_oauth {
                token_controls = token_controls.child(
                    ui::button(
                        theme,
                        "server-deploy-token-forget",
                        fl!("server-deploy-token-forget"),
                        !busy,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.forget_do_token(cx))),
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
                &fl!("server-deploy-section-account"),
                None,
            ))
            .child(account_card);

        // 2. Beefy presets + all sizes up to the biggest droplets + region
        let sizes = self.available_server_sizes();
        let (effective_slug, effective_size) = self.resolved_server_size();
        let effective_detail = effective_size.map(|s| s.label()).unwrap_or_else(|| {
            ServerPreset::ALL
                .iter()
                .find(|p| p.slug() == effective_slug)
                .map(|p| p.fallback_size().label())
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
                let selected = effective_slug == preset.slug();
                preset_chip(theme, preset, selected, !busy).on_click(cx.listener(
                    move |this, _, _, cx| {
                        if this.remote.server_deploy.deploying.is_none() {
                            this.select_server_preset(preset, cx);
                        }
                    },
                ))
            }),
        );

        let all_sizes_toggle_label = if sd.show_all_sizes {
            fl!("server-deploy-all-sizes-toggle-hide")
        } else {
            fl!("server-deploy-all-sizes-toggle-show", count = sizes.len())
        };
        let mut spec_card = ui::card(theme)
            .child(
                ui::row(
                    theme,
                    "server-deploy-presets",
                    fl!("server-deploy-presets-label"),
                )
                .description(fl!("server-deploy-presets-note"))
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
                .unwrap_or(DeployStep::CreatingDroplet);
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

        // 5. Running Sheprd server droplets on the user's DigitalOcean account
        let mut active_card = ui::card(theme);
        if sd.catalog.droplets.is_empty() {
            active_card = active_card.child(
                div()
                    .py(px(10.))
                    .text_size(px(11.))
                    .text_color(rgb(theme.subtext()))
                    .child(fl!("server-deploy-active-empty")),
            );
        } else {
            let total = sd.catalog.droplets.len();
            for (index, droplet) in sd.catalog.droplets.iter().enumerate() {
                active_card = active_card.child(self.droplet_row(droplet, index + 1 == total, cx));
            }
        }
        page = page
            .child(ui::section(
                theme,
                &fl!("server-deploy-section-active"),
                None,
            ))
            .child(active_card);

        page
    }

    fn droplet_row(&self, droplet: &DropletSummary, last: bool, cx: &mut Context<Self>) -> ui::Row {
        let theme = &self.theme;
        let sd = &self.remote.server_deploy;
        let id = droplet.id;
        let destroying = sd.destroying.contains(&id);
        let confirming = sd.confirming_destroy == Some(id);
        let ip_part = droplet.ipv4.as_deref().unwrap_or("pending IP");
        let desc = format!(
            "{} · {} vCPU · {} GB · {} · {}",
            droplet.size_slug,
            droplet.vcpus,
            droplet.memory_gb(),
            droplet.region,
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
                    .on_click(cx.listener(move |this, _, _, cx| this.destroy_do_droplet(id, cx))),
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
            ui::button(
                theme,
                format!("server-deploy-destroy-{id}"),
                fl!("server-deploy-destroy"),
                true,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.remote.server_deploy.confirming_destroy = Some(id);
                cx.notify();
            }))
            .into_any_element()
        };
        let mut row = ui::row(
            theme,
            format!("server-deploy-droplet-{id}"),
            droplet.name.clone(),
        )
        .description(desc)
        .control(control);
        if last {
            row = row.last();
        }
        row
    }
}

fn preset_chip(
    theme: &Theme,
    preset: ServerPreset,
    selected: bool,
    enabled: bool,
) -> Stateful<Div> {
    let border = if selected {
        theme.primary()
    } else {
        theme.active
    };
    let mut el = div()
        .id(SharedString::from(format!(
            "server-deploy-preset-{}",
            preset.slug()
        )))
        .role(Role::Button)
        .px(px(10.))
        .py(px(7.))
        .rounded(px(corners::CONTROL))
        .border_1()
        .border_color(rgb(border))
        .bg(rgb(if selected {
            theme.active
        } else {
            theme.background
        }))
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(preset.title()),
        )
        .child(
            div()
                .text_size(px(10.))
                .text_color(rgb(theme.subtext()))
                .child(preset.summary()),
        );
    if enabled {
        el = el.cursor_pointer().hover(|s| s.opacity(0.88));
    } else {
        el = el.opacity(0.5);
    }
    el
}

fn size_row(
    theme: &Theme,
    label: String,
    tier: &str,
    selected: bool,
    enabled: bool,
) -> Stateful<Div> {
    let mut el = div()
        .id(SharedString::from(format!("server-deploy-size-{label}")))
        .role(Role::Button)
        .px(px(10.))
        .py(px(6.))
        .rounded(px(corners::CONTROL))
        .border_1()
        .border_color(rgb(if selected {
            theme.primary()
        } else {
            theme.active
        }))
        .bg(rgb(if selected {
            theme.active
        } else {
            theme.background
        }))
        .row()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .child(div().text_size(px(11.)).child(label))
        .child(
            div()
                .text_size(px(10.))
                .text_color(rgb(theme.subtext()))
                .child(tier.to_owned()),
        );
    if enabled {
        el = el.cursor_pointer().hover(|s| s.opacity(0.88));
    }
    el
}

fn pill(theme: &Theme, id: String, label: String, active: bool, enabled: bool) -> Stateful<Div> {
    let mut el = div()
        .id(SharedString::from(id))
        .role(Role::Button)
        .px(px(9.))
        .py(px(4.))
        .rounded(px(corners::CONTROL))
        .border_1()
        .border_color(rgb(if active {
            theme.primary()
        } else {
            theme.active
        }))
        .bg(rgb(if active {
            theme.active
        } else {
            theme.background
        }))
        .text_size(px(11.))
        .child(label);
    if enabled {
        el = el.cursor_pointer().hover(|s| s.opacity(0.88));
    } else {
        el = el.opacity(0.5);
    }
    el
}

fn primary_button(theme: &Theme, id: &'static str, label: String, enabled: bool) -> Stateful<Div> {
    let fill = theme.primary();
    let ink = theme.text_on(fill);
    let mut el = div()
        .id(id)
        .debug_selector(move || id.into())
        .role(Role::Button)
        .px(px(14.))
        .py(px(7.))
        .rounded(px(corners::CONTROL))
        .border_1()
        .border_color(rgb(fill))
        .bg(rgb(fill))
        .text_color(rgb(ink))
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(label);
    if enabled {
        el = el.cursor_pointer().hover(|s| s.opacity(0.85));
    } else {
        el = el.opacity(0.5);
    }
    el
}

fn progress_card(theme: &Theme, step: &DeployStep, elapsed_secs: u64) -> Div {
    let status = step.bootstrap_status();
    let label = status
        .map(|s| s.message.trim())
        .filter(|m| !m.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| match step {
            DeployStep::CreatingDroplet => fl!("server-deploy-step-creating"),
            DeployStep::WaitingForIp { droplet } => {
                fl!(
                    "server-deploy-step-waiting-ip",
                    name = droplet.name.as_str()
                )
            }
            DeployStep::BootingAndInstalling { ip, .. } => {
                fl!("server-deploy-step-booting", ip = ip.as_str())
            }
            DeployStep::WaitingForServer { .. } => fl!("server-deploy-step-waiting-server"),
            DeployStep::Finishing => fl!("server-deploy-step-finishing"),
        });
    let pct = (step.progress() * 100.0).clamp(5.0, 100.0);
    let mut card = div()
        .mt(px(10.))
        .p(px(12.))
        .rounded(px(corners::PANEL))
        .border_1()
        .border_color(rgb(theme.active))
        .bg(rgb(theme.surface))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(label),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(theme.subtext()))
                        .child(fl!("server-deploy-elapsed", seconds = elapsed_secs)),
                ),
        )
        .child(
            div()
                .w_full()
                .h(px(4.))
                .rounded(px(2.))
                .bg(rgb(theme.active))
                .child(
                    div()
                        .h_full()
                        .w(relative(pct / 100.0))
                        .rounded(px(2.))
                        .bg(rgb(theme.primary())),
                ),
        );

    if let Some(status) = status
        && !status.steps.is_empty()
    {
        let mut list = div().flex().flex_col().gap(px(4.)).pt(px(2.));
        for item in &status.steps {
            let (glyph, glyph_color, text_color) = match item.state {
                BootstrapStepState::Done => ("✓", theme.ink(theme.palette[2]), theme.subtext()),
                BootstrapStepState::Running => ("●", theme.primary(), theme.foreground),
                BootstrapStepState::Failed => (
                    "✕",
                    theme.ink(theme.palette[1]),
                    theme.ink(theme.palette[1]),
                ),
                BootstrapStepState::Pending | BootstrapStepState::Unknown => {
                    ("○", theme.subtext(), theme.subtext())
                }
            };
            list = list.child(
                div()
                    .row()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(11.))
                    .child(div().w(px(12.)).text_color(rgb(glyph_color)).child(glyph))
                    .child(div().text_color(rgb(text_color)).child(item.label.clone())),
            );
        }
        card = card.child(list);
    }

    card
}
