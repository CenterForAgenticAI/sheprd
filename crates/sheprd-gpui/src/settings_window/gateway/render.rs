//! Rendering for Settings > MCP: requests to review and installed servers.
use super::{Place, Task, render_auth::auth_label, server_target_summary};
use crate::{
    cli::control::McpClient,
    control::protocol::app::McpAction,
    i18n::fl,
    settings_window::{
        SettingsWindow,
        providers::{action_row, clickable_button, feedback_banner},
        ui,
    },
};
use gpui::{prelude::*, *};
use sheprd_mcp::gateway::review::{Action as ReviewAction, Change as ReviewChange};
use sheprd_mcp::gateway::{Auth, Error, Record};
use std::sync::atomic::Ordering;

impl SettingsWindow {
    pub(super) fn gateway_button(
        &self,
        id: impl Into<SharedString>,
        text: impl Into<SharedString>,
        cx: &mut Context<Self>,
        f: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        clickable_button(
            &self.theme,
            id,
            text,
            !self.gateway.busy,
            cx.listener(move |view, _, _, cx| f(view, cx)),
        )
        .into_any_element()
    }

    pub(super) fn gateway_primary(
        &self,
        id: impl Into<SharedString>,
        text: impl Into<SharedString>,
        cx: &mut Context<Self>,
        f: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let enabled = !self.gateway.busy;
        ui::primary_button(&self.theme, id, text, enabled)
            .when(enabled, |button| {
                button.on_click(cx.listener(move |view, _, _, cx| f(view, cx)))
            })
            .into_any_element()
    }

    /// What the running or last task reports, at the `place` it belongs to.
    pub(super) fn gateway_feedback(&self, place: Place, cx: &mut Context<Self>) -> Option<Div> {
        let state = &self.gateway;
        if state.place != place {
            return None;
        }
        let banner = feedback_banner(&self.theme, state.status.as_deref(), state.error.as_deref())?;
        let cancel = state.cancel.clone().map(|cancel| {
            clickable_button(
                &self.theme,
                "mcp-cancel",
                fl!("settings-mcp-cancel"),
                true,
                cx.listener(move |_, _, _, _| cancel.store(true, Ordering::Relaxed)),
            )
        });
        // Another port must be registered with the provider first, so this
        // opens the form rather than trying again.
        let port = state
            .busy_port
            .and_then(|id| state.settings.active().find(|r| r.id == id))
            .cloned()
            .map(|record| {
                self.gateway_button(
                    "mcp-replace-port",
                    fl!("settings-mcp-callback-port"),
                    cx,
                    move |v, c| v.replace_callback_port(record.clone(), c),
                )
            });
        Some(
            div()
                .debug_selector(|| "mcp-feedback".into())
                .flex()
                .items_center()
                .gap(px(10.))
                .child(banner.min_w_0())
                .children(cancel)
                .children(port.map(|port| div().flex_none().child(port))),
        )
    }

