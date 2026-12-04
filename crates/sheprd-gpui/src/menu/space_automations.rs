//! The menu a right-click on a picked space opens: the automations that run
//! once per space (`for_each = "space"`) on the picked spaces' host, each
//! run for every picked space with `herdr-automate run-now --space ID ...`.
//! Only Herdr 1 workspaces have tabs the daemon can open, so spaces the app
//! keeps for herdr-core, and closed project rows, are left out and counted.
// i18n: migrated

use super::Page;
use crate::{
    SheprdWindow,
    automations::{Action, ChatAutomation, Machine, offered_for_spaces},
    i18n::fl,
    notifications::safe_text,
    window::Flash,
};
use gpui::{prelude::*, *};
use sheprd_session::Keeper;

/// What the picked spaces offer.
pub(crate) struct SpaceOffer {
    /// Their host's `herdr-automate`; `None` for a host it cannot reach.
    machine: Option<Machine>,
    /// The picked spaces an automation can run on, in sidebar order.
    pub(crate) spaces: Vec<String>,
    /// Picked spaces left out: kept for herdr-core, or closed.
    pub(crate) skipped: usize,
    /// Whether the host's automations have been read yet.
    read: bool,
    pub(crate) automations: Vec<ChatAutomation>,
}

impl SheprdWindow {
    /// What the sidebar's picked spaces offer, if any are picked.
    pub(crate) fn space_offer(&self, cx: &App) -> Option<SpaceOffer> {
        let endpoint = self.space_selection.endpoint()?;
        let index = self.endpoints.iter().position(|host| host.id == endpoint)?;
        let picked = self.space_selection.listed(&self.listed_spaces(index, cx));
        let sessions = self.sidebar_sessions(index, cx);
        let merged = sessions.merged();
        let (mut spaces, mut cwds, mut skipped) = (Vec::new(), Vec::new(), 0);
        for id in picked {
            let runnable = merged.workspaces.iter().find(|space| {
                space.id == id
                    && space.keeper == Keeper::Herdr1
                    && !self.is_closed_project_row(endpoint, &id, cx)
            });
            match runnable {
                Some(space) => {
                    cwds.push(space.cwd.clone());
                    spaces.push(id);
                }
                None => skipped += 1,
            }
        }
        let machine = Machine::of(&self.endpoints[index].connection.target);
        let status = machine
            .as_ref()
            .and_then(|machine| self.automations.host(machine))
            .and_then(|host| host.status());
        let cwds: Vec<&str> = cwds.iter().map(String::as_str).collect();
        Some(SpaceOffer {
            machine,
            spaces,
            skipped,
            read: status.is_some(),
            automations: status
                .map(|status| offered_for_spaces(status, &cwds))
                .unwrap_or_default(),
        })
    }

    /// A right-click on the space `id` of `endpoint`: when it is picked,
    /// opens the menu for every picked space at `anchor` and returns true;
    /// otherwise returns false, for the row's own menu.
    pub(crate) fn open_space_automations(
        &mut self,
        endpoint: &str,
        id: &str,
        anchor: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.space_selection.contains(endpoint, id) || !self.open_menu(window, cx) {
            return false;
        }
        self.menu.anchor = anchor;
        self.menu.page = Some(Page::SpaceAutomations);
        true
    }

    /// Runs automation `index` of the menu on every picked space it can,
    /// then ends the pick.
    pub(crate) fn run_space_automation(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(offer) = self.space_offer(cx) else {
            return;
        };
        let (Some(machine), Some(automation)) = (offer.machine, offer.automations.get(index))
        else {
            return;
        };
        // The daemon skips a script that is running, so a click on one
        // would announce a run that never starts.
        if offer.spaces.is_empty() || automation.running {
            return;
        }
        let count = offer.spaces.len();
        self.automation_action(
            &machine,
            Action::RunNow {
                path: automation.path.clone(),
                trigger: Some(automation.trigger.clone()),
                pane: None,
                spaces: offer.spaces,
            },
            cx,
        );
        self.show_flash(
            Flash::success(fl!(
                "space-automations-starting",
                name = automation.name.clone(),
                count = count
            )),
            cx,
        );
        self.space_selection.clear();
        self.dismiss_menu(window, cx);
    }

    /// Ends the pick, from the menu's Clear Selection row.
    pub(crate) fn clear_space_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.space_selection.clear();
        self.dismiss_menu(window, cx);
    }

    pub(super) fn render_space_automations(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let row_height = px(self.config.ui.line_height() + 12.);
        let small = px((self.config.ui.size - 1.).max(9.));
        let mut body = div()
            .debug_selector(|| "space-automations".into())
            .flex()
            .flex_col();
        let Some(offer) = self.space_offer(cx) else {
            return body;
        };
        body = body.child(
            div()
                .debug_selector(|| "space-automations-header".into())
                .px(px(8.))
                .pt(px(4.))
                .pb(px(2.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(fl!(
                    "space-automations-header",
                    count = offer.spaces.len() + offer.skipped
                )),
        );
        let note = |text: String| {
            div()
                .px(px(8.))
                .pb(px(4.))
                .text_size(small)
                .text_color(rgb(theme.muted))
                .child(text)
        };
        if offer.skipped > 0 {
            body = body.child(note(fl!(
                "space-automations-skipped",
                count = offer.skipped
            )));
        }
        let busy = offer
            .machine
            .as_ref()
            .and_then(|machine| self.automations.host(machine))
            .is_some_and(|host| host.busy.is_some());
        let runnable = !offer.spaces.is_empty() && !busy;
        for (index, automation) in offer.automations.iter().enumerate() {
            let runnable = runnable && !automation.running;
            let schedule = if automation.running {
                fl!("chat-automations-already-running")
            } else {
                automation.schedule.clone()
            };
            body = body.child(
                div()
                    .id(("space-automation", index))
                    .debug_selector(move || format!("space-automation-{index}"))
                    .min_h(row_height)
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .when(runnable, |row| {
                        row.cursor_pointer()
                            .hover(|row| row.bg(rgb(theme.active)))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.run_space_automation(index, window, cx);
                            }))
                    })
                    .when(!runnable, |row| row.opacity(0.5))
                    .child(
                        svg()
                            .flex_none()
                            .size(px(12.))
                            .path("icons/automations.svg")
                            .text_color(rgb(theme.subtext())),
                    )
                    .child(div().min_w_0().truncate().child(fl!(
                        "space-automations-run",
                        name = safe_text(&automation.name, 120)
                    )))
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex_none()
                            .text_size(small)
                            .text_color(rgb(theme.muted))
                            .child(safe_text(&schedule, 60)),
                    ),
            );
        }
        if offer.automations.is_empty() {
            body = body.child(note(if offer.read {
                fl!("space-automations-none")
            } else {
                fl!("space-automations-unread")
            }));
        }
        body.child(
            div()
                .id("space-selection-clear")
                .debug_selector(|| "space-selection-clear".into())
                .min_h(row_height)
                .mt(px(2.))
                .px(px(8.))
                .flex()
                .items_center()
                .border_t_1()
                .border_color(rgb(theme.active))
                .text_color(rgb(theme.subtext()))
                .cursor_pointer()
                .hover(|row| row.bg(rgb(theme.active)))
                .child(fl!("space-automations-clear"))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.clear_space_selection(window, cx);
                })),
        )
    }
}
