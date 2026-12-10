//! Sharing mode (Live vs Static snapshot) and relay static-lifetime discovery
//! for the Share this session dialog.
// i18n: migrated

use super::{ShareBackend, ShareDialog, expiry, render::segment};
use crate::{SheprdWindow, config::Theme, i18n::fl, remote::supervisor::Health};
use gpui::{prelude::*, *};
use sheprd_remote_control::control::{
    Request, Response,
    sharing::{ShareCard, ShareMode, relay_static_max as status_static_max},
};
use std::collections::BTreeMap;

/// Default static snapshot cap shown while probing a relay whose limit is not
/// yet cached (matches the public relay default of 1 hour).
const PROBING_STATIC_MAX: u64 = 60 * 60;

/// Seeds cached relay static snapshot limits from daemon health. Only inserts
/// relays that already reported a limit so standby/unprobed relays still trigger
/// an on-demand `/v1/info` probe.
pub(super) fn seed_static_max(health: &Health) -> BTreeMap<String, Option<u32>> {
    let Health::Running(status) = health else {
        return BTreeMap::new();
    };
    status_static_max(status)
        .into_iter()
        .map(|(relay, max)| (relay, Some(max)))
        .collect()
}

/// Converts a delegated remote host's probe map into dialog cache entries,
/// marking listed relays absent from the map as unsupported (`None`) so the UI
/// does not wait on a local probe for a remote host.
pub(super) fn delegated_static_max(
    relays: &[String],
    advertised: BTreeMap<String, u32>,
) -> BTreeMap<String, Option<u32>> {
    relays
        .iter()
        .map(|relay| {
            let max = advertised.get(relay).copied().filter(|&secs| secs > 0);
            (relay.clone(), max)
        })
        .collect()
}

impl ShareDialog {
    /// Advertised static snapshot maximum duration (seconds) for the currently
    /// selected relay: `Some(Some(secs))` when supported, `Some(None)` when
    /// probed and unsupported, `None` when not probed yet.
    pub(super) fn selected_relay_static_max(&self) -> Option<Option<u32>> {
        let relay = self.selected_relay()?;
        self.relay_static_max.get(relay).copied()
    }

    /// Longest lifetime (seconds) the UI permits for the current mode and relay.
    pub(super) fn max_lifetime_secs(&self) -> u64 {
        match self.mode {
            ShareMode::Live => expiry::MAX_LIVE,
            ShareMode::Static => self
                .selected_relay_static_max()
                .flatten()
                .map(u64::from)
                .filter(|&secs| secs > 0)
                .unwrap_or(PROBING_STATIC_MAX),
        }
    }

    /// Whether the current mode can create a share on the selected relay.
    pub(super) fn mode_ready(&self) -> bool {
        match self.mode {
            ShareMode::Live => true,
            ShareMode::Static => self
                .selected_relay_static_max()
                .flatten()
                .is_some_and(|secs| secs > 0),
        }
    }

    /// Clamps `lifetime_secs` to the current mode and relay bounds.
    pub(super) fn clamp_lifetime(&mut self) -> bool {
        let max = self.max_lifetime_secs();
        let min = expiry::min_for(max);
        let clamped = self.lifetime_secs.clamp(min, max);
        if clamped != self.lifetime_secs {
            self.lifetime_secs = clamped;
            true
        } else {
            false
        }
    }
}

impl SheprdWindow {
    pub(super) fn set_share_mode(&mut self, mode: ShareMode, cx: &mut Context<Self>) {
        let Some(dialog) = self.menu.remote_share.as_mut() else {
            return;
        };
        if dialog.mode == mode {
            return;
        }
        dialog.mode = mode;
        dialog.error = None;
        dialog.clamp_lifetime();
        self.probe_selected_relay_static_max(cx);
        self.refresh_share_preview(cx);
        cx.notify();
    }

    /// Probes `/v1/info` on the selected relay (via the local daemon) when its
    /// static snapshot limit is not cached yet.
    pub(super) fn probe_selected_relay_static_max(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.menu.remote_share.as_mut() else {
            return;
        };
        if !matches!(
            dialog.backend,
            ShareBackend::Local | ShareBackend::Relayed { .. }
        ) {
            return;
        }
        let Some(relay) = dialog.selected_relay().map(str::to_owned) else {
            return;
        };
        if dialog.relay_static_max.contains_key(&relay) {
            return;
        }
        let Some(client) = dialog.client.clone() else {
            return;
        };
        let share_key = dialog.share_key.clone();
        let relay_req = relay.clone();
        dialog._relay_info_task = Some(cx.spawn(async move |this, cx| {
            let result = client
                .request(Request::ShareRelayInfo {
                    relay: Some(relay_req),
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                let Some(dialog) = view.menu.remote_share.as_mut() else {
                    return;
                };
                if dialog.share_key != share_key {
                    return;
                }
                match result {
                    Ok(Response::ShareRelayInfo {
                        relay: answered,
                        static_share_max_secs,
                    }) => {
                        dialog
                            .relay_static_max
                            .insert(answered, static_share_max_secs.filter(|&secs| secs > 0));
                    }
                    _ => {
                        dialog.relay_static_max.insert(relay, None);
                    }
                }
                let changed = dialog.clamp_lifetime();
                let redraw_card = changed && dialog.card != ShareCard::None;
                if redraw_card {
                    view.refresh_share_preview(cx);
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn render_share_mode_row(
        &self,
        dialog: &ShareDialog,
        theme: &Theme,
        small: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let live = dialog.mode == ShareMode::Live;
        let note = if live {
            fl!("remote-share-mode-live-note")
        } else {
            match dialog.selected_relay_static_max() {
                Some(Some(_)) => fl!("remote-share-mode-static-note"),
                Some(None) => fl!("remote-share-mode-static-unsupported"),
                None => fl!("remote-share-mode-static-probing"),
            }
        };
        let note_color = if !live && matches!(dialog.selected_relay_static_max(), Some(None)) {
            crate::menu::danger(theme)
        } else {
            rgb(theme.subtext())
        };
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(small)
                    .text_color(rgb(theme.subtext()))
                    .child(fl!("remote-share-mode-label")),
            )
            .child(
                div()
                    .flex()
                    .gap(px(4.))
                    .child(
                        segment(
                            theme,
                            "remote-share-mode-live",
                            fl!("remote-share-mode-live"),
                            live,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.set_share_mode(ShareMode::Live, cx);
                        })),
                    )
                    .child(
                        segment(
                            theme,
                            "remote-share-mode-static",
                            fl!("remote-share-mode-static"),
                            !live,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.set_share_mode(ShareMode::Static, cx);
                        })),
                    ),
            )
            .child(div().text_size(small).text_color(note_color).child(note))
    }
}
