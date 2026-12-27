//! The popover under a shared chat's Live pill: who watches, the link to copy
//! again, and Stop sharing. It reads and stops shares through the Share this
//! session dialog's own state, which Share settings then opens in full.
// i18n: migrated

use super::{BusyState, ShareBackend, ShareDialog, expiry};
use crate::{
    SheprdWindow, chat,
    config::corners,
    i18n::fl,
    menu::Page,
    remote::dialog::{Tone, button},
};
use gpui::{prelude::*, *};
use sheprd_remote_control::control::{
    self, Response,
    sharing::{ShareCreated, ShareLink, ShareMode, ShareSummary},
};
use std::{collections::BTreeMap, time::Duration};
use uuid::Uuid;

/// How often the open popover reads this computer's shares again.
const EVERY: Duration = Duration::from_secs(3);
/// The most links kept to copy again.
const MAX_LINKS: usize = 64;

/// The links created since the app started. The daemon keeps only a verifier
/// of each, so none can be asked for again; they stay in memory, never on
/// disk, and go when their share stops or expires.
#[derive(Default)]
struct Links(BTreeMap<Uuid, (u64, ShareLink)>);

impl Global for Links {}

/// Keeps `created`'s link for the popover to copy again.
pub(super) fn remember(created: &ShareCreated, cx: &mut App) {
    let links = &mut cx.default_global::<Links>().0;
    let now = crate::remote::now_ms();
    links.retain(|_, (expires, _)| *expires > now);
    if links.len() >= MAX_LINKS
        && let Some(first) = links
            .iter()
            .min_by_key(|(_, (expires, _))| *expires)
            .map(|(share, _)| *share)
    {
        links.remove(&first);
    }
    links.insert(
        created.share.share,
        (created.share.expires_ms, created.link.clone()),
    );
}

pub(super) fn forget(share: Uuid, cx: &mut App) {
    cx.default_global::<Links>().0.remove(&share);
}

fn link(share: Uuid, cx: &App) -> Option<ShareLink> {
    let (_, link) = cx.try_global::<Links>()?.0.get(&share)?;
    Some(link.clone())
}

/// What only the popover needs of the dialog's state.
#[derive(Default)]
pub(super) struct Live {
    /// The host has said which shares are active.
    listed: bool,
    failed: Option<String>,
    copied: Option<Uuid>,
    _follow: Option<Task<()>>,
}

impl Live {
    pub(super) fn listed(&mut self) {
        self.listed = true;
        self.failed = None;
    }

    pub(super) fn answered(&mut self, answer: &Result<Response, control::Error>) {
        match answer {
            Ok(_) => self.listed(),
            Err(error) => self.failed = Some(error.to_string()),
        }
    }
}

impl SheprdWindow {
    /// Opens the popover for a shared chat, hanging from `anchor`. With
    /// remote control off there is nothing to manage, so the dialog says so.
    pub(crate) fn open_live_share(
        &mut self,
        target: &chat::Target,
        agent: String,
        anchor: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open_share_session_for(target, agent, window, cx) {
            self.show_live_share(anchor, cx);
        }
    }

