//! Rendering for the Add and Edit server form in Settings > MCP.
use super::{
    Place, Task,
    form::{AGENTS, COMMAND, NAME, SEARCH, TOOLS, URL},
};
use crate::{
    control::protocol::app::{McpAuth, McpSignIn},
    i18n::fl,
    search_input::SearchInput,
    settings_window::{
        SettingsWindow,
        providers::{action_row, clickable_button, feedback_banner, labeled_input},
        ui,
    },
};
use gpui::{prelude::*, *};
use sheprd_mcp::gateway::{Auth, PRESETS, Preset, Server};

/// Few enough servers to read need no search field.
const SEARCH_FROM: usize = 9;

impl SettingsWindow {
    pub(super) fn gateway_note(&self, text: String) -> Div {
        div()
            .text_size(px(11.))
            .line_height(px(15.))
            .text_color(rgb(self.theme.subtext()))
            .child(text)
    }

    pub(super) fn gateway_label(&self, text: String) -> Div {
        div()
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .child(text)
    }

    /// One of the form's fields. Empty before the page first opened.
    pub(super) fn gateway_field(
        &self,
        field: usize,
        label: String,
        note: Option<String>,
    ) -> Option<Div> {
        let input = self.gateway.fields.get(field)?.clone();
        Some(labeled_input(&self.theme, label, note, input))
    }

    /// The servers to pick from: recommended ones, then imported ones.
    pub(super) fn render_gateway_catalog(&self, cx: &mut Context<Self>) -> ui::SectionCard {
        let theme = &self.theme;
        let state = &self.gateway;
        let mut card = ui::SectionCard::new(theme, &fl!("settings-mcp-add"))
            .debug_selector(|| "mcp-add".into())
            .child(action_row(vec![
                self.gateway_primary("mcp-new", fl!("settings-mcp-new"), cx, |v, c| {
                    v.open_gateway_form(c)
                }),
                self.gateway_button("mcp-import", fl!("settings-mcp-import"), cx, |v, c| {
                    v.gateway_task(Task::Import, c)
                }),
            ]));
        let mut query = String::new();
        if PRESETS.len() + state.imports.len() >= SEARCH_FROM {
            query = state.text(SEARCH, cx).to_ascii_lowercase();
            card = card.children(self.gateway_field(SEARCH, fl!("settings-mcp-search"), None));
        }
        let mut rows = Vec::new();
        for &preset in PRESETS.iter().filter(|preset| preset.matches_query(&query)) {
            let added = self.gateway_preset_record(preset).is_some();
            let label = if added {
                fl!("settings-mcp-added")
            } else {
                fl!("settings-mcp-pick")
            };
            rows.push(
                ui::row(theme, format!("mcp-catalog-{}", preset.id), preset.name)
                    .description(preset.target_display())
                    .control(
                        clickable_button(
                            theme,
                            format!("mcp-preset-{}", preset.id),
                            label,
                            !state.busy && !added,
                            cx.listener(move |v, _, _, c| {
                                v.fill_gateway(None, preset.to_server(), Some(preset), c)
                            }),
                        )
                        .aria_label(format!(
                            "{} {}",
                            fl!("settings-mcp-pick"),
                            preset.name
                        )),
                    ),
            );
        }
        for (index, server) in state.imports.iter().enumerate() {
            if !server.name.to_ascii_lowercase().contains(&query) {
                continue;
            }
            let item = server.clone();
            rows.push(
                ui::row(theme, format!("mcp-imported-{index}"), server.name.clone())
                    .description(super::server_target_summary(server))
                    .control(self.gateway_button(
                        format!("mcp-import-{index}"),
                        fl!("settings-mcp-pick"),
                        cx,
                        move |v, c| v.fill_gateway(None, item.clone(), None, c),
                    )),
            );
        }
        let total = rows.len();
        card.child(
            div()
                .flex()
                .flex_col()
                .child(self.gateway_label(fl!("settings-mcp-recommended")))
                .children(rows.into_iter().enumerate().map(|(index, row)| {
                    if index + 1 == total { row.last() } else { row }
                })),
        )
    }