    /// Requests from a paired phone or the command line, to accept here.
    fn render_gateway_requests(&self, cx: &mut Context<Self>) -> Option<ui::SectionCard> {
        let state = &self.gateway;
        if state.phone.is_none() && state.review.is_none() {
            return None;
        }
        let mut installed = ui::SectionCard::new(&self.theme, &fl!("settings-mcp-request"));
        if let Some(item) = &state.phone {
            let yes = item.clone();
            let no = item.clone();
            let summary = match &item.change {
                ReviewChange::Add { .. } => fl!("settings-mcp-phone-add"),
                ReviewChange::Sync { enabled: true, .. } => fl!("settings-mcp-phone-sync"),
                ReviewChange::Sync { enabled: false, .. } => fl!("settings-mcp-phone-pause"),
                ReviewChange::Update { action, .. } => match action {
                    ReviewAction::Approve => fl!("settings-mcp-phone-approve"),
                    ReviewAction::Share => fl!("settings-mcp-phone-share"),
                    ReviewAction::Login => fl!("settings-mcp-phone-login"),
                    ReviewAction::Access { .. } => fl!("settings-mcp-phone-access"),
                },
            };
            installed = installed
                .child(fl!("settings-mcp-phone-review"))
                .child(summary);
            for line in item.description().lines() {
                // Break long untrusted arguments so the complete command is visible.
                for chunk in line.as_bytes().chunks(64) {
                    installed =
                        installed.child(div().child(String::from_utf8_lossy(chunk).into_owned()));
                }
            }
            installed = installed.child(action_row(vec![
                self.gateway_button(
                    "mcp-phone-no",
                    fl!("settings-mcp-decline"),
                    cx,
                    move |v, c| v.gateway_task(Task::Decline(no.clone()), c),
                ),
                self.gateway_button(
                    "mcp-phone-yes",
                    fl!("settings-mcp-accept"),
                    cx,
                    move |v, c| v.gateway_task(Task::Accept(yes.clone()), c),
                ),
            ]));
        }
        if let Some((name, action)) = &state.review {
            let name = name.clone();
            let action = action.clone();
            let label = match &action {
                McpAction::Add { .. } => fl!("settings-mcp-add"),
                McpAction::Enable => fl!("settings-mcp-enable"),
                McpAction::Disable => fl!("settings-mcp-disable"),
                McpAction::Remove => fl!("settings-mcp-remove"),
                McpAction::SignIn => fl!("settings-mcp-in"),
                McpAction::SignOut => fl!("settings-mcp-out"),
                McpAction::Share => fl!("settings-mcp-share"),
            };
            installed = installed
                .child(fl!("settings-mcp-review"))
                .child(self.gateway_button(
                    "mcp-review",
                    format!("{label} · {name}"),
                    cx,
                    move |view, cx| {
                        view.gateway.review = None;
                        if let McpAction::Add {
                            target,
                            args,
                            sign_in,
                        } = &action
                        {
                            view.propose_gateway(
                                name.clone(),
                                target.clone(),
                                args.clone(),
                                (**sign_in).clone(),
                                cx,
                            );
                        } else if let Ok(r) = view.gateway.settings.find(&name).cloned() {
                            // Only a local review of the complete form can approve
                            // a previously unknown execution target.
                            if !view.gateway.settings.trusted(&r) {
                                view.fill_gateway(Some(r.clone()), r.server.clone(), None, cx);
                                return;
                            }
                            match action {
                                McpAction::Enable | McpAction::Disable | McpAction::Share => {
                                    let mut next = r.clone();
                                    if matches!(action, McpAction::Share) {
                                        next.shared = true;
                                    } else {
                                        next.server.enabled = matches!(action, McpAction::Enable);
                                    }
                                    view.gateway_task(Task::Put(Some(r), Box::new(next)), cx);
                                }
                                McpAction::SignIn if r.server.auth == Auth::Oauth => {
                                    view.gateway_sign_in(r, cx)
                                }
                                McpAction::SignOut => view.gateway_task(Task::Forget(r), cx),
                                McpAction::Remove => {
                                    view.gateway.confirm = Some(r);
                                    cx.notify();
                                }
                                _ => view.fill_gateway(Some(r.clone()), r.server.clone(), None, cx),
                            }
                        } else {
                            view.gateway.error = Some(Error::Changed.to_string());
                            cx.notify();
                        }
                    },
                ));
        }
        Some(installed)
    }