    pub(super) fn show_live_share(&mut self, anchor: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(dialog) = self.menu.remote_share.as_mut().filter(|open| open.enabled) else {
            return;
        };
        dialog.live._follow = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(EVERY).await;
                let open = this.update(cx, |view, cx| {
                    let open = view.menu.page == Some(Page::ShareLive);
                    let idle = view
                        .menu
                        .remote_share
                        .as_ref()
                        .is_some_and(|dialog| dialog.busy == BusyState::Idle);
                    if open && idle {
                        view.refresh_share_list(cx);
                    }
                    open
                });
                if !matches!(open, Ok(true)) {
                    return;
                }
            }
        }));
        self.menu.anchor = anchor;
        self.menu.page = Some(Page::ShareLive);
        cx.notify();
    }

    /// The whole dialog, in the popover's place.
    fn open_live_share_settings(&mut self, cx: &mut Context<Self>) {
        if self.menu.remote_share.is_some() {
            self.menu.page = Some(Page::ShareSession);
            cx.notify();
        }
    }

    pub(super) fn copy_live_share(&mut self, share: Uuid, cx: &mut Context<Self>) {
        let Some(link) = link(share, cx) else {
            return;
        };
        crate::window::clipboard::write::write_item(
            ClipboardItem::new_string(link.expose().to_owned()),
            cx,
        );
        if let Some(dialog) = self.menu.remote_share.as_mut() {
            dialog.live.copied = Some(share);
        }
        cx.notify();
    }

    pub(in crate::remote) fn render_live_share(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let Some(dialog) = &self.menu.remote_share else {
            return div();
        };
        let small = px((self.config.ui.size - 1.).max(10.));
        let quiet = |text: String| {
            div()
                .text_size(small)
                .text_color(rgb(theme.subtext()))
                .child(text)
        };
        let error = dialog.error.as_ref().or(dialog.live.failed.as_ref());
        let status = if !dialog.active.is_empty() {
            None
        } else if let ShareBackend::Unsupported { host_name } = &dialog.backend {
            Some(fl!(
                "remote-share-host-unsupported",
                host = crate::notifications::safe_text(host_name, 48)
            ))
        } else if dialog.live.listed {
            Some(fl!("remote-share-live-none"))
        } else if dialog.client.is_none() && matches!(dialog.backend, ShareBackend::Local) {
            Some(fl!("remote-share-unavailable"))
        } else if error.is_none() {
            Some(fl!("remote-share-live-loading"))
        } else {
            None
        };
        let gone = dialog.live.listed && dialog.active.is_empty();
        // One share stops from the footer; several each carry their own.
        let only = match dialog.active.as_slice() {
            [share] => Some(share),
            _ => None,
        };
        div()
            .debug_selector(|| "remote-share-live".into())
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(fl!("remote-share-live-title")),
                    )
                    .children(only.map(|share| quiet(meta(share)).flex_none())),
            )
            .children(status.map(|text| quiet(text).debug_selector(|| "share-live-status".into())))
            .children(
                dialog
                    .active
                    .iter()
                    .map(|share| self.render_live_row(dialog, share, only.is_none(), small, cx)),
            )
            .children(error.map(|error| {
                div()
                    .debug_selector(|| "remote-share-error".into())
                    .text_size(small)
                    .text_color(crate::menu::danger(theme))
                    .child(crate::notifications::safe_text(error, 240))
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pt(px(6.))
                    .border_t_1()
                    .border_color(rgb(theme.active))
                    .child(
                        button(
                            theme,
                            "share-live-settings",
                            if gone {
                                fl!("remote-share-live-again")
                            } else {
                                fl!("remote-share-live-settings")
                            },
                            Tone::Plain,
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.open_live_share_settings(cx);
                        })),
                    )
                    .children(only.map(|share| self.live_stop(dialog, share, cx))),
            )
    }

    /// One share: its link while this app still has it, and its watchers.
    fn render_live_row(
        &self,
        dialog: &ShareDialog,
        entry: &ShareSummary,
        several: bool,
        small: Pixels,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let share = entry.share;
        let subtext = rgb(theme.subtext());
        let link = match link(share, cx) {
            Some(link) => div()
                .flex()
                .items_center()
                .gap(px(8.))
                .pl(px(8.))
                .rounded(px(corners::CONTROL))
                .border_1()
                .border_color(rgb(theme.active))
                .bg(rgb(theme.background))
                .child(
                    svg()
                        .path("icons/link.svg")
                        .size(px(12.))
                        .flex_none()
                        .text_color(subtext),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(small)
                        .text_color(subtext)
                        .child(crate::notifications::safe_text(
                            link.expose()
                                .strip_prefix("https://")
                                .unwrap_or(link.expose()),
                            72,
                        )),
                )
                .child(
                    button(
                        theme,
                        "share-live-copy",
                        if dialog.live.copied == Some(share) {
                            fl!("remote-share-copied")
                        } else {
                            fl!("remote-share-copy")
                        },
                        Tone::Primary,
                        true,
                    )
                    .flex_none()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.copy_live_share(share, cx);
                    })),
                ),
            None => div()
                .debug_selector(|| "share-live-no-link".into())
                .text_size(small)
                .text_color(subtext)
                .child(fl!("remote-share-live-no-link")),
        };
        let watched = entry.viewers > 0;
        div()
            // Its buttons' ids are its own, however many shares are listed.
            .id(SharedString::from(format!("share-live-{share}")))
            .flex()
            .flex_col()
            .gap(px(8.))
            .when(several, |row| {
                row.child(
                    div()
                        .text_size(small)
                        .text_color(subtext)
                        .child(meta(entry)),
                )
            })
            .child(link)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        svg()
                            .path("icons/user.svg")
                            .size(px(12.))
                            .flex_none()
                            .text_color(if watched {
                                crate::menu::accent(theme)
                            } else {
                                subtext
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .when(!watched, |text| text.text_color(subtext))
                            .child(if watched {
                                fl!("remote-share-live-watching", count = entry.viewers)
                            } else {
                                fl!("remote-share-live-nobody")
                            }),
                    )
                    .children(several.then(|| self.live_stop(dialog, entry, cx))),
            )
    }

    fn live_stop(
        &self,
        dialog: &ShareDialog,
        entry: &ShareSummary,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let share = entry.share;
        let idle = dialog.busy == BusyState::Idle;
        button(
            &self.theme,
            "share-live-stop",
            match (dialog.busy, entry.mode) {
                (BusyState::Stopping, _) => fl!("remote-share-stopping"),
                (_, ShareMode::Static) => fl!("remote-share-delete"),
                (_, ShareMode::Live) => fl!("remote-share-stop"),
            },
            Tone::Danger,
            idle,
        )
        .flex_none()
        .when(idle, |button| {
            button.on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.stop_share(share, cx);
            }))
        })
    }
}

/// What guests may do, and for how much longer.
fn meta(entry: &ShareSummary) -> String {
    let left = entry.expires_ms.saturating_sub(crate::remote::now_ms()) / 1_000;
    // Whole minutes, as the length helper words nothing finer.
    let left = expiry::length((left / 60).max(1) * 60);
    match entry.mode {
        ShareMode::Live => fl!("remote-share-live-meta", left = left),
        ShareMode::Static => fl!("remote-share-live-meta-snapshot", left = left),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
