//! Restarting remote control daemons and relay agents on Fleet machines from
//! Settings > Fleet, and restarting this computer's daemon when Fleet finds
//! it down.
// i18n: migrated

use super::{SettingsWindow, ui};
use crate::{
    fleet::{Fleet, Machine, Standing, restart as fleet_restart},
    i18n::fl,
    remote::{Health, Supervisor},
};
use gpui::{prelude::*, *};

impl SettingsWindow {
    /// A direct Restart button beside "Open Remote control" when this
    /// computer's remote control is enabled but not answering.
    pub(super) fn fleet_local_restart_button(
        &self,
        health: &Health,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !matches!(health, Health::NotRunning(_)) {
            return None;
        }
        let enabled = !Supervisor::busy(cx);
        Some(
            ui::button(
                &self.theme,
                "fleet-restart-remote",
                fl!("settings-fleet-needs-remote-restart"),
                enabled,
            )
            .when(enabled, |button| {
                button.on_click(cx.listener(|_, _, _, cx| {
                    Supervisor::restart(cx);
                }))
            }),
        )
    }

    /// Per-machine Restart button in Settings > Fleet > Connected machines.
    pub(super) fn fleet_machine_restart_button(
        &self,
        index: usize,
        id: &str,
        machine: &Machine,
        standing: Standing,
        acting: bool,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let service = fleet_restart::service_for(standing)?;
        let id = id.to_owned();
        let machine_clone = machine.clone();
        let label = crate::notifications::safe_text(&machine.label, 80);
        Some(
            ui::button(
                &self.theme,
                format!("fleet-machine-{index}-restart"),
                fl!("settings-fleet-restart-daemon"),
                !acting,
            )
            .aria_label(fl!("settings-fleet-restart-daemon-label", machine = label))
            .when(!acting, |button| {
                button.on_click(cx.listener(move |this, _, _, cx| {
                    this.restart_fleet_machines(
                        vec![(id.clone(), machine_clone.clone(), service)],
                        cx,
                    );
                }))
            }),
        )
    }

    /// Footer row to restart every reachable fleet machine's daemon when two
    /// or more connected machines have a restartable service.
    pub(super) fn fleet_restart_all_row(
        &self,
        machines: &std::collections::BTreeMap<String, Machine>,
        cx: &mut Context<Self>,
    ) -> Option<ui::Row> {
        let targets: Vec<(String, Machine, fleet_restart::Service)> = machines
            .iter()
            .filter_map(|(id, machine)| {
                let service = fleet_restart::service_for(Fleet::standing(cx, id))?;
                Some((id.clone(), machine.clone(), service))
            })
            .collect();
        if targets.len() < 2 {
            return None;
        }
        let idle = targets.iter().any(|(id, _, _)| !Fleet::acting(cx, id));
        Some(
            ui::row(
                &self.theme,
                "fleet-restart-all-row",
                fl!("settings-fleet-restart-all"),
            )
            .description(fl!("settings-fleet-restart-all-description"))
            .control(
                ui::button(
                    &self.theme,
                    "fleet-restart-all",
                    fl!("settings-fleet-restart-all-button"),
                    idle,
                )
                .when(idle, |button| {
                    button.on_click(cx.listener(move |this, _, _, cx| {
                        this.restart_fleet_machines(targets.clone(), cx);
                    }))
                }),
            ),
        )
    }

    fn restart_fleet_machines(
        &mut self,
        targets: Vec<(String, Machine, fleet_restart::Service)>,
        cx: &mut Context<Self>,
    ) {
        self.fleet.error = None;
        let view = cx.entity().downgrade();
        let done = move |failure: Option<String>, cx: &mut App| {
            let _ = view.update(cx, |view, cx| {
                view.fleet.error = failure;
                cx.notify();
            });
        };
        #[cfg(test)]
        if let Some(runner) = self.fleet.restart_io {
            fleet_restart::restart_all_with(cx, targets, runner, done);
            cx.notify();
            return;
        }
        fleet_restart::restart_all(cx, targets, done);
        cx.notify();
    }
}
