//! The live preview's status bar: every item the Status bar page can show or
//! hide, in the real bar's order, drawn small with sample readings, so each
//! switch and Detailed/Compact choice shows in the preview as it is made.
// i18n: migrated
use super::super::SettingsWindow;
use crate::{
    config::{
        mix,
        status_bar::{Button, Detail},
    },
    direction::Logical,
    i18n::fl,
};
use gpui::{prelude::*, *};

const ICON: f32 = 10.;

impl SettingsWindow {
    /// The preview's status bar, or `None` while `[status_bar] show` is off.
    pub(super) fn render_preview_status_bar(&self) -> Option<Div> {
        let theme = &self.theme;
        let config = &self.config;
        let items = config.status_bar;
        if !items.show {
            return None;
        }
        // Like the real bar, usage and tags lead and the rest sits at the end.
        // A full bar wraps here rather than shelving items, so none of the
        // page's switches lacks a visible effect.
        let group = || {
            div()
                .min_w_0()
                .row()
                .flex_wrap()
                .items_center()
                .gap_x(px(8.))
        };
        let lead = group()
            .when(config.usage.show, |row| {
                row.child(self.preview_reading(
                    "preview-status-usage",
                    fl!("settings-preview-usage"),
                    items.usage,
                    62,
                ))
            })
            .when(items.device_tags, |row| {
                row.child(
                    self.preview_item("preview-status-device-tags")
                        .child(self.preview_icon("icons/phone.svg", theme.ink(theme.palette[2])))
                        .child(fl!("device-tags-synced", count = 2)),
                )
            });
        let trail = group()
            .when(config.show_system_load, |row| {
                row.child(self.preview_reading(
                    "preview-status-system-load",
                    fl!("settings-preview-cpu"),
                    items.system_load,
                    18,
                ))
            })
            .when(config.show_gpu_load, |row| {
                row.child(self.preview_reading(
                    "preview-status-gpu",
                    fl!("settings-preview-gpu"),
                    items.gpu_detail,
                    7,
                ))
            })
            .when(config.show_disk_space, |row| {
                row.child(self.preview_reading(
                    "preview-status-disk",
                    fl!("settings-preview-disk"),
                    items.disk_detail,
                    61,
                ))
            })
            .when(config.show_network_quality, |row| {
                row.child(
                    self.preview_item("preview-status-network")
                        .child(fl!("settings-preview-network")),
                )
            })
            .when(items.hosts, |row| {
                let dot = |color: u32| div().size(px(5.)).rounded_full().bg(rgb(color));
                row.child(
                    self.preview_item("preview-status-hosts")
                        .gap(px(2.))
                        .child(dot(theme.ink(theme.palette[2])))
                        .child(dot(theme.ink(theme.palette[2])))
                        .child(dot(theme.muted)),
                )
            })
            .when(items.keep_awake, |row| {
                row.child(
                    self.preview_item("preview-status-keep-awake")
                        .child(self.preview_icon("icons/coffee.svg", theme.subtext())),
                )
            })
            .children(self.preview_button(
                "preview-status-theme",
                "icons/theme.svg",
                fl!("status-bar-theme"),
                items.theme,
            ))
            .children(self.preview_button(
                "preview-status-shortcuts",
                "icons/keyboard.svg",
                fl!("status-bar-shortcuts"),
                items.shortcuts,
            ))
            .when(items.report_issue.shown(), |row| {
                let ring = div()
                    .size(px(8.))
                    .flex_none()
                    .rounded_full()
                    .border_1()
                    .border_color(rgb(theme.subtext()));
                row.child(
                    self.preview_item("preview-status-report-issue")
                        .child(ring)
                        .when(items.report_issue == Button::Label, |item| {
                            item.child(fl!("status-bar-report-issue"))
                        }),
                )
            });
        Some(
            div()
                .debug_selector(|| "preview-status-bar".into())
                .min_h(px(20.))
                .flex_none()
                .row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_x(px(8.))
                .py(px(2.))
                .px(px(8.))
                .bg(rgb(mix(theme.surface, theme.background, 40)))
                .border_t_1()
                .border_color(rgb(theme.active))
                .text_size(px(9.5))
                .whitespace_nowrap()
                .text_color(rgb(theme.subtext()))
                .child(lead)
                .child(trail),
        )
    }

    fn preview_item(&self, id: &'static str) -> Div {
        div()
            .debug_selector(move || id.into())
            .flex_none()
            .row()
            .items_center()
            .gap(px(3.))
    }

    fn preview_icon(&self, path: &'static str, color: u32) -> Svg {
        svg()
            .path(path)
            .size(px(ICON))
            .flex_none()
            .text_color(rgb(color))
    }

    /// A sampled reading: its name and share, with a meter when Detailed.
    fn preview_reading(&self, id: &'static str, name: String, detail: Detail, percent: u8) -> Div {
        let theme = &self.theme;
        self.preview_item(id)
            .child(name)
            .when(detail == Detail::Detailed, |item| {
                item.child(
                    div()
                        .w(px(22.))
                        .h(px(4.))
                        .rounded(px(2.))
                        .bg(rgb(theme.active))
                        .child(
                            div()
                                .w(px(22. * f32::from(percent) / 100.))
                                .h_full()
                                .rounded(px(2.))
                                .bg(rgb(theme.ink(theme.palette[4]))),
                        ),
                )
            })
            .child(format!("{percent}%"))
    }

    /// A button: its icon, and its name while it is labelled.
    fn preview_button(
        &self,
        id: &'static str,
        icon: &'static str,
        name: String,
        style: Button,
    ) -> Option<Div> {
        style.shown().then(|| {
            self.preview_item(id)
                .child(self.preview_icon(icon, self.theme.subtext()))
                .when(style == Button::Label, |item| item.child(name))
        })
    }
}

#[cfg(test)]
mod tests;
