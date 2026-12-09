//! Settings > Virtual machines: Custom QEMU ISO attachment and profile actions.
// i18n: migrated
use crate::{
    i18n::{Localize as _, fl},
    machine::{self, Listing, Name},
    settings_window::{SettingsWindow, ui},
};
use gpui::{prelude::*, *};

impl SettingsWindow {
    /// Renders Custom QEMU-specific rows (installer ISO attach/eject and
    /// `qemu.json` folder/editor actions) inside a machine's Settings card.
    pub(super) fn render_custom_controls(&self, listing: &Listing, cx: &Context<Self>) -> Vec<Div> {
        let name = &listing.name;
        let id = |what: &str| format!("machine-{name}-{what}");

        let iso_description = match &listing.custom_iso {
            Some(path) => {
                let file = path
                    .file_name()
                    .and_then(|segment| segment.to_str())
                    .unwrap_or_else(|| path.to_str().unwrap_or_default());
                fl!("settings-machines-custom-iso-attached", file = file)
            }
            None if listing.disk_bytes < machine::EMPTY_DISK_BYTES => {
                fl!("settings-machines-custom-iso-empty-disk")
            }
            None => fl!("settings-machines-custom-iso-none"),
        };

        let attach_target = name.clone();
        let eject_target = name.clone();
        let iso_controls = div()
            .flex()
            .flex_row()
            .gap(px(6.))
            .child(
                ui::button(
                    &self.theme,
                    id("attach-iso"),
                    fl!("settings-machines-custom-iso-attach"),
                    true,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.choose_custom_iso(&attach_target, cx);
                })),
            )
            .when(listing.custom_iso.is_some(), |row| {
                row.child(
                    ui::button(
                        &self.theme,
                        id("eject-iso"),
                        fl!("settings-machines-custom-iso-eject"),
                        true,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.eject_custom_iso(&eject_target, cx);
                    })),
                )
            });

        let iso_row = ui::row(
            &self.theme,
            id("iso-row"),
            fl!("settings-machines-custom-iso"),
        )
        .description(iso_description)
        .control(iso_controls)
        .into_div();

        let folder_target = name.clone();
        let edit_target = name.clone();
        let config_controls = div()
            .flex()
            .flex_row()
            .gap(px(6.))
            .child(
                ui::button(
                    &self.theme,
                    id("open-folder"),
                    fl!("settings-machines-custom-open-folder"),
                    true,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open_custom_config(&folder_target, false, cx);
                })),
            )
            .child(
                ui::button(
                    &self.theme,
                    id("edit-config"),
                    fl!("settings-machines-custom-edit-config"),
                    true,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open_custom_config(&edit_target, true, cx);
                })),
            );

        let config_row = ui::row(
            &self.theme,
            id("config-row"),
            fl!("settings-machines-custom-config"),
        )
        .description(fl!("settings-machines-custom-config-description"))
        .control(config_controls)
        .into_div();

        vec![iso_row, config_row]
    }

    fn choose_custom_iso(&mut self, name: &Name, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(fl!("settings-machines-custom-iso-choose").into()),
        });
        let name = name.clone();
        cx.spawn(async move |this, cx| {
            let path = match chosen.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Err(error)) => {
                    tracing::warn!(%error, "Could not open the ISO chooser");
                    None
                }
                Ok(Ok(None)) | Err(_) => None,
            };
            let Some(iso_path) = path else {
                return;
            };
            let attached = cx
                .background_executor()
                .spawn(async move { machine::attach_custom_iso(&name, &iso_path) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.machines.failure = attached.err().map(|error| error.localize());
                this.open_machines(cx);
            });
        })
        .detach();
    }

    fn eject_custom_iso(&mut self, name: &Name, cx: &mut Context<Self>) {
        let name = name.clone();
        let ejected = cx
            .background_executor()
            .spawn(async move { machine::eject_custom_iso(&name) });
        cx.spawn(async move |this, cx| {
            let ejected = ejected.await;
            let _ = this.update(cx, |this, cx| {
                this.machines.failure = ejected.err().map(|error| error.localize());
                this.open_machines(cx);
            });
        })
        .detach();
    }

    fn open_custom_config(&mut self, name: &Name, edit: bool, cx: &mut Context<Self>) {
        let name = name.clone();
        let resolved = cx
            .background_executor()
            .spawn(async move { machine::custom_config_path(&name) });
        cx.spawn(async move |this, cx| {
            let resolved = resolved.await;
            let _ = this.update(cx, |this, cx| match resolved {
                Ok(path) => {
                    this.machines.failure = None;
                    if edit {
                        cx.open_with_system(&path);
                    } else {
                        cx.reveal_path(&path);
                    }
                    cx.notify();
                }
                Err(error) => {
                    this.machines.failure = Some(error.localize());
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