    /// The state in words, and the dot's color.
    pub(super) fn gateway_state(&self, r: &Record) -> (String, u32) {
        let theme = &self.theme;
        let state = &self.gateway;
        let server = &r.server;
        let good = theme.ink(theme.palette[2]);
        let attention = theme.ink(theme.palette[3]);
        let (mut text, color) = if !state.settings.trusted(r) {
            (fl!("settings-mcp-untrusted"), attention)
        } else if !server.enabled {
            (fl!("settings-mcp-off"), theme.muted)
        } else if state.needs_access.contains(&r.id) {
            (fl!("settings-mcp-needs-access"), attention)
        } else if server.requires_secret() && !state.signed.contains(&server.name) {
            if state.waits_for_home(r) {
                (fl!("settings-mcp-waiting"), attention)
            } else if state.wants_client_secret(r) {
                (fl!("settings-mcp-needs-client-secret"), attention)
            } else if state.wants_secret_address(r) {
                (fl!("settings-mcp-needs-address"), attention)
            } else {
                (fl!("settings-mcp-needed"), attention)
            }
        } else {
            let mut text = if state.connections.local.contains_key(&server.name) {
                fl!("settings-mcp-live")
            } else {
                fl!("settings-mcp-ready")
            };
            if let Some(tools) = state.tool_summary(r) {
                text.push_str(" · ");
                text.push_str(&tools);
            }
            (text, good)
        };
        if let Some(policy) = state.settings.policies.get(&r.id) {
            if !policy.future || !policy.folders.is_empty() {
                text.push_str(" · ");
                text.push_str(&fl!("settings-mcp-local-folders"));
            }
            if policy.separate {
                text.push_str(" · ");
                text.push_str(&fl!("settings-mcp-separate-sessions"));
            }
        }
        if r.shared
            && let Ok(key) = r.key()
            && let Some(peers) = state.connections.peers.get(&key)
        {
            text.push_str(" · ");
            text.push_str(&fl!("settings-mcp-hosts", hosts = peers.join(", ")));
        }
        let failed = state.place == Place::Row(r.id) && state.error.is_some();
        let color = if failed {
            theme.ink(theme.palette[1])
        } else {
            color
        };
        (text, color)
    }

    /// Sign in, edit and switch: what the row and the page share.
    pub(super) fn gateway_server_controls(&self, r: &Record, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let state = &self.gateway;
        let server = &r.server;
        let id = r.id;
        let trusted = state.settings.trusted(r);
        let mut controls = div().flex().flex_none().items_center().gap(px(8.));
        let needs_secret = state.wants_client_secret(r);
        let asking = state.address.as_ref().is_some_and(|(asked, _)| asked == r);
        let needs_sign_in = trusted
            && server.enabled
            && !asking
            && (needs_secret
                || (server.auth == Auth::ClientCredentials && state.wants_secret_address(r))
                || (server.auth == Auth::Oauth
                    && (!state.signed.contains(&server.name)
                        || state.needs_access.contains(&r.id))
                    && !state.waits_for_home(r)));
        if needs_sign_in {
            let item = r.clone();
            controls = controls.child(self.gateway_primary(
                format!("mcp-sign-in-{id}"),
                if needs_secret {
                    fl!("settings-mcp-client-secret-enter")
                } else {
                    fl!("settings-mcp-in")
                },
                cx,
                move |v, c| v.gateway_sign_in(item.clone(), c),
            ));
        }
        let item = r.clone();
        controls = controls.child(self.gateway_button(
            format!("mcp-edit-{id}"),
            if trusted {
                fl!("settings-mcp-edit")
            } else {
                fl!("settings-mcp-review-server")
            },
            cx,
            move |v, c| v.fill_gateway(Some(item.clone()), item.server.clone(), None, c),
        ));
        if trusted {
            let item = r.clone();
            let enabled = !state.busy;
            controls =
                controls.child(
                    ui::toggle(theme, format!("mcp-enable-{id}"), server.enabled, enabled)
                        .aria_label(server.name.clone())
                        .when(enabled, |toggle| {
                            toggle.on_click(cx.listener(move |v, _, _, c| {
                                v.gateway_toggle_enabled(item.clone(), c)
                            }))
                        }),
                );
        }
        controls
    }

