//! Asks once where a client secret may go, when the MCP server rather than
//! the person chose the address.
use super::{Page, Place, Task};
use crate::{
    config::{corners, mix},
    fonts::StyledFont,
    i18n::fl,
    settings_window::{SettingsWindow, providers::action_row},
};
use gpui::{prelude::*, *};
use sheprd_mcp::{
    client::oauth::SecretAddress,
    gateway::{Auth, Record},
};

/// The host, and the port if it is not the usual one, as a browser shows it.
fn site(address: &str) -> String {
    url::Url::parse(address)
        .ok()
        .and_then(|url| {
            let host = url.host_str()?;
            Some(match url.port() {
                Some(port) => format!("{host}:{port}"),
                None => host.to_owned(),
            })
        })
        .unwrap_or_else(|| address.to_owned())
}

impl Page {
    /// Whether signing in would send the secret of `r` to an address nobody
    /// has agreed to.
    pub(in crate::settings_window) fn wants_secret_address(&self, r: &Record) -> bool {
        self.needs_address.contains(&r.id) && !self.waits_for_home(r)
    }

    /// What to run for `task`: the question first, where one is due.
    pub(in crate::settings_window) fn ask_first(&self, task: Task) -> Task {
        match task {
            Task::Login(r) | Task::Probe(r) if self.wants_secret_address(&r) => Task::Address(r),
            task => task,
        }
    }
}

impl SettingsWindow {
    /// Signs in, or for an app that signs in as itself, connects.
    pub(super) fn gateway_connect_task(record: Record) -> Task {
        if record.server.auth == Auth::Oauth {
            Task::Login(record)
        } else {
            Task::Probe(record)
        }
    }

    /// The question under a server, while its address waits for an answer.
    pub(super) fn render_gateway_address(&self, r: &Record, cx: &mut Context<Self>) -> Option<Div> {
        let state = &self.gateway;
        let (asked, address) = state.address.as_ref()?;
        if asked != r || state.place != Place::Row(r.id) {
            return None;
        }
        let theme = &self.theme;
        let warn = theme.ink(theme.palette[3]);
        let host = site(&address.token_endpoint);
        let browser = address
            .authorization_endpoint
            .as_deref()
            .map(site)
            .filter(|browser| *browser != host);
        let SecretAddress { token_endpoint, .. } = address;
        let (record, endpoint) = (r.clone(), token_endpoint.clone());
        Some(
            div()
                .debug_selector(|| "mcp-address".into())
                .flex()
                .flex_col()
                .min_w_0()
                .gap(px(8.))
                .p(px(12.))
                .rounded(px(corners::CONTROL))
                .border_1()
                .border_color(rgb(mix(theme.background, warn, 45)))
                .bg(rgb(mix(theme.background, warn, 7)))
                .child(self.gateway_label(fl!("settings-mcp-address-title", host = host)))
                .child(
                    div()
                        .debug_selector(|| "mcp-address-url".into())
                        .min_w_0()
                        .text_font(&self.config.terminal)
                        .text_size(px(11.))
                        .child(token_endpoint.clone()),
                )
                .child(self.gateway_note(fl!(
                    "settings-mcp-address-note",
                    name = r.server.name.clone()
                )))
                .children(browser.map(|browser| {
                    self.gateway_note(fl!("settings-mcp-address-browser", host = browser))
                        .debug_selector(|| "mcp-address-browser".into())
                        .text_color(rgb(warn))
                }))
                .child(action_row(vec![
                    self.gateway_primary(
                        "mcp-address-send",
                        fl!("settings-mcp-address-send"),
                        cx,
                        move |v, c| {
                            v.gateway_task(Task::Confirm(record.clone(), endpoint.clone()), c)
                        },
                    ),
                    self.gateway_button(
                        "mcp-address-cancel",
                        fl!("settings-mcp-cancel"),
                        cx,
                        |v, c| {
                            v.gateway.address = None;
                            v.gateway.phone_sign_in = None;
                            c.notify();
                        },
                    ),
                ])),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::site;

    #[test]
    fn the_host_shown_is_the_one_contacted() {
        assert_eq!(site("https://login.example.com/token"), "login.example.com");
        assert_eq!(site("https://example.com:8443/t"), "example.com:8443");
        assert_eq!(site("https://okta.com@evil.example/t"), "evil.example");
        // A look-alike shows as what it is.
        assert!(site("https://оkta.com/t").starts_with("xn--"));
    }
}
