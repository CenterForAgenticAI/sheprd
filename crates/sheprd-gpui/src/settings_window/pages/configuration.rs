//! Configuration: the files behind these settings, and reload.
// i18n: migrated
use super::{SettingsWindow, ui};
use crate::{
    i18n::fl,
    remote::{Health, Supervisor},
    settings_window::controls::CoreRestart,
};
use gpui::{prelude::*, *};
use std::path::PathBuf;

/// Reveals `path` in the file manager, or opens it in the default editor.
/// Spawned on the background executor: waiting on the helper never blocks the UI.
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(in crate::settings_window) fn open_path(reveal: bool, path: PathBuf, cx: &mut App) {
    cx.background_executor()
        .spawn(async move {
            #[cfg(target_os = "macos")]
            {
                let mut command = sheprd_client::new_command("open");
                if reveal {
                    command.arg("-R");
                }
                command.arg(&path);
                if let Err(error) = command.status() {
                    tracing::warn!("Unable to open {}: {error}", path.display());
                }
            }
            #[cfg(target_os = "linux")]
            {
                let result = if reveal {
                    crate::file_manager::reveal_async(&path).await
                } else {
                    sheprd_client::new_command("xdg-open")
                        .arg(&path)
                        .status()
                        .map(|_| ())
                };
                if let Err(error) = result {
                    tracing::warn!("Unable to open {}: {error}", path.display());
                }
            }
        })
        .detach();
}

impl SettingsWindow {
    pub(in crate::settings_window) fn render_configuration(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let here = self.host.is_none();
        // A host's are edited through a copy, whose path means nothing.
        let on_host = self.host_file_note();
        let shared_path = self
            .shared
            .as_ref()
            .filter(|_| here)
            .map(|shared| shared.path.clone());
        div()
            .flex()
            .flex_col()
            .child(ui::section(
                theme,
                &fl!("settings-configuration-section-files"),
                None,
            ))
            .child(
                ui::card(theme)
                    .child(
                        self.file_row(
                            "config-local",
                            fl!("settings-config-local"),
                            ui::Source::Sheprd,
                            on_host
                                .clone()
                                .unwrap_or_else(|| self.controls.local_path.clone()),
                            self.controls.local_file.clone().filter(|_| here),
                        ),
                    )
                    .child(self.gate_shared(self.file_row(
                        "config-shared",
                        fl!("settings-config-shared"),
                        ui::Source::Herdr,
                        shared_path.as_ref().map_or_else(
                            || on_host.unwrap_or_else(|| fl!("settings-configuration-unavailable")),
                            |path| path.display().to_string(),
                        ),
                        shared_path.clone(),
                    )))
                    .child(
                        ui::row(theme, "config-reload", fl!("settings-config-reload"))
                            .description(fl!("settings-config-reload-description"))
                            .last()
                            .control(
                                ui::button(
                                    theme,
                                    "config-reload-button",
                                    fl!("settings-reload"),
                                    true,
                                )
                                .on_click(cx.listener(|this, _, _, cx| this.reload(cx))),
                            ),
                    ),
            )
            .when(here, |page| {
                page.child(ui::section(
                    theme,
                    &fl!("settings-configuration-section-daemons"),
                    None,
                ))
                .child(self.daemons_card(cx))
            })
    }

