//! The droplet drawer: what opens beside the Automations activity-bar icon
//! while files or app items are dragged onto it. One matching automation
//! shows as a tooltip-sized card that runs on release; several show as a
//! small flyout with a row to drop onto each. Nothing opens when no approved
//! automation accepts the items.

use super::DraggedDroplet;
use crate::{
    SheprdWindow,
    automations::{
        Machine,
        dispatch::{ContextItem, MatchedAutomation, match_automations},
    },
    config::corners,
    direction::{self, Logical},
    i18n::fl,
    notifications::safe_text,
    window::Flash,
};
use gpui::{prelude::*, *};
use std::time::Duration;

/// How long the pointer rests on the icon before the drawer opens, so a drag
/// passing over it on its way elsewhere opens nothing. The icon's own drag
/// highlight answers at once.
const OPEN_DELAY: Duration = Duration::from_millis(150);
/// Width of the flyout listing several automations.
const FLYOUT_WIDTH: f32 = 280.;
/// Widest the single-match card grows.
const CARD_MAX_WIDTH: f32 = 300.;
/// Widest a target badge grows, so the automation's title keeps the room.
const BADGE_MAX_WIDTH: f32 = 110.;
/// Transparent strip between the icon and the card, part of the drawer, so
/// the pointer crossing it does not close the drawer.
const BRIDGE: f32 = 6.;
/// Height of one flyout row.
const ROW: f32 = 26.;

/// An app-wide drag of droplet items (files from the OS, or spaces, panes,
/// PRs and issues from the app), recorded once per drag.
pub(crate) struct DropletDrag {
    pub(crate) machine: Machine,
    pub(crate) label: String,
    pub(crate) items: Vec<ContextItem>,
    /// Set while the pointer rests on the Automations icon or the drawer.
    hover: Option<Hover>,
}

struct Hover {
    /// The Automations icon's bounds, in window coordinates.
    anchor: Bounds<Pixels>,
    /// The drawer's bounds once drawn, so moving onto it keeps it open.
    drawer: Option<Bounds<Pixels>>,
    /// Whether [`OPEN_DELAY`] has passed.
    open: bool,
    _delay: Task<()>,
}

