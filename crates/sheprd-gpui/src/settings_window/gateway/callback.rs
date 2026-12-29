//! Where a browser sign-in returns: a free port for the callback, the link
//! back from the page the browser ends on, and Sheprd coming forward.
use super::{Place, form::CALLBACK};
use crate::{
    i18n::fl,
    settings_window::{
        Section, SettingsWindow, SettingsWindowHandle,
        open::{once_open, open},
    },
};
use gpui::{prelude::*, *};
use sheprd_mcp::{
    client::oauth::{CALLBACK_URL, PageText, ReturnPage, validate_callback_url},
    gateway::Record,
};
use std::net::{Ipv4Addr, Ipv6Addr, TcpListener};

/// Beside the default port, and below every system's temporary ports, so the
/// address registered with a provider is still free at the next sign-in.
const PORTS: std::ops::Range<u16> = 17_824..18_024;

fn is_free(port: u16) -> bool {
    let free = |bound: std::io::Result<TcpListener>| match bound {
        Ok(_) => true,
        // A computer without IPv6 has nothing in the way there.
        Err(error) => error.kind() != std::io::ErrorKind::AddrInUse,
    };
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok()
        && free(TcpListener::bind((Ipv6Addr::LOCALHOST, port)))
}

/// `current`, or the default callback if that is not one, on another port
/// that `free` accepts.
pub(in crate::settings_window) fn with_free_port(
    current: &str,
    free: impl Fn(u16) -> bool,
) -> Option<String> {
    let mut url = url::Url::parse(current)
        .ok()
        .filter(|_| validate_callback_url(current).is_ok())
        .or_else(|| url::Url::parse(CALLBACK_URL).ok())?;
    let taken = url.port();
    let port = PORTS
        .into_iter()
        .find(|&port| Some(port) != taken && free(port))?;
    url.set_port(Some(port)).ok()?;
    Some(url.into())
}

/// The page the browser ends on, in Sheprd's language, with a link back that
/// only names the server.
pub(in crate::settings_window) fn return_page(record: &Record) -> ReturnPage {
    ReturnPage {
        server: record.server.name.clone(),
        link: Some(crate::link::Link::Mcp { server: record.id }.to_url()),
        text: PageText {
            lang: fl!("settings-mcp-page-lang"),
            signed_in: fl!("settings-mcp-page-signed-in"),
            signed_in_detail: fl!("settings-mcp-page-signed-in-detail"),
            declined: fl!("settings-mcp-page-declined"),
            declined_detail: fl!("settings-mcp-page-declined-detail"),
            failed: fl!("settings-mcp-page-failed"),
            failed_detail: fl!("settings-mcp-page-failed-detail"),
            expired: fl!("settings-mcp-page-expired"),
            expired_detail: fl!("settings-mcp-page-expired-detail"),
            no_token: fl!("settings-mcp-page-no-token"),
            other_server: fl!("settings-mcp-page-other-server"),
            open: fl!("settings-mcp-page-open"),
        },
        ..ReturnPage::default()
    }
}

/// Shows the server `id` in Settings > MCP, or the list if there is none.
/// A web page can ask for this, so it only shows: it neither tests the
/// connection, which can start a program, nor touches a form being filled in.
pub(crate) fn show_server(source: WeakEntity<crate::SheprdWindow>, id: uuid::Uuid, cx: &mut App) {
    cx.activate(true);
    open(source, cx);
    once_open(
        move |view, window, cx| {
            view.select_section(Section::Mcp, window, cx);
            view.gateway.open = Some(id);
            view.gateway.confirm = None;
            cx.notify();
        },
        cx,
    );
}

/// Brings Settings in front of the browser a sign-in just finished in.
pub(super) fn bring_forward(cx: &mut App) {
    cx.activate(true);
    if let Some(handle) = cx.default_global::<SettingsWindowHandle>().window {
        let _ = handle.update(cx, |_, window, _| window.activate_window());
    }
}

impl SettingsWindow {
    /// Fills in a callback on a free port.
    pub(super) fn pick_callback_port(&mut self, cx: &mut Context<Self>) {
        let current = self.gateway.text(CALLBACK, cx);
        let editing = self.gateway.editing.as_ref().map(|r| r.id);
        let found = cx
            .background_executor()
            .spawn(async move { with_free_port(&current, is_free) });
        cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |view, cx| {
                let state = &mut view.gateway;
                // The form can have closed or moved on to another server.
                if !state.form.open || state.editing.as_ref().map(|r| r.id) != editing {
                    return;
                }
                state.form.copied = false;
                state.form.error = None;
                match (found, state.fields.get(CALLBACK)) {
                    (Some(url), Some(input)) => {
                        input.update(cx, |input, cx| input.set_text_quiet(&url, cx))
                    }
                    _ => state.form.error = Some(fl!("settings-mcp-no-free-port")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Opens the form of a server whose callback port was busy, with another
    /// one filled in to register and save.
    pub(super) fn replace_callback_port(&mut self, record: Record, cx: &mut Context<Self>) {
        let server = record.server.clone();
        self.fill_gateway(Some(record), server, None, cx);
        self.gateway.form.advanced = true;
        self.gateway.place = Place::Form;
        self.gateway.error = None;
        self.gateway.busy_port = None;
        self.pick_callback_port(cx);
    }
}
