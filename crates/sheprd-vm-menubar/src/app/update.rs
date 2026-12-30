//! Updates in the windows: a line above the sidebar's and the panel's footer,
//! the sheet that says what an update brings and costs, and its settings.

use super::{
    Running,
    settings_page::setting,
    sheets::Sheet,
    shell::{AppView, Page},
    theme::{CARD_RADIUS, Palette},
    widgets::{Weight, button, icon, section, tip},
    windows,
};
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, IntoElement, Role, SharedString, Window, div,
    prelude::*, px, relative,
};
use gpui_kit::component::switch::Switch;
use sheprd_vm_menubar::{
    controller::MenuController,
    model::{BrokerSnapshot, MenuAction, format_bytes},
    prefs::Pref,
    updates::{self, Offer, Status, Updates},
};
use std::rc::Rc;

/// The changes the sheet lists; the rest are a link away.
const SHOWN_CHANGES: usize = 6;

/// Moves an update along, and quits for the new version when it is ready.
pub(crate) fn advance(controller: &MenuController, snapshot: &BrokerSnapshot, cx: &mut App) {
    let updates = Rc::clone(&cx.global::<Running>().updates);
    let window_open = windows::any_open(cx);
    if updates.advance(snapshot, controller.quit_requested(), window_open) {
        // Machines run on: the app is back in a moment.
        controller.dispatch(MenuAction::QuitWith { suspend: false });
    }
}

/// What the line says, and what its button does.
struct Line {
    title: &'static str,
    detail: String,
    /// The share of a download that is here.
    share: Option<f32>,
    failed: bool,
    press: Option<(&'static str, Press)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Press {
    /// Open the sheet.
    Ask,
    /// Start over after a failure, from the sheet or by looking again.
    Retry,
    Stop,
    Dismiss,
}

/// The line for `status`, or `None` when there is nothing to do or know.
fn line(status: &Status) -> Option<Line> {
    let plain = |title, detail: String, press| Line {
        title,
        detail,
        share: None,
        failed: false,
        press,
    };
    Some(match status {
        Status::Bundled
        | Status::Off(_)
        | Status::Checking
        | Status::Unchecked(_)
        | Status::Current => return None,
        Status::ReadOnly => plain(
            "Move to Applications",
            "Sheprd VM cannot update itself from here.".to_owned(),
            None,
        ),
        Status::Available(offer) => plain(
            "Update available",
            offer.version.clone(),
            Some(("Update", Press::Ask)),
        ),
        Status::Downloading { received, total } => Line {
            share: Some(*received as f32 / (*total).max(1) as f32),
            ..plain(
                "Downloading…",
                progress(*received, *total),
                Some(("Stop", Press::Stop)),
            )
        },
        Status::Waiting { reason, asked } => plain(
            "Update ready",
            reason.clone(),
            (!asked).then_some(("Update", Press::Ask)),
        ),
        Status::Installing => plain("Installing…", "The app restarts by itself.".into(), None),
        Status::Failed(reason) => Line {
            failed: true,
            ..plain(
                "Update failed",
                reason.clone(),
                Some(("Try again", Press::Retry)),
            )
        },
        Status::Updated => plain(
            "Updated",
            updates::version().to_owned(),
            Some(("Dismiss", Press::Dismiss)),
        ),
    })
}

fn progress(received: u64, total: u64) -> String {
    if total == 0 {
        "Starting".to_owned()
    } else {
        format!("{} of {}", format_bytes(received), format_bytes(total))
    }
}

impl AppView {
    /// Picks up what the updater is doing.
    pub(super) fn follow_update(&mut self, cx: &mut Context<Self>) {
        let status = cx.global::<Running>().updates.status();
        if status != self.update {
            self.update = status;
            cx.notify();
        }
    }

    /// Does something with the updates and shows it at once.
    fn with_updates(&mut self, act: impl FnOnce(&Updates), cx: &mut Context<Self>) {
        let Some(running) = cx.try_global::<Running>() else {
            return;
        };
        let updates = Rc::clone(&running.updates);
        act(&updates);
        self.follow_update(cx);
    }

    pub(super) fn start_update(&mut self, cx: &mut Context<Self>) {
        self.with_updates(Updates::update, cx);
    }

