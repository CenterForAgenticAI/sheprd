//! The live preview's status bar: every item the Status bar page can show or
//! hide, in the real bar's order, so each switch and Detailed/Compact choice
//! shows in the preview as it is made. The readings are samples drawn by the
//! real bar's own helpers, so the two cannot drift apart.
// i18n: migrated
use super::super::SettingsWindow;
use crate::{
    config::{mix, status_bar::Button},
    direction::Logical,
    i18n::fl,
    network_quality,
    system_load::{self, Disk, Gpu, Memory, Reading, Sample},
    usage::{
        self, Provider,
        model::{Kind, Report, Window},
    },
};
use gpui::{prelude::*, *};
use std::time::{Duration, SystemTime};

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
        let load = sample_load();
        let provider = config
            .usage
            .show
            .then(|| usage::registry::find("claude"))
            .flatten();
        let lead = group()
            .when_some(provider, |row, provider| {
                let now = SystemTime::now();
                let (meter, shares) =
                    usage::bar_figures(&sample_report(provider, now), items.usage, theme, now);
                row.child(
                    self.preview_item("preview-status-usage")
                        .gap(px(6.))
                        .child(self.preview_icon(usage::icon_path(provider), theme.foreground))
                        .children(meter)
                        .child(shares),
                )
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
                row.child(
                    self.preview_item("preview-status-system-load")
                        .child(system_load::line(&load, theme, None, items.system_load)),
                )
            })
            .when(config.show_gpu_load, |row| {
                row.child(
                    self.preview_item("preview-status-gpu")
                        .children(system_load::gpu_line(&load, theme, None, items.gpu_detail)),
                )
            })
            .when(config.show_disk_space, |row| {
                row.child(self.preview_item("preview-status-disk").children(
                    system_load::disk_line(&load, theme, None, items.disk_detail),
                ))
            })
            .when(config.show_network_quality, |row| {
                row.child(self.preview_item("preview-status-network").child(
                    network_quality::figures(Some(Duration::from_millis(31)), Some(0.), theme),
                ))
            })
            .when(items.hosts, |row| {
                let online = crate::menu::online(theme);
                let offline = theme.ink(theme.palette[1]);
                let dots = [online, online, offline]
                    .map(|color| div().size(px(5.)).rounded_full().bg(rgb(color)));
                row.child(
                    self.preview_item("preview-status-hosts")
                        .gap(px(5.))
                        .child(div().row().gap(px(2.)).children(dots))
                        .child("2/3"),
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
                    .row()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .border_1()
                    .border_color(rgb(theme.subtext()))
                    .child(div().size(px(2.)).rounded_full().bg(rgb(theme.subtext())));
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

/// A host with every reading the bar can show, below each warning.
fn sample_load() -> Reading {
    const GIB: u64 = 1 << 30;
    const CPU: [f32; 8] = [12., 24., 9., 31., 46., 22., 35., 18.];
    Reading::sampled(CPU.map(|cpu| Sample {
        cpu: Some(cpu),
        memory: Some(Memory {
            used: 14 * GIB,
            total: 32 * GIB,
        }),
        disk: Some(Disk {
            available: 390 * GIB,
            total: 1000 * GIB,
        }),
        gpu: Some(Gpu {
            busy: Some(cpu / 2.),
            memory: Some(Memory {
                used: 5 * GIB,
                total: 24 * GIB,
            }),
            count: 1,
        }),
        ..Sample::default()
    }))
}

/// A session and a weekly window, the two a detailed segment names.
fn sample_report(provider: Provider, now: SystemTime) -> Report {
    const HOUR: u64 = 3600;
    let window = |kind, used, hours| {
        let resets = now + Duration::from_secs(hours * HOUR);
        Window::new(kind, used, Some(resets), None)
    };
    Report {
        provider,
        account: Default::default(),
        windows: vec![window(Kind::Session, 42., 2), window(Kind::Weekly, 61., 75)],
        balances: Vec::new(),
        sections: Vec::new(),
        detail: None,
    }
}

#[cfg(test)]
mod tests;
