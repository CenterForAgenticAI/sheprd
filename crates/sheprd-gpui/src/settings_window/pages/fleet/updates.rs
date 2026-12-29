//! Updating Sheprd across the fleet from Settings > Fleet: a banner card
//! whenever fleet computers have updates waiting, are updating, or failed;
//! otherwise a row offering to check and update every reachable fleet
//! computer and this computer in one confirmation.
// i18n: migrated

use super::{banner, *};
use crate::remote_update::{Batch, FleetHostStatus, FleetHostUpdateState, FleetUpdateSummary};
use std::collections::HashMap;

impl SettingsWindow {
    fn fleet_update_summary(&self, view: &View, cx: &App) -> Option<FleetUpdateSummary> {
        let source = self.source.upgrade()?;
        Some(source.read(cx).fleet_update_summary(view, cx))
    }

    pub(super) fn fleet_host_statuses(
        &self,
        view: &View,
        cx: &App,
    ) -> HashMap<String, FleetHostStatus> {
        let Some(source) = self.source.upgrade() else {
            return HashMap::new();
        };
        source.read(cx).fleet_host_statuses(view, cx)
    }

    fn start_fleet_update(&mut self, batch: Batch, cx: &mut Context<Self>) {
        self.fleet.updating_all = false;
        if let Some(source) = self.source.upgrade() {
            source.update(cx, |win, cx| {
                win.start_batch_remote_update(batch, cx);
                win.show_host_updates(cx);
            });
        }
        cx.notify();
    }

    /// The fleet-wide update card or row shown on Settings > Fleet for a
    /// member. Renders a tinted banner when updates are available, running,
    /// or failed; otherwise a standard card with inline confirmation so the
    /// user can proactively update every Sheprd in the fleet at any time.
    pub(super) fn fleet_updates(&self, view: &View, cx: &mut Context<Self>) -> Option<Div> {
        let summary = self.fleet_update_summary(view, cx)?;
        let theme = &self.theme;
        let hosts = ui::button(theme, "fleet-update-hosts", fl!("update-panel-hosts"), true)
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(source) = this.source.upgrade() {
                    source.update(cx, |win, cx| win.show_host_updates(cx));
                }
            }));
        let offered = summary.offered();
        if offered > 0 || summary.updating > 0 || summary.failed > 0 {
            let batch = summary.batch;
            let count = batch.items.len();
            let title = fleet_update_card_title(offered, summary.failed, summary.updating);
            let description = if count == 0 {
                fl!("settings-fleet-update-running-description")
            } else {
                let names = item_names(&batch);
                fl!("settings-fleet-update-card-description", machines = names)
            };
            let actions = if count > 0 {
                let button = banner::primary(
                    theme,
                    "fleet-update-card-run",
                    fl!("settings-fleet-update-confirm", count = count),
                    true,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.start_fleet_update(batch.clone(), cx);
                }));
                vec![hosts, button]
            } else {
                vec![
                    hosts,
                    banner::primary(
                        theme,
                        "fleet-update-card-working",
                        fl!("settings-fleet-update-working"),
                        false,
                    ),
                ]
            };
            return Some(banner::card(
                theme,
                "fleet-update-card".into(),
                title,
                description,
                actions,
            ));
        }

        let batch = summary.batch;
        let count = batch.items.len();
        let can_update = count > 0;
        let asking = self.fleet.updating_all && can_update;
        let mut row = ui::row(
            theme,
            "fleet-update-row",
            fl!("settings-fleet-update-row-title"),
        )
        .description(if asking {
            fl!(
                "settings-fleet-update-row-ask",
                machines = item_names(&batch)
            )
        } else if can_update {
            fl!("settings-fleet-update-row-description", count = count)
        } else {
            fl!("settings-fleet-update-row-none")
        })
        .last();
        if asking {
            row = row
                .control(self.fleet_cancel("fleet-update-cancel".into(), cx))
                .control(
                    ui::button(
                        theme,
                        "fleet-update-confirm",
                        fl!("settings-fleet-update-confirm", count = count),
                        true,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.start_fleet_update(batch.clone(), cx);
                    })),
                );
        } else {
            row = row.control(hosts).control(
                ui::button(
                    theme,
                    "fleet-update-all",
                    fl!("settings-fleet-update-button"),
                    can_update,
                )
                .when(can_update, |button| {
                    button.on_click(cx.listener(|this, _, _, cx| {
                        this.fleet.updating_all = true;
                        cx.notify();
                    }))
                }),
            );
        }
        Some(ui::card(theme).mt(px(8.)).child(row))
    }
}

pub(in crate::settings_window) fn fleet_host_version_note(
    status: &FleetHostStatus,
) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(current) = status.current.as_deref() {
        parts.push(fl!(
            "settings-fleet-host-version",
            version = crate::notifications::safe_text(current, 40)
        ));
    }
    let state = match status.state {
        FleetHostUpdateState::UpdateAvailable => Some(match status.latest.as_deref() {
            Some(latest) => fl!(
                "settings-fleet-host-update-to",
                latest = crate::notifications::safe_text(latest, 40)
            ),
            None => fl!("settings-fleet-host-update-available"),
        }),
        FleetHostUpdateState::Updating => Some(fl!("settings-fleet-host-updating")),
        FleetHostUpdateState::UpToDate => Some(fl!("settings-fleet-host-up-to-date")),
        FleetHostUpdateState::Failed => Some(fl!("settings-fleet-host-update-failed")),
        FleetHostUpdateState::Unknown => None,
    };
    if let Some(state) = state {
        parts.push(state);
    }
    (!parts.is_empty()).then(|| parts.join(" \u{b7} "))
}

pub(in crate::settings_window) fn fleet_update_card_title(
    offered: usize,
    failed: usize,
    updating: usize,
) -> String {
    if offered > 0 {
        fl!("settings-fleet-update-card-title", count = offered)
    } else if failed > 0 {
        fl!("settings-fleet-update-failed-title", count = failed)
    } else {
        fl!("settings-fleet-update-running-title", count = updating)
    }
}

fn item_names(batch: &Batch) -> String {
    batch
        .items
        .iter()
        .map(|item| {
            let label = crate::notifications::safe_text(&item.label, 80);
            match (item.offered, &item.latest) {
                (true, Some(latest)) => format!("{label} ({latest})"),
                _ => label,
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}