    fn ask_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_panel() {
            // The panel has no room for the sheet.
            cx.defer(windows::open_update);
            return;
        }
        let offer = match &self.update {
            Status::Available(offer) => Some(offer.clone()),
            _ => cx
                .try_global::<Running>()
                .and_then(|running| running.updates.offer()),
        };
        if let Some(offer) = offer {
            self.show_sheet(Sheet::Update(offer), window, cx);
        }
    }

    /// Restarting needs a yes in the sheet each time: agents may have begun
    /// something since. Without an offer to show there, looks for one.
    fn retry_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let offered = cx
            .try_global::<Running>()
            .is_some_and(|running| running.updates.offer().is_some());
        if !offered {
            self.with_updates(Updates::check, cx);
        } else if matches!(self.page, Page::Settings(_)) {
            // The sheet belongs to the main window.
            cx.defer(windows::open_update);
        } else {
            self.ask_update(window, cx);
        }
    }

    /// Opens the sheet in the main window, as it opens.
    pub(super) fn arrive_at_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.follow_update(cx);
        self.ask_update(window, cx);
    }

    /// The line above the footer, only while there is something to say.
    pub(super) fn update_line(&self, colors: &Palette, cx: &mut Context<Self>) -> Option<Div> {
        let line = line(&self.update)?;
        let (mark, ink) = if line.failed {
            ("icons/download.svg", colors.danger)
        } else if self.update == Status::Updated {
            ("icons/check.svg", colors.running)
        } else {
            ("icons/download.svg", colors.sub)
        };
        let detail = SharedString::from(line.detail);
        Some(
            div()
                .debug_selector(|| "update-line".into())
                .flex()
                .flex_none()
                .items_center()
                .gap(px(7.))
                .pl(px(14.))
                .pr(px(10.))
                .py(px(9.))
                .border_t_1()
                .border_color(colors.line)
                .child(icon(mark, ink))
                .child(
                    div()
                        .id("update-status")
                        .role(Role::Status)
                        .aria_label(format!("{}. {detail}", line.title))
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().child(line.title))
                        .child(
                            div()
                                .line_clamp(3)
                                .text_size(px(11.))
                                .text_color(colors.sub)
                                .child(detail.clone()),
                        )
                        .when(line.failed, |words| words.tooltip(tip(detail)))
                        .children(line.share.map(|share| bar(share, colors))),
                )
                .children(line.press.map(|(label, press)| {
                    button("update-press", None, label, Weight::Plain, true, colors).on_click(
                        cx.listener(move |view, _: &ClickEvent, window, cx| match press {
                            Press::Ask => view.ask_update(window, cx),
                            Press::Retry => view.retry_update(window, cx),
                            Press::Stop => view.with_updates(Updates::stop, cx),
                            Press::Dismiss => view.with_updates(Updates::dismiss, cx),
                        }),
                    )
                })),
        )
    }

    /// What the sheet says about `offer`.
    pub(super) fn update_details(
        &self,
        offer: &Offer,
        colors: &Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let page = offer.page();
        let more = offer.changes.len().saturating_sub(SHOWN_CHANGES);
        let link = match more {
            0 => "Release notes".to_owned(),
            more => format!("{more} more in the release notes"),
        };
        let ring = colors.agent;
        let news = div()
            .flex()
            .flex_col()
            .gap(px(7.))
            .px(px(14.))
            .py(px(11.))
            .rounded(CARD_RADIUS)
            .bg(colors.side)
            .child(section("What’s new"))
            .children(offer.changes.iter().take(SHOWN_CHANGES).map(|change| {
                div()
                    .flex()
                    .gap(px(8.))
                    .child(div().flex_none().text_color(colors.faint).child("•"))
                    .child(div().flex_1().min_w_0().child(change.text.clone()))
            }))
            .child(
                div().flex().child(
                    div()
                        .id("update-notes")
                        .role(Role::Link)
                        .aria_label(link.clone())
                        .tab_index(0)
                        .rounded(px(4.))
                        .border_1()
                        .border_color(gpui::transparent_black())
                        .focus_visible(move |style| style.border_color(ring))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(colors.agent)
                        .hover(|style| style.underline())
                        .child(link)
                        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                            cx.open_url(&page);
                        })),
                ),
            );
        let versions = div()
            .text_size(px(12.))
            .text_color(colors.sub)
            .child(format!(
                "Version {}. You have {}.",
                offer.version,
                updates::version()
            ));
        let costs = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .text_color(colors.sub)
            .children(updates::consequences(&self.data.snapshot));
        vec![
            versions.into_any_element(),
            news.into_any_element(),
            costs.into_any_element(),
        ]
    }

    /// The switch beside the sheet's buttons.
    pub(super) fn automatic_updates(&self, cx: &mut Context<Self>) -> Div {
        const LABEL: &str = "Update automatically";
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                Switch::new("sheet-auto-update")
                    .checked(self.data.snapshot.prefs.auto_update)
                    .accessibility_label(LABEL)
                    .on_change(cx.listener(|view, on: &bool, _, cx| {
                        view.act(MenuAction::SetPref(Pref::AutoUpdate(*on)), cx);
                    })),
            )
            .child(LABEL)
    }

    /// The Updates part of the General settings.
    pub(super) fn update_settings(&self, colors: &Palette, cx: &mut Context<Self>) -> Div {
        let (detail, press) = match &self.update {
            Status::Bundled => ("Updated together with Sheprd.".to_owned(), None),
            Status::ReadOnly => (
                "It cannot update itself from here. Move it to Applications and open it there."
                    .to_owned(),
                None,
            ),
            Status::Off(reason) => (reason.clone(), None),
            Status::Checking => ("Looking for updates…".to_owned(), None),
            Status::Current => ("Up to date.".to_owned(), Some(("Check now", None))),
            Status::Available(offer) => (
                format!("Version {} is available.", offer.version),
                Some(("Update…", Some(Press::Ask))),
            ),
            Status::Downloading { received, total } => (
                format!("Downloading the update, {}.", progress(*received, *total)),
                Some(("Stop", Some(Press::Stop))),
            ),
            Status::Waiting { reason, asked } => (
                format!("An update is ready. {reason}"),
                (!asked).then_some(("Update…", Some(Press::Ask))),
            ),
            Status::Installing => ("Installing the update…".to_owned(), None),
            Status::Unchecked(reason) => (
                format!("Could not look for updates. {reason}"),
                Some(("Try again", None)),
            ),
            Status::Failed(reason) => (
                format!("The last update failed. {reason}"),
                Some(("Try again", Some(Press::Retry))),
            ),
            Status::Updated => ("Just updated.".to_owned(), Some(("Check now", None))),
        };
        let control = div().children(press.map(|(label, press)| {
            button("update-setting", None, label, Weight::Plain, true, colors).on_click(
                cx.listener(move |view, _: &ClickEvent, window, cx| match press {
                    // The sheet belongs to the main window.
                    Some(Press::Ask) => cx.defer(windows::open_update),
                    Some(Press::Stop) => view.with_updates(Updates::stop, cx),
                    Some(Press::Retry) => view.retry_update(window, cx),
                    Some(Press::Dismiss) => view.with_updates(Updates::dismiss, cx),
                    None => view.with_updates(Updates::check, cx),
                }),
            )
        }));
        let itself = !matches!(
            self.update,
            Status::Bundled | Status::ReadOnly | Status::Off(_)
        );
        div()
            .child(section("Updates").pt(px(20.)))
            .child(setting(
                format!("Sheprd VM {}", updates::version()),
                detail,
                control,
                colors,
            ))
            .when(itself, |part| {
                part.child(self.switch_row(
                    "Update automatically",
                    "When no machine is running and no agent is connected.",
                    self.data.snapshot.prefs.auto_update,
                    |on| MenuAction::SetPref(Pref::AutoUpdate(on)),
                    colors,
                    cx,
                ))
            })
    }
}

fn bar(share: f32, colors: &Palette) -> impl IntoElement {
    div()
        .mt(px(5.))
        .h(px(4.))
        .w_full()
        .rounded_full()
        .overflow_hidden()
        .bg(colors.selected)
        .child(
            div()
                .h_full()
                .w(relative(share.clamp(0., 1.)))
                .rounded_full()
                .bg(colors.running),
        )
}

#[cfg(test)]
mod tests;
