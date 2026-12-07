//! Reusable UI widgets for Settings > Remote control > Deploy Server.
// i18n: migrated

use crate::{
    config::{Theme, corners},
    direction::Logical,
    i18n::fl,
};
use gpui::{prelude::*, *};
use sheprd_remote::server_deploy::{
    ArchFilter, BootstrapStepState, DeployStep, ServerPreset, ServerProvider,
};

pub(super) fn preset_chip(
    theme: &Theme,
    provider: ServerProvider,
    arch: ArchFilter,
    preset: ServerPreset,
    selected: bool,
    enabled: bool,
) -> Stateful<Div> {
    let border = if selected {
        theme.primary()
    } else {
        theme.active
    };
    let mut el = div()
        .id(SharedString::from(format!(
            "server-deploy-preset-{}-{}",
            provider.id(),
            preset.slug_for(provider, arch)
        )))
        .role(Role::Button)
        .px(px(10.))
        .py(px(7.))
        .rounded(px(corners::CONTROL))
        .border_1()
        .border_color(rgb(border))
        .bg(rgb(if selected {
            theme.active
        } else {
            theme.background
        }))
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(preset.title()),
        )
        .child(
            div()
                .text_size(px(10.))
                .text_color(rgb(theme.subtext()))
                .child(preset.summary_for(provider, arch)),
        );
    if enabled {
        el = el.cursor_pointer().hover(|s| s.opacity(0.88));
    } else {
        el = el.opacity(0.5);
    }
    el
}

pub(super) fn size_row(
    theme: &Theme,
    label: String,
    tier: &str,
    selected: bool,
    enabled: bool,
) -> Stateful<Div> {
    let mut el = div()
        .id(SharedString::from(format!("server-deploy-size-{label}")))
        .role(Role::Button)
        .px(px(10.))
        .py(px(6.))
        .rounded(px(corners::CONTROL))
        .border_1()
        .border_color(rgb(if selected {
            theme.primary()
        } else {
            theme.active
        }))
        .bg(rgb(if selected {
            theme.active
        } else {
            theme.background
        }))
        .row()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .child(div().text_size(px(11.)).child(label))
        .child(
            div()
                .text_size(px(10.))
                .text_color(rgb(theme.subtext()))
                .child(tier.to_owned()),
        );
    if enabled {
        el = el.cursor_pointer().hover(|s| s.opacity(0.88));
    }
    el
}

pub(super) fn pill(
    theme: &Theme,
    id: String,
    label: String,
    active: bool,
    enabled: bool,
) -> Stateful<Div> {
    let mut el = div()
        .id(SharedString::from(id))
        .role(Role::Button)
        .px(px(9.))
        .py(px(4.))
        .rounded(px(corners::CONTROL))
        .border_1()
        .border_color(rgb(if active {
            theme.primary()
        } else {
            theme.active
        }))
        .bg(rgb(if active {
            theme.active
        } else {
            theme.background
        }))
        .text_size(px(11.))
        .child(label);
    if enabled {
        el = el.cursor_pointer().hover(|s| s.opacity(0.88));
    } else {
        el = el.opacity(0.5);
    }
    el
}

pub(super) fn primary_button(
    theme: &Theme,
    id: &'static str,
    label: String,
    enabled: bool,
) -> Stateful<Div> {
    let fill = theme.primary();
    let ink = theme.text_on(fill);
    let mut el = div()
        .id(id)
        .debug_selector(move || id.into())
        .role(Role::Button)
        .px(px(14.))
        .py(px(7.))
        .rounded(px(corners::CONTROL))
        .border_1()
        .border_color(rgb(fill))
        .bg(rgb(fill))
        .text_color(rgb(ink))
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(label);
    if enabled {
        el = el.cursor_pointer().hover(|s| s.opacity(0.85));
    } else {
        el = el.opacity(0.5);
    }
    el
}

pub(super) fn progress_card(theme: &Theme, step: &DeployStep, elapsed_secs: u64) -> Div {
    let status = step.bootstrap_status();
    let label = status
        .map(|s| s.message.trim())
        .filter(|m| !m.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| match step {
            DeployStep::CreatingServer { provider } => fl!(
                "server-deploy-step-creating",
                provider = provider.display_name(),
                noun = provider.instance_noun()
            ),
            DeployStep::WaitingForIp { server } => {
                fl!("server-deploy-step-waiting-ip", name = server.name.as_str())
            }
            DeployStep::BootingAndInstalling { ip, .. } => {
                fl!("server-deploy-step-booting", ip = ip.as_str())
            }
            DeployStep::WaitingForServer { .. } => fl!("server-deploy-step-waiting-server"),
            DeployStep::Finishing => fl!("server-deploy-step-finishing"),
        });
    let pct = (step.progress() * 100.0).clamp(5.0, 100.0);
    let mut card = div()
        .mt(px(10.))
        .p(px(12.))
        .rounded(px(corners::PANEL))
        .border_1()
        .border_color(rgb(theme.active))
        .bg(rgb(theme.surface))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(label),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(theme.subtext()))
                        .child(fl!("server-deploy-elapsed", seconds = elapsed_secs)),
                ),
        )
        .child(
            div()
                .w_full()
                .h(px(4.))
                .rounded(px(2.))
                .bg(rgb(theme.active))
                .child(
                    div()
                        .h_full()
                        .w(relative(pct / 100.0))
                        .rounded(px(2.))
                        .bg(rgb(theme.primary())),
                ),
        );

    if let Some(status) = status
        && !status.steps.is_empty()
    {
        let mut list = div().flex().flex_col().gap(px(4.)).pt(px(2.));
        for item in &status.steps {
            let (glyph, glyph_color, text_color) = match item.state {
                BootstrapStepState::Done => ("✓", theme.ink(theme.palette[2]), theme.subtext()),
                BootstrapStepState::Running => ("●", theme.primary(), theme.foreground),
                BootstrapStepState::Failed => (
                    "✕",
                    theme.ink(theme.palette[1]),
                    theme.ink(theme.palette[1]),
                ),
                BootstrapStepState::Pending | BootstrapStepState::Unknown => {
                    ("○", theme.subtext(), theme.subtext())
                }
            };
            list = list.child(
                div()
                    .row()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(11.))
                    .child(div().w(px(12.)).text_color(rgb(glyph_color)).child(glyph))
                    .child(div().text_color(rgb(text_color)).child(item.label.clone())),
            );
        }
        card = card.child(list);
    }

    card
}
