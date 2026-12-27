//! The authentication part of the server form, and its names on a server's page.
use super::{
    auth::{Key, take_secret_params},
    form::{AUTHORIZE_URL, CALLBACK, CLIENT, CLIENT_SECRET, SCOPE, SECRET, TOKEN_URL, URL},
};
use crate::{
    i18n::fl,
    settings_window::{SettingsWindow, providers::action_row, ui},
};
use gpui::{prelude::*, *};
use sheprd_mcp::{
    client::oauth::{CALLBACK_URL, ClientAuth},
    gateway::{Auth, Server},
};

pub(super) fn auth_label(auth: Auth) -> String {
    match auth {
        Auth::Oauth => "OAuth".to_owned(), // i18n: data
        Auth::Bearer => fl!("settings-mcp-bearer"),
        Auth::Header => fl!("settings-mcp-header-auth"),
        Auth::ClientCredentials => fl!("settings-mcp-client-credentials"),
        Auth::None => fl!("settings-mcp-no-auth"),
    }
}

impl SettingsWindow {
    /// How to sign in to a URL, and the fields that choice needs.
    pub(super) fn render_gateway_auth(&self, cx: &mut Context<Self>) -> Div {
        let state = &self.gateway;
        let view = cx.entity();
        let options = [
            Auth::Oauth,
            Auth::Bearer,
            Auth::Header,
            Auth::ClientCredentials,
            Auth::None,
        ]
        .map(|auth| (auth, auth_label(auth)));
        let block = div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(6.))
            .child(self.gateway_label(fl!("settings-mcp-auth")))
            .child(div().flex().min_w_0().child(ui::segmented(
                &self.theme,
                "mcp-auth",
                &options,
                Some(state.auth),
                !state.busy,
                move |auth, _, cx| view.update(cx, |view, cx| view.set_gateway_auth(auth, cx)),
            )));
        match state.auth {
            Auth::Oauth => block.child(self.gateway_note(fl!("settings-mcp-oauth-note"))),
            Auth::None => block,
            Auth::Bearer => block.children(self.gateway_field(
                SECRET,
                fl!("settings-mcp-token"),
                Some(if self.keeps_gateway_secret(Auth::Bearer) {
                    fl!("settings-mcp-token-kept")
                } else {
                    fl!("settings-mcp-token-note")
                }),
            )),
            Auth::Header => self.render_gateway_keys(block, cx),
            Auth::ClientCredentials => block
                .child(self.gateway_note(fl!("settings-mcp-client-credentials-note")))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .gap(px(12.))
                        .children(self.gateway_field(CLIENT, fl!("settings-mcp-client"), None))
                        .child(self.render_gateway_client_secret(cx))
                        .children(self.gateway_field(
                            SCOPE,
                            fl!("settings-mcp-scope"),
                            Some(fl!("settings-mcp-scope-note")),
                        ))
                        .children(self.gateway_field(
                            TOKEN_URL,
                            fl!("settings-mcp-token-url"),
                            Some(fl!("settings-mcp-token-url-note")),
                        )),
                ),
        }
    }

    /// Whether the edited server has a saved secret of this kind to keep.
    fn keeps_gateway_secret(&self, auth: Auth) -> bool {
        let state = &self.gateway;
        state
            .editing
            .as_ref()
            .is_some_and(|r| r.server.auth == auth && state.signed.contains(&r.server.name))
    }

    /// Refuses a secret in the URL, which is shown and may be shared, and
    /// offers to keep it as a key instead.
    pub(super) fn render_gateway_url_secret(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (_, taken) = take_secret_params(&self.gateway.text(URL, cx))?;
        let names: Vec<String> = taken.into_iter().map(|(name, _)| name).collect();
        Some(
            div()
                .debug_selector(|| "mcp-url-secret".into())
                .flex()
                .flex_col()
                .items_start()
                .min_w_0()
                .gap(px(6.))
                .child(
                    self.gateway_note(fl!("settings-mcp-url-secret", names = names.join(", ")))
                        .text_color(rgb(self.theme.ink(0xe3b341))),
                )
                .child(self.gateway_button(
                    "mcp-url-secret-move",
                    fl!("settings-mcp-url-secret-move"),
                    cx,
                    Self::move_url_secrets,
                )),
        )
    }

    fn render_gateway_keys(&self, block: Div, cx: &mut Context<Self>) -> Div {
        let keys = &self.gateway.form.keys;
        block
            .child(
                self.gateway_note(if self.keeps_gateway_secret(Auth::Header) {
                    fl!("settings-mcp-keys-kept")
                } else {
                    fl!("settings-mcp-keys-note")
                }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .gap(px(12.))
                    .children(
                        keys.iter()
                            .enumerate()
                            .map(|(index, key)| self.render_gateway_key(index, key, cx)),
                    )
                    .child(action_row(vec![self.gateway_button(
                        "mcp-key-add",
                        fl!("settings-mcp-key-add"),
                        cx,
                        |v, c| v.add_gateway_key(false, "", c),
                    )])),
            )
    }

    fn render_gateway_key(&self, index: usize, key: &Key, cx: &mut Context<Self>) -> Stateful<Div> {
        let view = cx.entity();
        div()
            // Gives the choices inside an ID of their own per key.
            .id(("mcp-key", index))
            .debug_selector(move || format!("mcp-key-{index}"))
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(ui::segmented(
                        &self.theme,
                        "mcp-key-place",
                        &[
                            (false, fl!("settings-mcp-key-header")),
                            (true, fl!("settings-mcp-key-param")),
                        ],
                        Some(key.param),
                        !self.gateway.busy,
                        move |param, _, cx| {
                            view.update(cx, |view, cx| view.set_gateway_key_place(index, param, cx))
                        },
                    ))
                    .child(self.gateway_button(
                        format!("mcp-key-remove-{index}"),
                        fl!("settings-mcp-remove"),
                        cx,
                        move |v, c| {
                            if index < v.gateway.form.keys.len() {
                                v.gateway.form.keys.remove(index);
                                v.gateway.form.error = None;
                            }
                            c.notify();
                        },
                    )),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(self.gateway_frame(key.name.clone()))
                    .child(self.gateway_frame(key.value.clone())),
            )
    }

    /// The client secret, and once there is one, how it is sent.
    fn render_gateway_client_secret(&self, cx: &mut Context<Self>) -> Div {
        let state = &self.gateway;
        let form = &state.form;
        let oauth = state.auth == Auth::Oauth;
        let here = form.client_kept
            && state
                .editing
                .as_ref()
                .is_some_and(|r| !state.needs_client.contains(&r.id));
        let note = if here {
            fl!("settings-mcp-client-secret-kept")
        } else if form.client_kept {
            fl!("settings-mcp-client-secret-missing")
        } else if oauth {
            fl!("settings-mcp-client-secret-optional")
        } else {
            fl!("settings-mcp-token-note")
        };
        let typed = !state.text(CLIENT_SECRET, cx).is_empty();
        let view = cx.entity();
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(6.))
            .children(self.gateway_field(
                CLIENT_SECRET,
                fl!("settings-mcp-client-secret"),
                Some(note),
            ))
            .when(typed || form.client_kept || !oauth, |block| {
                block
                    .child(self.gateway_note(fl!("settings-mcp-client-auth")))
                    .child(div().flex().min_w_0().child(ui::segmented(
                        &self.theme,
                        "mcp-client-auth",
                        &[
                            (ClientAuth::Basic, fl!("settings-mcp-client-basic")),
                            (ClientAuth::Post, fl!("settings-mcp-client-post")),
                        ],
                        Some(form.client_auth),
                        !state.busy,
                        move |auth, _, cx| {
                            view.update(cx, |view, cx| {
                                view.gateway.form.client_auth = auth;
                                view.gateway.form.error = None;
                                cx.notify();
                            })
                        },
                    )))
            })
            .when(oauth && form.client_kept, |block| {
                block.child(action_row(vec![self.gateway_button(
                    "mcp-client-secret-remove",
                    fl!("settings-mcp-client-secret-remove"),
                    cx,
                    |v, c| {
                        v.gateway.form.client_kept = false;
                        c.notify();
                    },
                )]))
            })
    }

    /// The person's own OAuth app, under More options.
    pub(super) fn render_gateway_app(&self, cx: &mut Context<Self>) -> Div {
        let state = &self.gateway;
        let named = !state.text(CLIENT, cx).is_empty();
        div()
            .debug_selector(|| "mcp-app".into())
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(12.))
            .children(self.gateway_field(
                CLIENT,
                fl!("settings-mcp-client"),
                Some(fl!("settings-mcp-client-note")),
            ))
            .when(named, |block| block.child(self.render_gateway_callback(cx)))
            .child(self.render_gateway_client_secret(cx))
            .children(self.gateway_field(
                SCOPE,
                fl!("settings-mcp-scope"),
                Some(fl!("settings-mcp-scope-note")),
            ))
            .children(self.gateway_field(
                AUTHORIZE_URL,
                fl!("settings-mcp-authorize-url"),
                Some(fl!("settings-mcp-endpoints-note")),
            ))
            .children(self.gateway_field(TOKEN_URL, fl!("settings-mcp-token-url"), None))
            .children(self.gateway_field(
                CALLBACK,
                fl!("settings-mcp-callback-url"),
                Some(fl!("settings-mcp-callback-url-note")),
            ))
    }

    /// The address to register with the provider for the app just named.
    fn render_gateway_callback(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let custom = self.gateway.text(CALLBACK, cx);
        let address = if custom.is_empty() {
            CALLBACK_URL.to_owned()
        } else {
            custom
        };
        let shown = address.clone();
        div()
            .debug_selector(|| "mcp-callback".into())
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(4.))
            .child(self.gateway_note(fl!("settings-mcp-callback-register")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .min_w_0()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(rgb(theme.foreground))
                            .child(shown),
                    )
                    .child(div().flex_none().child(self.gateway_button(
                        "mcp-callback-copy",
                        if self.gateway.form.copied {
                            fl!("settings-mcp-callback-copied")
                        } else {
                            fl!("settings-mcp-callback-copy")
                        },
                        cx,
                        move |v, c| {
                            crate::window::clipboard::write::write_item(
                                ClipboardItem::new_string(address.clone()),
                                c,
                            );
                            v.gateway.form.copied = true;
                            c.notify();
                        },
                    )))
                    .child(div().flex_none().child(self.gateway_button(
                        "mcp-callback-port",
                        fl!("settings-mcp-callback-port"),
                        cx,
                        Self::pick_callback_port,
                    ))),
            )
    }

    /// How a server signs in, for its page. Names only, never values.
    pub(super) fn gateway_auth_facts(server: &Server) -> Vec<(&'static str, String, String)> {
        let mut facts = vec![("auth", fl!("settings-mcp-auth"), auth_label(server.auth))];
        let headers: Vec<&str> = server.secret_headers().collect();
        if !headers.is_empty() {
            facts.push(("headers", fl!("settings-mcp-headers"), headers.join(", ")));
        }
        if !server.params.is_empty() {
            facts.push((
                "params",
                fl!("settings-mcp-params"),
                server.params.join(", "),
            ));
        }
        facts
    }
}
