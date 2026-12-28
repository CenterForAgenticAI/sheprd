//! The popover under a shared chat's Live pill: who watches, the link to copy
//! again, and Stop sharing. It reads and stops shares through the Share this
//! session dialog's own state, which Share settings then opens in full.
// i18n: migrated

use super::{BusyState, ShareBackend, ShareDialog, ShareOwner, expiry};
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

/// A link created since the app started, and what it opens.
struct Kept {
    expires_ms: u64,
    link: ShareLink,
    owner: ShareOwner,
    share_key: String,
}

/// The links kept to copy again. The daemon keeps only a verifier of each,
/// so none can be asked for again; they stay in memory, never on disk, and
/// go when their share expires, stops, or is no longer listed by its host.
#[derive(Default)]
struct Links {
    kept: BTreeMap<Uuid, Kept>,
    expiry: Option<Task<()>>,
}

impl Global for Links {}

/// Keeps `created`'s link for the popover to copy again.
pub(super) fn remember(share_key: &str, owner: ShareOwner, created: &ShareCreated, cx: &mut App) {
    let kept = &mut cx.default_global::<Links>().kept;
    if kept.len() >= MAX_LINKS
        && let Some(first) = kept
            .iter()
            .min_by_key(|(_, link)| link.expires_ms)
            .map(|(share, _)| *share)
    {
        kept.remove(&first);
    }
    kept.insert(
        created.share.share,
        Kept {
            expires_ms: created.share.expires_ms,
            link: created.link.clone(),
            owner,
            share_key: share_key.to_owned(),
        },
    );
    arm_expiry(cx);
}

/// Drops each link as its share expires, with nothing else happening.
fn arm_expiry(cx: &mut App) {
    let next = cx
        .default_global::<Links>()
        .kept
        .values()
        .map(|link| link.expires_ms)
        .min();
    let task = next.map(|at| {
        let left = Duration::from_millis(at.saturating_sub(crate::remote::now_ms()));
        cx.spawn(async move |cx| {
            cx.background_executor().timer(left).await;
            cx.update(|cx| {
                cx.default_global::<Links>()
                    .kept
                    .retain(|_, link| link.expires_ms > at);
                arm_expiry(cx);
            });
        })
    });
    cx.default_global::<Links>().expiry = task;
}

pub(super) fn forget(share: Uuid, cx: &mut App) {
    cx.default_global::<Links>().kept.remove(&share);
    arm_expiry(cx);
}

/// Drops the links of the dialog's chat that `owner`, having just listed its
/// shares, no longer has.
pub(super) fn keep_listed(dialog: &ShareDialog, owner: ShareOwner, cx: &mut App) {
    cx.default_global::<Links>().kept.retain(|share, link| {
        link.share_key != dialog.share_key
            || link.owner != owner
            || dialog.active_owners.contains_key(share)
    });
    arm_expiry(cx);
}

/// Drops the links of a chat this computer's daemon no longer shares.
pub(in crate::remote) fn forget_ended(share_key: &str, cx: &mut App) {
    cx.default_global::<Links>()
        .kept
        .retain(|_, link| link.share_key != share_key || link.owner != ShareOwner::Local);
    arm_expiry(cx);
}

fn link(share: Uuid, cx: &App) -> Option<ShareLink> {
    let link = cx.try_global::<Links>()?.kept.get(&share)?;
    Some(link.link.clone())
}

/// What only the popover needs of the dialog's state.
#[derive(Default)]
pub(super) struct Live {
    /// The host has said which shares are active.
    listed: bool,
    /// This computer's shares are being read now.
    pub(super) asking: bool,
    failed: Option<String>,
    copied: Option<Uuid>,
    /// The control the keyboard is on.
    cursor: Option<Control>,
    _follow: Option<Task<()>>,
}

/// What the keyboard moves between in the popover.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Control {
    Copy(Uuid),
    Stop(Uuid),
    Settings,
}