    fn render_gateway_preset(&self, preset: Preset, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let link = |id: String, label: String, url: &'static str, cx: &mut Context<Self>| {
            clickable_button(
                theme,
                id,
                label,
                true,
                cx.listener(move |_, _, _, cx| cx.open_url(url)),
            )
            .into_any_element()
        };
        let mut links = Vec::new();
        if let Some(url) = preset.install_url {
            links.push(link(
                format!("mcp-preset-install-{}", preset.id),
                fl!("settings-browser-mcp-install-extension"),
                url,
                cx,
            ));
        }
        links.push(link(
            format!("mcp-preset-docs-{}", preset.id),
            fl!("settings-browser-mcp-docs"),
            preset.docs_url,
            cx,
        ));
        let mut block = div().flex().flex_col().gap(px(6.));
        if preset.uses_npx()
            && self.gateway.npx_available == Some(false)
            && let Some(url) = preset.runtime_url
        {
            block = block.child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(theme.ink(0xe3b341)))
                    .child(fl!("settings-browser-mcp-npx-missing")),
            );
            links.push(link(
                "mcp-preset-install-node".into(),
                fl!("settings-browser-mcp-install-node"),
                url,
                cx,
            ));
        }
        block.child(action_row(links))
    }

    /// The frame of a field that shares its row with others.
    pub(super) fn gateway_frame(&self, input: Entity<SearchInput>) -> Div {
        let theme = &self.theme;
        div()
            .flex_1()
            .min_w_0()
            .px(px(8.))
            .py(px(5.))
            .rounded(px(crate::config::corners::CONTROL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.background))
            .child(input)
    }

    /// The environment and folder a command runs with.
    fn render_gateway_process(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let state = &self.gateway;
        let mut block = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(self.gateway_label(fl!("settings-mcp-variables")))
            .child(self.gateway_note(fl!("settings-mcp-variables-note")));
        for (name, value) in &state.form.env {
            block = block.child(self.gateway_note(format!("{name}={value}")));
        }
        for (index, (name, value)) in state.form.secrets.iter().enumerate() {
            block = block.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(self.gateway_frame(name.clone()))
                    .child(self.gateway_frame(value.clone()))
                    .child(self.gateway_button(
                        format!("mcp-variable-remove-{index}"),
                        fl!("settings-mcp-remove"),
                        cx,
                        move |v, c| {
                            if index < v.gateway.form.secrets.len() {
                                v.gateway.form.secrets.remove(index);
                            }
                            c.notify();
                        },
                    )),
            );
        }
        block
            .child(action_row(vec![self.gateway_button(
                "mcp-variable-add",
                fl!("settings-mcp-variable-add"),
                cx,
                |v, c| v.add_gateway_secret("", c),
            )]))
            .child(
                ui::row(theme, "mcp-workspace-row", fl!("settings-mcp-workspace"))
                    .description(fl!("settings-mcp-workspace-note"))
                    .last()
                    .switch(
                        ui::toggle(theme, "mcp-workspace", state.workspace, !state.busy).on_click(
                            cx.listener(|v, _, _, c| {
                                v.gateway.workspace = !v.gateway.workspace;
                                c.notify();
                            }),
                        ),
                    ),
            )
    }

    /// The form's fields and buttons, for the Add card or an installed row.
    pub(super) fn render_gateway_form(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let state = &self.gateway;
        let form = &state.form;
        let view = cx.entity();
        let mut body = div()
            .debug_selector(|| "mcp-form".into())
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(12.))
            .children(
                state
                    .selected_preset
                    .map(|preset| self.render_gateway_preset(preset, cx)),
            )
            .child(div().flex().child(ui::segmented(
                theme,
                "mcp-transport",
                &[
                    (true, fl!("settings-mcp-remote")),
                    (false, fl!("settings-mcp-local")),
                ],
                Some(form.remote),
                !state.busy,
                move |remote, _, cx| {
                    view.update(cx, |view, cx| view.set_gateway_remote(remote, cx))
                },
            )));
        body = if form.remote {
            body.children(self.gateway_field(
                URL,
                fl!("settings-mcp-url"),
                Some(fl!("settings-mcp-url-note")),
            ))
            .when(state.sends_clear_text(cx), |body| {
                body.child(
                    div()
                        .debug_selector(|| "mcp-http-warning".into())
                        .text_size(px(11.))
                        .line_height(px(15.))
                        .text_color(rgb(theme.ink(0xe3b341)))
                        .child(fl!("settings-mcp-http-warning")),
                )
            })
            .children(self.render_gateway_url_secret(cx))
        } else {
            body.children(self.gateway_field(
                COMMAND,
                fl!("settings-mcp-command"),
                Some(fl!("settings-mcp-command-note")),
            ))
        };
        body = body
            .children(self.gateway_field(NAME, fl!("settings-mcp-name"), None))
            .child(if form.remote {
                self.render_gateway_auth(cx)
            } else {
                self.render_gateway_process(cx)
            })
            .child(action_row(vec![self.gateway_button(
                "mcp-advanced",
                if form.advanced {
                    fl!("settings-mcp-advanced-hide")
                } else {
                    fl!("settings-mcp-advanced")
                },
                cx,
                |v, c| {
                    v.gateway.form.advanced = !v.gateway.form.advanced;
                    c.notify();
                },
            )]));
        if form.advanced {
            body = body
                .children(self.gateway_field(
                    AGENTS,
                    fl!("settings-mcp-agents"),
                    Some(fl!("settings-mcp-all-note")),
                ))
                .children(self.gateway_field(
                    TOOLS,
                    fl!("settings-mcp-tools"),
                    Some(fl!("settings-mcp-all-note")),
                ))
                .when(form.remote && state.auth == Auth::Oauth, |body| {
                    body.child(self.render_gateway_app(cx))
                });
        }
        let running = state.place == Place::Form;
        let error = form
            .error
            .as_deref()
            .or(state.error.as_deref().filter(|_| running));
        let status = state.status.as_deref().filter(|_| running);
        let untrusted = state
            .editing
            .as_ref()
            .is_some_and(|r| !state.settings.trusted(r));
        let save = if untrusted {
            fl!("settings-mcp-approve")
        } else if state.editing.is_some() {
            fl!("settings-mcp-save")
        } else if form.remote && state.auth == Auth::Oauth {
            fl!("settings-mcp-add-sign-in")
        } else {
            fl!("settings-mcp-add-connect")
        };
        body.children(
            feedback_banner(theme, status, error)
                .map(|banner| banner.debug_selector(|| "mcp-form-feedback".into())),
        )
        .child(action_row(vec![
            self.gateway_primary("mcp-save", save, cx, Self::gateway_save),
            self.gateway_button("mcp-reset", fl!("settings-mcp-cancel"), cx, |v, c| {
                v.close_gateway_form(c)
            }),
        ]))
    }

    /// The Add card while a new server is being described.
    pub(super) fn render_gateway_add(&self, cx: &mut Context<Self>) -> ui::SectionCard {
        ui::SectionCard::new(&self.theme, &fl!("settings-mcp-add"))
            .debug_selector(|| "mcp-add".into())
            .child(self.render_gateway_form(cx))
    }

    /// Fills the form with what `sheprd mcp servers add` proposed.
    pub(in crate::settings_window) fn propose_gateway(
        &mut self,
        name: String,
        target: String,
        args: Vec<String>,
        sign_in: McpSignIn,
        cx: &mut Context<Self>,
    ) {
        let mut server = Server {
            name,
            args,
            ..Server::default()
        };
        if target.contains("://") {
            server.url = Some(target);
            server.auth = match sign_in.auth {
                None | Some(McpAuth::Oauth) => Auth::Oauth,
                Some(McpAuth::Bearer) => Auth::Bearer,
                Some(McpAuth::Keys) => Auth::Header,
                Some(McpAuth::ClientCredentials) => Auth::ClientCredentials,
                Some(McpAuth::None) => Auth::None,
            };
            server.headers = sign_in.headers;
            server.params = sign_in.params;
            server.client_id = sign_in.client_id;
            server.app.scope = sign_in.scope;
            server.app.callback_url = sign_in.callback_url;
        } else {
            server.command = Some(target);
        }
        self.fill_gateway(None, server, None, cx);
    }
}
