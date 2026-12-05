//! The menu a right-click on picked spaces opens, plus the Automations section
//! shown on a single space's right-click menu (`Page::Workspace`). Both use
//! [`match_automations`] so Herdr 1 and Herdr 2 spaces, `batch = true` actions,
//! and 1-hop coerced (`pr`, `repo`) automations all work uniformly.
// i18n: migrated

use super::Page;
use crate::{
    SheprdWindow,
    automations::{ContextItem, Machine, MatchedAutomation, match_automations},
    i18n::fl,
    notifications::safe_text,
};
use gpui::{prelude::*, *};
use sheprd_session::Keeper;

/// What the picked spaces offer.
pub(crate) struct SpaceOffer {
    /// Their host's `herdr-automate`; `None` for a host it cannot reach.
    machine: Option<Machine>,
    /// The picked spaces an automation can run on, in sidebar order.
    pub(crate) spaces: Vec<String>,
    /// Picked spaces left out: closed project rows, or Herdr 2 spaces with no checkout path.
    pub(crate) skipped: usize,
    /// Whether the host's automations have been read yet.
    read: bool,
    pub(crate) automations: Vec<MatchedAutomation>,
}

impl SheprdWindow {
    /// What the sidebar's picked spaces offer, if any are picked.
    pub(crate) fn space_offer(&self, cx: &App) -> Option<SpaceOffer> {
        let endpoint = self.space_selection.endpoint()?;
        let index = self.endpoints.iter().position(|host| host.id == endpoint)?;
        let picked = self.space_selection.listed(&self.listed_spaces(index, cx));
        let sessions = self.sidebar_sessions(index, cx);
        let merged = sessions.merged();
        let (mut spaces, mut items, mut skipped) = (Vec::new(), Vec::new(), 0);
        for id in picked {
            let runnable = merged.workspaces.iter().find(|space| {
                space.id == id
                    && !self.is_closed_project_row(endpoint, &id, cx)
                    && (space.keeper == Keeper::Herdr1 || !space.cwd.is_empty())
            });
            match runnable {
                Some(space) => {
                    items.push(ContextItem::Space {
                        id: Some(space.id.clone()),
                        path: space.cwd.clone(),
                        name: space.label.clone(),
                        branch: space.branch.clone(),
                        repo: (!space.cwd.is_empty()).then(|| space.cwd.clone()),
                        keeper: space.keeper,
                        pr: None,
                        pane: None,
                    });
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
        Some(SpaceOffer {
            machine,
            spaces,
            skipped,
            read: status.is_some(),
            automations: status
                .map(|status| match_automations(status, &items))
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
        if offer.spaces.is_empty() || automation.running {
            return;
        }
        self.run_matched_automation(&machine, automation, cx);
        self.space_selection.clear();
        self.dismiss_menu(window, cx);
    }

    /// Ends the pick, from the menu's Clear Selection row.
    pub(crate) fn clear_space_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.space_selection.clear();
        self.dismiss_menu(window, cx);
    }

    /// Compact Automations section appended to a single space's right-click menu
    /// (`Page::Workspace`) when approved automations match that space.
    pub(super) fn render_single_workspace_automations(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let target = self.menu.target.as_ref()?;
        let endpoint_id = self.endpoints.get(self.selected_endpoint)?.id.clone();
        let (machine, item) = self.space_item_context(&endpoint_id, &target.id, cx)?;
        let status = self.automations.host(&machine)?.status()?;
        let matched = match_automations(status, &[item]);
        if matched.is_empty() {
            return None;
        }
        let theme = &self.theme;
        let row_height = px(self.config.ui.line_height() + 8.);
        let small = px((self.config.ui.size - 1.).max(9.));
        let mut section = div()
            .debug_selector(|| "workspace-automations-section".into())
            .mt(px(4.))
            .pt(px(4.))
            .border_t_1()
            .border_color(rgb(theme.active))
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(8.))
                    .pb(px(2.))
                    .text_size(small)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(theme.muted))
                    .child(fl!("automations-menu-section")),
            );
        for (idx, automation) in matched.into_iter().take(6).enumerate() {
            let runnable = !automation.running;
            let machine_click = machine.clone();
            let auto_click = automation.clone();
            section = section.child(
                div()
                    .id(("workspace-automation", idx))
                    .debug_selector(move || format!("workspace-automation-{idx}"))
                    .min_h(row_height)
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .when(runnable, |row| {
                        row.cursor_pointer()
                            .hover(|row| row.bg(rgb(theme.active)))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.run_matched_automation(&machine_click, &auto_click, cx);
                                this.dismiss_menu(window, cx);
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
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(safe_text(&automation.title, 80)),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex_none()
                            .text_size(small)
                            .text_color(rgb(theme.muted))
                            .child(safe_text(&automation.target_summary, 32)),
                    ),
            );
        }
        Some(section)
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
            let detail = if automation.running {
                fl!("chat-automations-already-running")
            } else {
                automation.target_summary.clone()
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
                        name = safe_text(&automation.title, 120)
                    )))
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex_none()
                            .text_size(small)
                            .text_color(rgb(theme.muted))
                            .child(safe_text(&detail, 60)),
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
