//! The card of finished alerts, in the window's notice stack, and the bell
//! on a row whose alert still waits.

use super::{Alert, FinishAlerts, target::What};
use crate::{
    SheprdWindow,
    direction::Logical,
    i18n::fl,
    remote::{DialogTone as Tone, dialog_button as button},
    sidebar::Listed,
    window::{NoticeCard, chrome_focus::Region},
};
use gpui::{prelude::*, *};

/// The card's height before it scrolls.
const MAX_HEIGHT: f32 = 320.;

impl SheprdWindow {
    pub(crate) fn finish_alerts_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.notice_shown(NoticeCard::FinishAlerts) {
            return None;
        }
        let alerts: Vec<Alert> = FinishAlerts::finished(cx).cloned().collect();
        if alerts.is_empty() {
            return None;
        }
        let theme = &self.theme;
        let count = alerts.len();
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .child(crate::icons::icon(
                "icons/check.svg",
                14.,
                theme.ink(theme.palette[2]),
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(fl!("finish-alerts-heading", count = count)),
            )
            .when(count > 1, |header| {
                let label = fl!("finish-alerts-dismiss-all");
                header.child(
                    button(theme, "finish-alerts-dismiss-all", label, Tone::Plain, true)
                        .map(|control| self.chrome_stop(Region::Notices, control))
                        .on_click(cx.listener(|_, _, _, cx| {
                            cx.stop_propagation();
                            FinishAlerts::clear_finished(cx);
                        })),
                )
            });
        let rows: Vec<_> = alerts
            .iter()
            .enumerate()
            .map(|(row, alert)| self.finish_alert_row(row, alert, cx))
            .collect();
        let card = div()
            .id("finish-alerts")
            .debug_selector(|| "finish-alerts".into())
            .min_w_0()
            .w_full()
            .max_w(px(360.))
            .max_h(px(MAX_HEIGHT))
            .overflow_y_scroll()
            .occlude()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(10.))
            .rounded(px(crate::config::corners::PANEL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.surface))
            .text_color(rgb(theme.foreground))
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(header)
            .children(rows)
            .children(
                self.overlay_probe(crate::browser::Overlay::Notice(NoticeCard::FinishAlerts)),
            );
        Some(card.into_any_element())
    }

    fn finish_alert_row(&self, row: usize, alert: &Alert, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = &self.theme;
        let (open, dismiss) = (alert.target.clone(), alert.target.clone());
        div()
            .id(("finish-alert", row))
            .debug_selector(move || format!("finish-alert-{row}"))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(alert.title.clone()))
                    .when(!alert.detail.is_empty(), |names| {
                        names.child(
                            div()
                                .truncate()
                                .text_color(rgb(theme.muted))
                                .child(alert.detail.clone()),
                        )
                    }),
            )
            .child(
                button(
                    theme,
                    "finish-alert-dismiss",
                    fl!("finish-alerts-dismiss"),
                    Tone::Plain,
                    true,
                )
                .map(|control| self.chrome_stop(Region::Notices, control))
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    FinishAlerts::remove(cx, &dismiss);
                })),
            )
            .child(
                button(
                    theme,
                    "finish-alert-open",
                    fl!("finish-alerts-open"),
                    Tone::Primary,
                    true,
                )
                .map(|control| self.chrome_stop(Region::Notices, control))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.open_finish_alert(&open, window, cx);
                })),
            )
    }

    /// The bell at the end of an agent's row while an alert waits for it, or
    /// for its workspace, inset by `after`, the room the row's other end
    /// marks take. Clicking it cancels the alert.
    pub(crate) fn finish_alert_mark(
        &self,
        index: usize,
        agent: &Listed<'_>,
        after: f32,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        // By ID first: naming a target in full is not free, and few rows have
        // an alert.
        let mut maybe = FinishAlerts::waiting(cx)
            .map(|alert| &alert.target)
            .filter(|target| match &target.what {
                What::Agent(id) => id == agent.id(),
                What::Space(id) => id == agent.workspace(),
            })
            .peekable();
        maybe.peek()?;
        let own = self.agent_target(index, agent);
        let space = self.space_target(index, agent.workspace());
        let target = maybe
            .find(|target| [own.as_ref(), space.as_ref()].contains(&Some(*target)))?
            .clone();
        let endpoint = &self.endpoints.get(index)?.id;
        let selector = format!("agent-alert-{endpoint}-{}", agent.id());
        Some(
            div()
                .id(SharedString::from(selector.clone()))
                .debug_selector(move || selector.clone())
                .role(Role::Button)
                .aria_label(fl!("finish-alerts-cancel"))
                .absolute()
                .bottom(px(2.))
                .inset_e(px(2. + after))
                .size(px(14.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(crate::icons::icon(
                    "icons/bell.svg",
                    10.,
                    self.theme.primary(),
                ))
                .on_click(cx.listener(move |this, _, _, cx| {
                    // The row under the bell opens its agent on click.
                    cx.stop_propagation();
                    this.set_finish_alert(target.clone(), false, cx);
                })),
        )
    }
}