    fn daemons_card(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let health = Supervisor::health(cx);
        let remote_busy = Supervisor::busy(cx);
        let remote_enabled = self.config.remote.enabled;
        let remote_desc = match Supervisor::failure(cx) {
            Some(error) => fl!(
                "settings-remote-service-failed",
                error = crate::notifications::safe_text(&error.to_string(), 300),
            ),
            None if matches!(health, Health::Off) => {
                fl!("settings-config-daemon-remote-description")
            }
            None => super::remote_control::health_line(&health, remote_busy),
        };
        let remote_can_restart = remote_enabled && !remote_busy;
        let mut remote_row = ui::row(
            theme,
            "config-daemon-remote",
            fl!("settings-config-daemon-remote"),
        )
        .description(remote_desc)
        .control(
            ui::button(
                theme,
                "config-daemon-remote-restart",
                fl!("settings-config-daemon-restart"),
                remote_can_restart,
            )
            .when(remote_can_restart, |button| {
                button.on_click(cx.listener(|_, _, _, cx| {
                    Supervisor::restart(cx);
                }))
            }),
        );
        if cfg!(feature = "mas") {
            remote_row = remote_row.last();
            return ui::card(theme).child(remote_row);
        }
        let core_busy = matches!(self.controls.core_restart, CoreRestart::Restarting);
        let core_desc = match &self.controls.core_restart {
            CoreRestart::Idle => fl!("settings-config-daemon-core-description"),
            CoreRestart::Restarting => fl!("settings-config-daemon-core-restarting"),
            CoreRestart::Failed(error) => fl!(
                "settings-config-daemon-core-failed",
                error = crate::notifications::safe_text(error, 300),
            ),
        };
        let core_row = ui::row(
            theme,
            "config-daemon-core",
            fl!("settings-config-daemon-core"),
        )
        .description(core_desc)
        .last()
        .control(
            ui::button(
                theme,
                "config-daemon-core-restart",
                fl!("settings-config-daemon-restart"),
                !core_busy,
            )
            .when(!core_busy, |button| {
                button.on_click(cx.listener(|this, _, _, cx| {
                    this.restart_core_daemon(cx);
                }))
            }),
        );
        ui::card(theme).child(remote_row).child(core_row)
    }

    pub(in crate::settings_window) fn restart_core_daemon(&mut self, cx: &mut Context<Self>) {
        if matches!(self.controls.core_restart, CoreRestart::Restarting) {
            return;
        }
        self.controls.core_restart = CoreRestart::Restarting;
        cx.notify();
        #[cfg(test)]
        let runner = self
            .controls
            .core_restart_io
            .unwrap_or(crate::core_terminals::restart_local);
        #[cfg(not(test))]
        let runner = crate::core_terminals::restart_local;
        let task = cx.background_executor().spawn(async move { runner() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.controls.core_restart = match result {
                    Ok(()) => CoreRestart::Idle,
                    Err(error) => CoreRestart::Failed(error.to_string()),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn file_row_base(
        &self,
        id: &'static str,
        title: String,
        source: ui::Source,
        path: String,
    ) -> ui::Row {
        ui::row(&self.theme, id, title)
            .tag(source)
            .description(path)
    }

    /// A file's row with Reveal and Open buttons, which only exist where the
    /// platform has something to hand the path to.
    fn file_row(
        &self,
        id: &'static str,
        title: String,
        source: ui::Source,
        text: String,
        file: Option<PathBuf>,
    ) -> ui::Row {
        let row = self.file_row_base(id, title, source, text);
        if self.host.is_some() {
            return row;
        }
        self.file_buttons(row, id, file)
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(in crate::settings_window) fn file_buttons(
        &self,
        mut row: ui::Row,
        id: &'static str,
        file: Option<PathBuf>,
    ) -> ui::Row {
        for (suffix, label, reveal) in [
            ("reveal", fl!("settings-configuration-reveal"), true),
            ("open", fl!("settings-configuration-open"), false),
        ] {
            let enabled = file.is_some();
            let file = file.clone();
            row = row.control(
                ui::button(&self.theme, format!("{id}-{suffix}"), label, enabled).when(
                    enabled,
                    |button| {
                        button.on_click(move |_, _, cx| {
                            if let Some(file) = file.clone() {
                                open_path(reveal, file, cx);
                            }
                        })
                    },
                ),
            );
        }
        row
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    pub(in crate::settings_window) fn file_buttons(
        &self,
        row: ui::Row,
        _id: &'static str,
        _file: Option<PathBuf>,
    ) -> ui::Row {
        row
    }
}
