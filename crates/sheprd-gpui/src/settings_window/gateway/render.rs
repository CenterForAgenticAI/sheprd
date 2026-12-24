//! Rendering for Settings > MCP: requests to review and installed servers.
use super::{Place, Task, server_target_summary};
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
use std::collections::BTreeSet;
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
    fn gateway_feedback(&self, place: Place, cx: &mut Context<Self>) -> Option<Div> {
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
        Some(
            div()
                .debug_selector(|| "mcp-feedback".into())
                .flex()
                .items_center()
                .gap(px(10.))
                .child(banner.min_w_0())
                .children(cancel),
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
                        if let McpAction::Add { target, args } = &action {
                            view.propose_gateway(name.clone(), target.clone(), args.clone(), cx);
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
                                    view.gateway_task(Task::Login(r), cx)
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
    fn gateway_state(&self, r: &Record) -> (String, u32) {
        let theme = &self.theme;
        let state = &self.gateway;
        let server = &r.server;
        let good = theme.ink(theme.palette[2]);
        let attention = theme.ink(theme.palette[3]);
        let (mut text, color) = if !state.settings.trusted(r) {
            (fl!("settings-mcp-untrusted"), attention)
        } else if !server.enabled {
            (fl!("settings-mcp-off"), theme.muted)
        } else if server.requires_secret() && !state.signed.contains(&server.name) {
            if server.auth == Auth::Oauth && r.shared && r.home != state.settings.member {
                (fl!("settings-mcp-waiting"), attention)
            } else {
                (fl!("settings-mcp-needed"), attention)
            }
        } else if let Some(count) = state.connections.local.get(&server.name) {
            (
                fl!("settings-mcp-connected", count = count.to_string()),
                good,
            )
        } else {
            (fl!("settings-mcp-ready"), good)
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

    /// The tools a connected server offers, and its less common actions.
    fn render_gateway_details(&self, r: &Record, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let state = &self.gateway;
        let server = &r.server;
        let id = r.id;
        let trusted = state.settings.trusted(r);
        let signed = state.signed.contains(&server.name);
        let mut buttons = vec![];
        if trusted {
            if server.enabled {
                let item = r.clone();
                buttons.push(self.gateway_button(
                    format!("mcp-probe-{id}"),
                    fl!("settings-mcp-probe"),
                    cx,
                    move |v, c| v.gateway_task(Task::Probe(item.clone()), c),
                ));
            }
            if server.auth == Auth::Oauth {
                let item = r.clone();
                buttons.push(self.gateway_button(
                    format!("mcp-in-{id}"),
                    if r.shared && r.home != state.settings.member {
                        fl!("settings-mcp-move")
                    } else if signed {
                        fl!("settings-mcp-in-again")
                    } else {
                        fl!("settings-mcp-in")
                    },
                    cx,
                    move |v, c| v.gateway_task(Task::Login(item.clone()), c),
                ));
            }
            if signed {
                let item = r.clone();
                buttons.push(self.gateway_button(
                    format!("mcp-out-{id}"),
                    fl!("settings-mcp-out"),
                    cx,
                    move |v, c| v.gateway_task(Task::Forget(item.clone()), c),
                ));
            }
            if state.settings.sync && !state.settings.member.is_empty() && !r.shared {
                let item = r.clone();
                buttons.push(self.gateway_button(
                    format!("mcp-share-{id}"),
                    fl!("settings-mcp-share"),
                    cx,
                    move |v, c| {
                        let mut new = item.clone();
                        new.shared = true;
                        v.gateway_task(Task::Put(Some(item.clone()), Box::new(new)), c)
                    },
                ));
            }
        }
        let item = r.clone();
        buttons.push(self.gateway_button(
            format!("mcp-remove-{id}"),
            if state.confirm.as_ref() == Some(r) {
                fl!("settings-mcp-confirm")
            } else {
                fl!("settings-mcp-remove")
            },
            cx,
            move |v, c| v.gateway_request_remove(item.clone(), c),
        ));
        let prefix = format!("{}__", server.name);
        let mut tools: BTreeSet<&str> = state
            .connections
            .inventory
            .iter()
            .flat_map(|inventory| &inventory.tools)
            .filter_map(|tool| tool.strip_prefix(&prefix))
            .collect();
        if tools.is_empty()
            && let Some((_, tested)) = state.tested.get(&id).filter(|(tested, _)| tested == r)
        {
            tools.extend(tested.iter().map(String::as_str));
        }
        let tools = if tools.is_empty() {
            div()
                .text_size(px(11.))
                .text_color(rgb(theme.subtext()))
                .child(fl!("settings-mcp-tools-unknown"))
        } else {
            div()
                .debug_selector(move || format!("mcp-tool-list-{id}"))
                .flex()
                .flex_wrap()
                .gap(px(4.))
                .children(tools.into_iter().map(|tool| {
                    div()
                        .px(px(6.))
                        .py(px(1.))
                        .rounded(px(crate::config::corners::SMALL))
                        .bg(rgb(theme.active))
                        .text_size(px(11.))
                        .child(tool.to_owned())
                }))
        };
        div()
            .debug_selector(move || format!("mcp-details-{id}"))
            .flex()
            .flex_col()
            .gap(px(8.))
            .pl(px(22.))
            .child(tools)
            .child(action_row(buttons))
    }

    fn render_gateway_server(&self, r: &Record, last: bool, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let state = &self.gateway;
        let server = &r.server;
        let id = r.id;
        let trusted = state.settings.trusted(r);
        let editing = state.form.open && state.editing.as_ref().is_some_and(|e| e.id == id);
        let expanded = state.expanded == Some(id) && !editing;
        let (status, color) = self.gateway_state(r);
        let summary = div()
            .id(ElementId::Name(format!("mcp-expand-{id}").into()))
            .debug_selector(move || format!("mcp-expand-{id}"))
            .role(Role::Button)
            .aria_label(format!("{} {status}", server.name))
            .aria_expanded(expanded)
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(8.))
            .cursor_pointer()
            .on_click(cx.listener(move |v, _, _, c| {
                let open = v.gateway.expanded == Some(id);
                v.gateway.expanded = (!open).then_some(id);
                v.gateway.confirm = None;
                c.notify();
            }))
            .child(
                svg()
                    .path(if expanded {
                        "icons/chevron-down.svg"
                    } else {
                        "icons/chevron-right.svg"
                    })
                    .size(px(14.))
                    .flex_none()
                    .text_color(rgb(theme.muted)),
            )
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
                            .child(server_target_summary(server)),
                    ),
            );
        let mut controls = div().flex().flex_none().items_center().gap(px(8.));
        let needs_sign_in = trusted
            && server.enabled
            && server.auth == Auth::Oauth
            && !state.signed.contains(&server.name)
            && !(r.shared && r.home != state.settings.member);
        if needs_sign_in {
            let item = r.clone();
            controls = controls.child(self.gateway_primary(
                format!("mcp-sign-in-{id}"),
                fl!("settings-mcp-in"),
                cx,
                move |v, c| v.gateway_task(Task::Login(item.clone()), c),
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
                    .child(controls),
            )
            .children(
                self.gateway_feedback(Place::Row(id), cx)
                    .map(|feedback| feedback.pl(px(22.))),
            )
            .when(expanded, |row| {
                row.child(self.render_gateway_details(r, cx))
            })
            .when(editing, |row| {
                row.child(self.render_gateway_form(cx).pl(px(22.)))
            })
    }

    pub(in crate::settings_window) fn render_gateway(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let state = &self.gateway;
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
