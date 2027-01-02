//! Only an explicit confirmation for the saved SSH address can start a copy.
//! A desktop label need not be a valid destination for this user's SSH.

use crate::app::{
    Running,
    hosts_page::{HostsPage, Key, Listing, Target},
    sheets::{Sheet, words},
    shell::AppView,
    theme::Palette,
    widgets::{Weight, button},
};
use gpui::{
    AnyElement, ClickEvent, Context, Div, IntoElement, SharedString, Window, div, prelude::*, px,
};

pub(super) struct State {
    pub(super) host: String,
    text: String,
    running: bool,
    failed: bool,
}

impl HostsPage {
    pub(super) fn installing(&self) -> bool {
        self.install.as_ref().is_some_and(|state| state.running)
    }
}

impl AppView {
    pub(crate) fn can_install_host(&self, host: &str) -> bool {
        !self.hosts.installing()
            && !self.hosts.saving
            && !self.hosts.discovering
            && self.hosts.saved.iter().any(|name| name == host)
            && matches!(
                self.hosts.listings.get(&Key::Saved(host.to_owned())),
                Some(Listing::Failed(_) | Listing::Machines(_))
            )
    }

    pub(crate) fn install_title(&self, host: &str) -> (String, &'static str, Weight, bool) {
        (
            format!("Install Sheprd VM on {host}?"),
            "Install",
            Weight::Primary,
            true,
        )
    }

    pub(crate) fn install_details(&self, colors: &Palette) -> Vec<AnyElement> {
        [
            "This downloads a signed release and sends it over SSH. Existing installations are left alone. No administrator password is needed.",
            "On an Apple silicon Mac, the app goes in ~/Applications and opens in the background if this user is signed in.",
            "On Linux, the VM programs go in ~/.local/opt/sheprd-vm. If available, systemd starts the broker and enables it at login.",
        ].into_iter().map(|line|words(line,colors).into_any_element()).collect()
    }

    pub(super) fn host_install_card(
        &self,
        card: Div,
        host: &str,
        colors: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let state = self
            .hosts
            .install
            .as_ref()
            .filter(|state| state.host == host);
        let available = self.can_install_host(host);
        if state.is_none() && !available {
            return card;
        }
        let host = host.to_owned();
        let show = available && state.is_none_or(|state| state.failed);
        card.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .py(px(8.))
                .children(state.map(|state| {
                    div()
                        .flex_1()
                        .text_size(px(12.))
                        .text_color(if state.failed {
                            colors.danger
                        } else {
                            colors.sub
                        })
                        .child(state.text.clone())
                }))
                .when(show, |footer| {
                    footer.child(
                        button(
                            SharedString::from(format!("install-{host}")),
                            Some("icons/download.svg"),
                            "Install Sheprd VM",
                            Weight::Plain,
                            true,
                            colors,
                        )
                        .debug_selector(|| format!("install-{host}"))
                        .on_click(cx.listener(
                            move |view, _: &ClickEvent, window, cx| {
                                view.show_sheet(Sheet::InstallHost(host.clone()), window, cx);
                            },
                        )),
                    )
                }),
        )
    }

    pub(crate) fn submit_host_install(
        &mut self,
        host: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_install_host(&host) {
            return;
        }
        let Some(restart_hold) = cx
            .try_global::<Running>()
            .and_then(|running| running.updates.hold_for_remote_install())
        else {
            return;
        };
        self.close_sheet(window, cx);
        self.hosts.install = Some(State {
            host: host.clone(),
            text: "Checking the SSH host…".into(),
            running: true,
            failed: false,
        });
        cx.notify();
        let (tx, rx) = async_channel::bounded(4);
        let job = cx.background_executor().spawn(async move {
            let result = sheprd_vm_menubar::remote_install::run(&host, |line| {
                let _ = tx.try_send(line);
            });
            // Keep the hold with the work, then through delivery of its result.
            (host, result, restart_hold)
        });
        cx.spawn(async move |view, cx| {
            while let Ok(text) = rx.recv().await {
                let _ = view.update(cx, |view, cx| {
                    if let Some(state) = &mut view.hosts.install {
                        state.text = text;
                        cx.notify();
                    }
                });
            }
            let (host, result, _restart_hold) = job.await;
            let _ = view.update(cx, |view, cx| {
                let failed = result.is_err();
                let text = match result {
                    Ok(text) => text.to_owned(),
                    Err(error) => error.to_string().chars().take(320).collect(),
                };
                view.hosts.install = Some(State {
                    host: host.clone(),
                    text,
                    running: false,
                    failed,
                });
                if !failed {
                    view.hosts.listings.remove(&Key::Saved(host.clone()));
                    view.hosts.queue.push_front(Target::Saved(host));
                }
                cx.notify();
            });
        })
        .detach();
    }
}