impl SheprdWindow {
    /// Makes the Automations activity-bar button a droplet target: hovering it
    /// opens the drawer, and dropping on it runs the one matching automation.
    pub(crate) fn droplet_icon_target(
        &self,
        button: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let wash = self.theme.primary_wash();
        // GPUI calls drag-move listeners for every move in the window, so
        // each one checks where the pointer is.
        button
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<ExternalPaths>, _, cx| {
                    this.track_droplet_drag(event.event.position, event.bounds, cx, |this, cx| {
                        let paths = event.drag(cx);
                        let items = this.external_paths_context(paths, cx);
                        (Machine::Local, files_label(paths), items)
                    });
                }),
            )
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<DraggedDroplet>, _, cx| {
                    this.track_droplet_drag(event.event.position, event.bounds, cx, |_, cx| {
                        let dragged = event.drag(cx).clone();
                        (dragged.machine, dragged.label, dragged.items)
                    });
                }),
            )
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(rgb(wash)))
            .drag_over::<DraggedDroplet>(move |style, _, _, _| style.bg(rgb(wash)))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                let items = this.external_paths_context(paths, cx);
                this.drop_onto_icon(&Machine::Local, &items, cx);
            }))
            .on_drop(cx.listener(|this, dragged: &DraggedDroplet, _, cx| {
                this.drop_onto_icon(&dragged.machine, &dragged.items, cx);
            }))
    }

    /// Records the drag the first time it moves, then opens the drawer after
    /// the pointer rests on the icon (`anchor`) and closes it once the pointer
    /// leaves both the icon and the drawer.
    fn track_droplet_drag(
        &mut self,
        position: Point<Pixels>,
        anchor: Bounds<Pixels>,
        cx: &mut Context<Self>,
        describe: impl FnOnce(&Self, &App) -> (Machine, String, Vec<ContextItem>),
    ) {
        if self.automations.droplet_drag.is_none() {
            let (machine, label, items) = describe(self, cx);
            if items.is_empty() {
                return;
            }
            self.automations.droplet_drag = Some(DropletDrag {
                machine,
                label,
                items,
                hover: None,
            });
            // The pinned shelf marks what accepts the drag.
            cx.notify();
        }
        let over_icon = anchor.contains(&position);
        let Some(drag) = self.automations.droplet_drag.as_mut() else {
            return;
        };
        match &mut drag.hover {
            Some(hover) => hover.anchor = anchor,
            None if over_icon => {
                let delay = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(OPEN_DELAY).await;
                    let _ = this.update(cx, |this, cx| {
                        if let Some(hover) = this.droplet_hover() {
                            hover.open = true;
                            cx.notify();
                        }
                    });
                });
                drag.hover = Some(Hover {
                    anchor,
                    drawer: None,
                    open: false,
                    _delay: delay,
                });
            }
            None => {}
        }
        self.settle_droplet_hover(position, cx);
    }

    fn droplet_hover(&mut self) -> Option<&mut Hover> {
        self.automations
            .droplet_drag
            .as_mut()
            .and_then(|drag| drag.hover.as_mut())
    }

    fn note_drawer_bounds(
        &mut self,
        bounds: Bounds<Pixels>,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if let Some(hover) = self.droplet_hover() {
            hover.drawer = Some(bounds);
        }
        self.settle_droplet_hover(position, cx);
    }

    /// Closes the drawer once the pointer is on neither the icon nor the
    /// drawer. Both listeners call this, in either order, so an open drawer
    /// whose bounds are not yet known waits for its own listener.
    fn settle_droplet_hover(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = self.automations.droplet_drag.as_mut() else {
            return;
        };
        let Some(hover) = &drag.hover else {
            return;
        };
        let stays = hover.anchor.contains(&position)
            || match hover.drawer {
                Some(drawer) => drawer.contains(&position),
                None => hover.open,
            };
        if !stays {
            drag.hover = None;
            cx.notify();
        }
    }

    /// Forgets the drag once it has ended: GPUI redraws the window when a
    /// drag is dropped, cancelled, or leaves it.
    pub(crate) fn forget_ended_droplet_drag(&mut self, cx: &App) {
        if !cx.has_active_drag() {
            self.automations.droplet_drag = None;
        }
    }

    pub(crate) fn clear_droplet_drag(&mut self, cx: &mut Context<Self>) {
        if self.automations.droplet_drag.take().is_some() {
            cx.notify();
        }
    }

    /// Runs the only automation accepting `items`, or says why a drop on the
    /// icon itself ran nothing.
    fn drop_onto_icon(&mut self, machine: &Machine, items: &[ContextItem], cx: &mut Context<Self>) {
        self.clear_droplet_drag(cx);
        let matched = self
            .automations
            .host(machine)
            .and_then(|host| host.status())
            .map(|status| match_automations(status, items))
            .unwrap_or_default();
        match matched.as_slice() {
            [only] => self.run_matched_automation(machine, only, cx),
            [] => self.show_flash(Flash::hint(fl!("automations-droplets-none-compatible")), cx),
            _ => self.show_flash(Flash::hint(fl!("automations-droplets-pick-one")), cx),
        }
    }

    /// The drawer beside the Automations icon, once the pointer has rested on
    /// it and some approved automation accepts the dragged items.
    pub(crate) fn render_droplet_drawer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let drag = self.automations.droplet_drag.as_ref()?;
        let hover = drag.hover.as_ref().filter(|hover| hover.open)?;
        let status = self.automations.host(&drag.machine)?.status()?;
        let matched = match_automations(status, &drag.items);
        let card = match matched.as_slice() {
            [] => return None,
            [only] => self.droplet_card(only, cx),
            _ => self.droplet_flyout(&drag.label, matched, cx),
        };
        let drawer = div()
            .id("automations-droplet-drawer")
            .debug_selector(|| "automations-droplet-drawer".into())
            .occlude()
            .ps(px(BRIDGE))
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<ExternalPaths>, _, cx| {
                    this.note_drawer_bounds(event.bounds, event.event.position, cx);
                }),
            )
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<DraggedDroplet>, _, cx| {
                    this.note_drawer_bounds(event.bounds, event.event.position, cx);
                }),
            )
            // A drop on the drawer's edge, off every target, still ends it.
            .on_drop(cx.listener(|this, _: &ExternalPaths, _, cx| {
                this.clear_droplet_drag(cx);
            }))
            .on_drop(cx.listener(|this, _: &DraggedDroplet, _, cx| {
                this.clear_droplet_drag(cx);
            }))
            .child(crate::motion::pop_in(card, "automations-droplet-card"));
        Some(
            deferred(
                // Beside the icon on the content's side: its right in a
                // left-to-right layout, its left when the bar is on the right.
                anchored()
                    .position(point(
                        if direction::is_rtl() {
                            hover.anchor.left()
                        } else {
                            hover.anchor.right()
                        },
                        hover.anchor.top(),
                    ))
                    .anchor(direction::anchor(Anchor::TopLeft))
                    .snap_to_window_with_margin(px(8.))
                    .child(drawer),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    fn droplet_panel(&self) -> Div {
        let theme = &self.theme;
        div()
            .rounded(px(corners::PANEL))
            .bg(rgb(theme.surface))
            .border_1()
            .border_color(rgb(theme.active))
            .shadow_lg()
            .text_start()
    }

    /// One match: says what releasing runs, and is itself a drop target.
    fn droplet_card(&self, matched: &MatchedAutomation, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = &self.theme;
        let small = px((self.config.ui.size - 1.).max(9.));
        let primary = theme.primary();
        self.drop_target(
            self.droplet_panel()
                .id("droplet-drawer-item-0")
                .debug_selector(|| "droplet-drawer-item-0".into())
                .max_w(px(CARD_MAX_WIDTH))
                .px(px(10.))
                .py(px(6.))
                .border_color(rgb(primary))
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(small)
                        .text_color(rgb(theme.muted))
                        .child(fl!("automations-droplets-release-to-run")),
                )
                .child(
                    div()
                        .row()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(safe_text(&matched.title, 60)),
                        )
                        .child(self.target_badge(&matched.target_summary, true)),
                ),
            matched,
            cx,
        )
    }

    /// Several matches: one row to drop onto per automation.
    fn droplet_flyout(
        &self,
        label: &str,
        matched: Vec<MatchedAutomation>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let small = px((self.config.ui.size - 1.).max(9.));
        let (primary, wash) = (theme.primary(), theme.primary_wash());
        let rows = matched.iter().enumerate().map(|(index, item)| {
            self.drop_target(
                div()
                    .id(("droplet-drawer-item", index))
                    .debug_selector(move || format!("droplet-drawer-item-{index}"))
                    .h(px(ROW))
                    .px(px(8.))
                    .rounded(px(corners::SMALL))
                    .border_1()
                    .border_color(transparent_black())
                    .row()
                    .items_center()
                    .gap(px(8.))
                    .drag_over::<ExternalPaths>(move |style, _, _, _| {
                        style.bg(rgb(wash)).border_color(rgb(primary))
                    })
                    .drag_over::<DraggedDroplet>(move |style, _, _, _| {
                        style.bg(rgb(wash)).border_color(rgb(primary))
                    })
                    .child(
                        svg()
                            .flex_none()
                            .path("icons/play.svg")
                            .size(px(10.))
                            .text_color(rgb(theme.muted)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(safe_text(&item.title, 60)),
                    )
                    // The header already names a lone file or item.
                    .when(item.target_summary != label, |row| {
                        row.child(self.target_badge(&item.target_summary, item.direct))
                    }),
                item,
                cx,
            )
        });
        self.droplet_panel()
            .id("droplet-drawer-list")
            .w(px(FLYOUT_WIDTH))
            .child(
                div()
                    .px(px(12.))
                    .pt(px(7.))
                    .pb(px(3.))
                    .truncate()
                    .text_size(small)
                    .text_color(rgb(theme.muted))
                    .child(fl!(
                        "automations-droplets-drop-to-run",
                        target = safe_text(label, 40)
                    )),
            )
            .child(
                div()
                    .id("droplet-drawer-scroll")
                    .max_h(px(ROW * 8. + 8.))
                    .overflow_y_scroll()
                    .p(px(4.))
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .children(rows),
            )
    }

    fn target_badge(&self, text: &str, strong: bool) -> Div {
        let theme = &self.theme;
        div()
            .debug_selector(|| "droplet-target-badge".into())
            .flex_shrink_0()
            .max_w(px(BADGE_MAX_WIDTH))
            .truncate()
            .px(px(5.))
            .rounded(px(corners::SMALL))
            .bg(rgb(if strong {
                theme.primary_wash()
            } else {
                theme.active
            }))
            .text_size(px((self.config.ui.size - 2.).max(8.)))
            .text_color(rgb(if strong { theme.primary() } else { theme.muted }))
            .child(safe_text(text, 32))
    }

    /// Runs `matched` when the dragged items are dropped on `element`.
    fn drop_target(
        &self,
        element: Stateful<Div>,
        matched: &MatchedAutomation,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (path, trigger) = (matched.path.clone(), matched.trigger.clone());
        let (path_int, trigger_int) = (path.clone(), trigger.clone());
        element
            .on_drop(cx.listener(move |this, paths: &ExternalPaths, _, cx| {
                let items = this.external_paths_context(paths, cx);
                this.clear_droplet_drag(cx);
                this.drop_items_onto_script(&Machine::Local, &path, Some(&trigger), &items, cx);
            }))
            .on_drop(cx.listener(move |this, dragged: &DraggedDroplet, _, cx| {
                this.clear_droplet_drag(cx);
                this.drop_items_onto_script(
                    &dragged.machine,
                    &path_int,
                    Some(&trigger_int),
                    &dragged.items,
                    cx,
                );
            }))
    }
}

/// The file's name for one file, else how many.
fn files_label(paths: &ExternalPaths) -> String {
    match paths.paths() {
        [only] => only
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| only.to_string_lossy().into_owned()),
        paths => fl!("automations-droplets-files", count = paths.len()),
    }
}