/// The popover's controls, in the order it draws them.
fn controls(dialog: &ShareDialog, cx: &App) -> Vec<Control> {
    let copy = |share| link(share, cx).map(|_| Control::Copy(share));
    if let [only] = dialog.active.as_slice() {
        return copy(only.share)
            .into_iter()
            .chain([Control::Settings, Control::Stop(only.share)])
            .collect();
    }
    dialog
        .active
        .iter()
        .flat_map(|entry| {
            copy(entry.share)
                .into_iter()
                .chain([Control::Stop(entry.share)])
        })
        .chain([Control::Settings])
        .collect()
}

impl Live {
    pub(super) fn listed(&mut self) {
        self.listed = true;
        self.failed = None;
    }

    pub(super) fn answered(&mut self, answer: &Result<Response, control::Error>) {
        self.asking = false;
        match answer {
            Ok(_) => self.listed(),
            Err(error) => self.failed = Some(error.to_string()),
        }
    }
}

impl ShareDialog {
    fn drop_expired(&mut self) {
        let now = crate::remote::now_ms();
        self.active.retain(|entry| entry.expires_ms > now);
        let active = &self.active;
        self.active_owners
            .retain(|share, _| active.iter().any(|entry| entry.share == *share));
    }
}

impl SheprdWindow {
    /// Moves between the popover's controls and presses them. Returns whether
    /// the key was one of these.
    pub(super) fn live_share_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(dialog) = self.menu.remote_share.as_mut() else {
            return false;
        };
        let controls = controls(dialog, cx);
        let at = dialog
            .live
            .cursor
            .and_then(|cursor| controls.iter().position(|control| *control == cursor));
        let last = controls.len().saturating_sub(1);
        let plain = event.keystroke.modifiers == Modifiers::default();
        let next = match event.keystroke.key.as_str() {
            "tab" | "down" | "right" if plain => at.map_or(0, |at| (at + 1) % controls.len()),
            "tab" if event.keystroke.modifiers == Modifiers::shift() => {
                at.and_then(|at| at.checked_sub(1)).unwrap_or(last)
            }
            "up" | "left" if plain => at.and_then(|at| at.checked_sub(1)).unwrap_or(last),
            "enter" | "space" if plain => {
                if let Some(at) = at.filter(|_| !event.is_held) {
                    match controls[at] {
                        Control::Copy(share) => self.copy_live_share(share, cx),
                        Control::Stop(share) => self.stop_share(share, cx),
                        Control::Settings => self.open_live_share_settings(cx),
                    }
                }
                return true;
            }
            _ => return false,
        };
        dialog.live.cursor = controls.get(next).copied();
        cx.notify();
        true
    }

    /// Rings `control` while the keyboard is on it.
    fn live_ring(
        &self,
        dialog: &ShareDialog,
        control: Control,
        button: Stateful<Div>,
    ) -> Stateful<Div> {
        let ring = rgb(self.theme.primary());
        button.when(dialog.live.cursor == Some(control), |button| {
            button.shadow(vec![BoxShadow {
                color: ring.into(),
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(2.),
                inset: true,
            }])
        })
    }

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
                    if open && let Some(dialog) = view.menu.remote_share.as_mut() {
                        // Another computer is not asked again, and the time
                        // left passes either way.
                        dialog.drop_expired();
                        cx.notify();
                    }
                    let idle = view
                        .menu
                        .remote_share
                        .as_ref()
                        // A slow answer is waited for: asking again would drop
                        // it, and any error it brings, every time.
                        .is_some_and(|dialog| {
                            dialog.busy == BusyState::Idle && !dialog.live.asking
                        });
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
                        self.live_ring(
                            dialog,
                            Control::Settings,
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
                            ),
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
                    self.live_ring(
                        dialog,
                        Control::Copy(share),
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
                        ),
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
        self.live_ring(
            dialog,
            Control::Stop(share),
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
            ),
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