    fn render_gateway_server(&self, r: &Record, last: bool, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let state = &self.gateway;
        let server = &r.server;
        let id = r.id;
        let editing = state.form.open && state.editing.as_ref().is_some_and(|e| e.id == id);
        let (status, color) = self.gateway_state(r);
        let item = r.clone();
        let chevron = r.clone();
        let summary = div()
            .id(ElementId::Name(format!("mcp-open-{id}").into()))
            .debug_selector(move || format!("mcp-open-{id}"))
            .role(Role::Button)
            .aria_label(format!("{} {status}", server.name))
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(8.))
            .cursor_pointer()
            .on_click(cx.listener(move |v, _, _, c| v.open_gateway_server(item.clone(), c)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(12.))
                            .child(div().flex_none().size(px(8.)).rounded_full().bg(rgb(color)))
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(server.name.clone()),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(11.))
                                    .text_color(rgb(theme.subtext()))
                                    .child(status),
                            ),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(rgb(theme.muted))
                            .child(match server.url {
                                Some(_) => format!(
                                    "{} · {}",
                                    auth_label(server.auth),
                                    server_target_summary(server)
                                ),
                                None => server_target_summary(server),
                            }),
                    ),
            );
        let controls = self.gateway_server_controls(r, cx);
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(8.))
            .py(px(8.))
            .when(!last, |row| {
                row.border_b_1().border_color(rgb(theme.active))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .child(summary)
                    .child(controls)
                    // Last, so it lines up whatever buttons a row has.
                    .child(
                        div()
                            .id(ElementId::Name(format!("mcp-chevron-{id}").into()))
                            .flex_none()
                            .cursor_pointer()
                            .on_click(cx.listener(move |v, _, _, c| {
                                v.open_gateway_server(chevron.clone(), c)
                            }))
                            .child(
                                svg()
                                    .path("icons/chevron-right.svg")
                                    .size(px(14.))
                                    .text_color(rgb(theme.muted)),
                            ),
                    ),
            )
            .children(
                self.gateway_feedback(Place::Row(id), cx)
                    .map(|feedback| feedback.pl(px(14.))),
            )
            .children(
                self.render_gateway_address(r, cx)
                    .map(|question| question.ml(px(14.))),
            )
            .when(editing, |row| {
                row.child(self.render_gateway_form(cx).pl(px(14.)))
            })
    }

    pub(in crate::settings_window) fn render_gateway(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let state = &self.gateway;
        if let Some(r) = self.gateway_open_server() {
            return self.render_gateway_page(r, cx);
        }
        let servers: Vec<&Record> = state.settings.active().collect();
        let mut installed = ui::SectionCard::new(theme, &fl!("settings-mcp-installed"))
            .debug_selector(|| "mcp-servers".into())
            .children(self.gateway_feedback(Place::Page, cx));
        if servers.is_empty() && !state.busy {
            installed = installed.child(fl!("settings-mcp-empty"))
        }
        let total = servers.len();
        let mut list = div().flex().flex_col().min_w_0();
        for (index, r) in servers.iter().enumerate() {
            list = list.child(self.render_gateway_server(r, index + 1 == total, cx));
        }
        installed = installed
            .child(list)
            .child(action_row(vec![self.gateway_button(
                "mcp-refresh",
                fl!("settings-mcp-refresh"),
                cx,
                |v, c| v.gateway_task(Task::Load, c),
            )]));
        // An edit happens in its own row; a record that has gone since
        // still needs its form somewhere.
        let in_row = state
            .editing
            .as_ref()
            .is_some_and(|e| servers.iter().any(|r| r.id == e.id));
        let add = if state.form.open && !in_row {
            self.render_gateway_add(cx)
        } else {
            self.render_gateway_catalog(cx)
        };
        let sync = ui::SectionCard::new(theme, &fl!("settings-mcp-fleet")).child(
            ui::row(theme, "mcp-sync-row", fl!("settings-mcp-sync"))
                .description(fl!("settings-mcp-sync-note"))
                .last()
                .switch(
                    ui::toggle(theme, "mcp-sync", state.settings.sync, !state.busy).when(
                        !state.busy,
                        |toggle| {
                            toggle.on_click(cx.listener(|v, _, _, c| v.gateway_task(Task::Sync, c)))
                        },
                    ),
                ),
        );
        let clients = McpClient::ALL
            .iter()
            .copied()
            .map(|client| {
                self.gateway_button(
                    format!("mcp-copy-{}", client.key()),
                    client.key(),
                    cx,
                    move |v, c| v.gateway_task(Task::Copy(client), c),
                )
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .children(self.render_gateway_requests(cx))
            .child(installed)
            .child(add)
            .child(sync)
            .child(
                ui::SectionCard::new(theme, &fl!("settings-mcp-copy")).child(action_row(clients)),
            )
    }
}
