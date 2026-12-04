//! Reorder a workspace's tabs by dragging their nested agent rows. The rows
//! are handles for tabs; the daemon or browser store remains the order owner.
//!
//! A Herdr tab moves with `tab.move`, so its preview holds after the drop
//! until the daemon's new order arrives, as the tab strip's does. A browser
//! tab is this client's own and moves at once.

use crate::{
    SheprdWindow,
    browser::{Pick, Store},
    config::AgentsPlacement,
    i18n::{Localize, fl},
    preferences::AgentSort,
    reorder::{Beside, LIFT_DELAY, LIFT_DISTANCE, SETTLE_TIMEOUT, SLIDE, Slide, preview, slot_for},
    sidebar::Listed,
    window::tab_drag::{landing, tab_move, workspace_tabs},
};
use gpui::{Bounds, Context, IntoElement, Pixels, Point, Task, canvas, prelude::*, px};
use sheprd_client::{Method, protocol::ClientShellSnapshot};
use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Instant};

/// The tab a nested agent row belongs to.
pub(in crate::sidebar) fn tab_of(agent: &Listed<'_>) -> Option<Pick> {
    match agent {
        Listed::Herdr1 { agent, .. } => Some(Pick::Herdr(agent.tab_id.clone())),
        Listed::Core(core) => core
            .agent
            .tab
            .parse::<u64>()
            .ok()
            .map(|id| Pick::Page(id.into())),
    }
}

#[derive(Clone)]
pub(in crate::sidebar) struct Painted {
    pub(in crate::sidebar) key: Pick,
    pub(in crate::sidebar) workspace: String,
    pub(in crate::sidebar) endpoint: usize,
}

#[derive(Clone)]
pub(in crate::sidebar) struct CardPaint {
    pub(in crate::sidebar) key: Pick,
    pub(in crate::sidebar) workspace: String,
    pub(in crate::sidebar) endpoint: usize,
    /// Before the card's preview displacement, so a stationary pointer
    /// cannot chase a gap that moved under it.
    pub(in crate::sidebar) resting: Bounds<Pixels>,
}

#[derive(Clone)]
pub(in crate::sidebar) struct WorkspacePaint {
    pub(in crate::sidebar) workspace: String,
    pub(in crate::sidebar) endpoint: usize,
    pub(in crate::sidebar) bounds: Bounds<Pixels>,
}

struct Drag {
    key: Pick,
    workspace: String,
    endpoint: usize,
    boot: Option<String>,
    origin: Point<Pixels>,
    pointer: Point<Pixels>,
    scroll_at_press: Pixels,
    lifted: bool,
    slot: Option<usize>,
    target: Option<Beside<Pick>>,
    /// The workspace's Herdr tab order when the move was sent, kept so the
    /// preview lasts exactly until the daemon's answer.
    dropped: Option<Vec<String>>,
    slides: RefCell<HashMap<Pick, Slide>>,
    /// Lifts the card once the press has rested, then ends a dropped preview
    /// the daemon never answered. Dropping the drag cancels it.
    _timer: Task<()>,
}

impl Drag {
    /// Whether the lifted card still follows the pointer.
    fn floating(&self) -> bool {
        self.lifted && self.dropped.is_none()
    }

    /// Whether the rows show the drop in place: while the card floats, and
    /// after its move is sent until the daemon's order replaces the old one.
    fn previewing(&self, snapshot: Option<&ClientShellSnapshot>) -> bool {
        self.lifted
            && self.dropped.as_ref().is_none_or(|order| {
                let Pick::Herdr(tab) = &self.key else {
                    return false;
                };
                snapshot.is_some_and(|snapshot| {
                    order
                        .iter()
                        .map(String::as_str)
                        .eq(workspace_tabs(snapshot, tab))
                })
            })
    }

    /// How far the carried card has followed the pointer, net of scrolling.
    fn lift(&self, pointer_y: Pixels, scroll_now: Pixels) -> Pixels {
        pointer_y - self.origin.y - (scroll_now - self.scroll_at_press)
    }

    /// The drag's cards painted in `cards`: its workspace's tabs of its own
    /// kind, top to bottom.
    fn kin(&self, cards: &[CardPaint]) -> Vec<CardPaint> {
        let mut kin: Vec<_> = cards
            .iter()
            .filter(|card| {
                card.endpoint == self.endpoint
                    && card.workspace == self.workspace
                    && card.key.same_kind(&self.key)
            })
            .cloned()
            .collect();
        kin.sort_by(|a, b| f32::from(a.resting.top()).total_cmp(&f32::from(b.resting.top())));
        kin
    }
}

/// How one tab card paints this frame.
#[derive(Default)]
pub(in crate::sidebar) struct CardLook {
    pub(in crate::sidebar) shift: Pixels,
    /// Lifted under the pointer.
    pub(in crate::sidebar) carried: bool,
    /// The insertion line, before (`true`) or after the card.
    pub(in crate::sidebar) side: Option<bool>,
    /// Still sliding toward its place, so another frame is needed.
    pub(in crate::sidebar) moving: bool,
}

/// One workspace's drop preview, laid out once per frame.
pub(in crate::sidebar) struct Layout<'a> {
    drag: &'a Drag,
    order: Vec<Pick>,
    shifts: Vec<f32>,
    carried: f32,
}

impl Layout<'_> {
    pub(in crate::sidebar) fn card(&self, key: &Pick, now: Instant) -> CardLook {
        let drag = self.drag;
        if *key == drag.key && drag.floating() {
            // Pinned where it floats, so once dropped it slides from there.
            drag.slides.borrow_mut().insert(
                key.clone(),
                Slide {
                    from: self.carried,
                    to: self.carried,
                    start: now,
                },
            );
            return CardLook {
                shift: px(self.carried),
                carried: true,
                ..CardLook::default()
            };
        }
        let desired = self
            .order
            .iter()
            .position(|card| card == key)
            .and_then(|index| self.shifts.get(index))
            .copied()
            .unwrap_or(0.);
        let mut slides = drag.slides.borrow_mut();
        let slide = slides.entry(key.clone()).or_insert(Slide {
            from: 0.,
            to: 0.,
            start: now,
        });
        *slide = slide.toward(desired, now, SLIDE);
        let side =
            drag.target
                .as_ref()
                .filter(|_| drag.floating())
                .and_then(|target| match target {
                    Beside::Before(anchor) if anchor == key => Some(true),
                    Beside::After(anchor) if anchor == key => Some(false),
                    _ => None,
                });
        CardLook {
            shift: px(slide.at(now, SLIDE)),
            carried: false,
            side,
            moving: slide.progress(now, SLIDE) < 1.,
        }
    }
}

/// Painted rows are refreshed every frame, so hit tests follow scrolling.
#[derive(Default)]
pub(crate) struct NestedTabReorder {
    pub(in crate::sidebar) painted: Rc<RefCell<Vec<Painted>>>,
    pub(in crate::sidebar) cards: Rc<RefCell<Vec<CardPaint>>>,
    previous_cards: RefCell<Vec<CardPaint>>,
    pub(in crate::sidebar) workspaces: Rc<RefCell<Vec<WorkspacePaint>>>,
    drag: Option<Drag>,
}

impl NestedTabReorder {
    /// Record the resting workspace bounds used to reject drops outside it.
    pub(in crate::sidebar) fn workspace_bounds(
        &self,
        workspace: String,
        endpoint: usize,
    ) -> impl IntoElement {
        let painted = self.workspaces.clone();
        canvas(
            |_, _, _| (),
            move |bounds, _, _, _| {
                painted.borrow_mut().push(WorkspacePaint {
                    workspace: workspace.clone(),
                    endpoint,
                    bounds,
                });
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }

    pub(in crate::sidebar) fn clear_painted(&self) {
        self.painted.borrow_mut().clear();
        *self.previous_cards.borrow_mut() = std::mem::take(&mut *self.cards.borrow_mut());
        self.workspaces.borrow_mut().clear();
    }

    /// The drop preview for `workspace`'s cards, measured from the cards the
    /// last frame painted at rest. `None` while nothing is previewed there.
    pub(in crate::sidebar) fn layout(
        &self,
        workspace: &str,
        endpoint: usize,
        snapshot: Option<&ClientShellSnapshot>,
        scroll_now: Pixels,
    ) -> Option<Layout<'_>> {
        let drag = self.drag.as_ref().filter(|drag| {
            drag.workspace == workspace && drag.endpoint == endpoint && drag.previewing(snapshot)
        })?;
        let cards = drag.kin(&self.previous_cards.borrow());
        let shifts = cards
            .iter()
            .position(|card| card.key == drag.key)
            .map(|index| {
                let heights: Vec<_> = cards
                    .iter()
                    .map(|card| f32::from(card.resting.size.height))
                    .collect();
                preview(&heights, index, drag.slot.unwrap_or(index))
            })
            .unwrap_or_default();
        Some(Layout {
            drag,
            order: cards.into_iter().map(|card| card.key).collect(),
            shifts,
            carried: f32::from(drag.lift(drag.pointer.y, scroll_now)),
        })
    }

    #[cfg(test)]
    pub(crate) fn lifted(&self) -> bool {
        self.drag.as_ref().is_some_and(Drag::floating)
    }

    #[cfg(test)]
    pub(crate) fn armed(&self) -> bool {
        self.drag
            .as_ref()
            .is_some_and(|drag| drag.dropped.is_none())
    }

    #[cfg(test)]
    pub(crate) fn settling(&self) -> bool {
        self.drag
            .as_ref()
            .is_some_and(|drag| drag.dropped.is_some())
    }

    #[cfg(test)]
    pub(crate) fn has_target(&self) -> bool {
        self.drag.as_ref().is_some_and(|drag| drag.target.is_some())
    }

    #[cfg(test)]
    pub(in crate::sidebar) fn target_key(&self) -> Option<Beside<Pick>> {
        self.drag.as_ref()?.target.clone()
    }
}

impl SheprdWindow {
    #[cfg(test)]
    pub(crate) fn test_lift_nested_tab(&mut self) {
        self.sidebar_nested_tab_reorder.drag = Some(Drag {
            key: Pick::Page(crate::browser::TabId::from(0)),
            workspace: String::new(),
            endpoint: 0,
            boot: None,
            origin: Point::default(),
            pointer: Point::default(),
            scroll_at_press: px(0.),
            lifted: true,
            slot: None,
            target: None,
            dropped: None,
            slides: RefCell::default(),
            _timer: Task::ready(()),
        });
    }

    /// Whether nested agent rows follow their tabs' order. A priority sort or
    /// a plugin's agent view intentionally owns its own ordering.
    pub(in crate::sidebar) fn agents_in_tab_order(
        &self,
        snapshot: Option<&ClientShellSnapshot>,
    ) -> bool {
        self.agent_sort == AgentSort::Grouped
            && snapshot.is_none_or(|snapshot| snapshot.agent_view_label.is_none())
    }

    /// Whether endpoint `endpoint`'s nested tab cards may be reordered now,
    /// checked when a press arms a drag and again when it drops.
    fn nested_tabs_reorderable(&self, endpoint: usize) -> bool {
        endpoint == self.selected_endpoint
            && self.config.show_agents
            && self.config.agents_placement == AgentsPlacement::Nested
            && self.menu.page.is_none()
            && self.agents_in_tab_order(self.live.snapshot.as_deref())
    }

    /// Whether `tab` is a live Herdr tab of `workspace` that can be moved.
    fn movable_herdr_tab(&self, tab: &str, workspace: &str) -> bool {
        self.live.status.is_connected()
            && self.live.supports_tab_move
            && self.live.snapshot.as_ref().is_some_and(|snapshot| {
                snapshot
                    .tabs
                    .iter()
                    .any(|t| t.tab_id == tab && t.workspace_id == workspace)
            })
    }

    /// Whether `tab` is a page of `workspace` on endpoint `endpoint`.
    fn workspace_page(
        &self,
        tab: crate::browser::TabId,
        workspace: &str,
        endpoint: usize,
        cx: &Context<Self>,
    ) -> bool {
        let scope = crate::browser::scope(&self.endpoints[endpoint]);
        cx.try_global::<Store>().is_some_and(|store| {
            store
                .get(tab)
                .is_some_and(|page| page.workspace_id == workspace && page.scope == scope)
        })
    }

    pub(in crate::sidebar) fn press_nested_tab(
        &mut self,
        key: Pick,
        workspace: &str,
        endpoint: usize,
        origin: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if !self.nested_tabs_reorderable(endpoint)
            || self.workspace_drag.is_some()
            || self.device_drag.is_some()
            || self.tab_drag.is_some()
        {
            return;
        }
        let boot = match &key {
            Pick::Herdr(tab) => {
                if !self.movable_herdr_tab(tab, workspace) {
                    return;
                }
                self.live
                    .snapshot
                    .as_ref()
                    .map(|snapshot| snapshot.boot_id.clone())
            }
            Pick::Page(tab) => {
                if !self.workspace_page(*tab, workspace, endpoint, cx) {
                    return;
                }
                None
            }
        };
        let count = self
            .sidebar_nested_tab_reorder
            .painted
            .borrow()
            .iter()
            .filter(|row| {
                row.endpoint == endpoint && row.workspace == workspace && row.key.same_kind(&key)
            })
            .map(|row| &row.key)
            .collect::<std::collections::HashSet<_>>()
            .len();
        if count < 2 {
            return;
        }
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LIFT_DELAY).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(drag) = this.sidebar_nested_tab_reorder.drag.as_mut() {
                    drag.lifted = true;
                    cx.notify();
                }
            });
        });
        self.sidebar_nested_tab_reorder.drag = Some(Drag {
            key,
            workspace: workspace.to_owned(),
            endpoint,
            boot,
            origin,
            pointer: origin,
            scroll_at_press: self.sidebar_scroll[0].offset().y,
            lifted: false,
            slot: None,
            target: None,
            dropped: None,
            slides: RefCell::default(),
            _timer: timer,
        });
    }

    /// Resolve the hovered row to a gap among visible tabs of the same kind.
    pub(in crate::sidebar) fn move_nested_tab_drag(
        &mut self,
        position: Point<Pixels>,
        held: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let scroll_now = self.sidebar_scroll[0].offset().y;
        let reorder = &mut self.sidebar_nested_tab_reorder;
        let Some(drag) = reorder.drag.as_mut().filter(|drag| drag.dropped.is_none()) else {
            return false;
        };
        if !held {
            let lifted = drag.lifted;
            reorder.drag = None;
            cx.notify();
            return lifted;
        }
        let moved = position - drag.origin;
        drag.pointer = position;
        if !drag.lifted && f32::from(moved.x.abs().max(moved.y.abs())) > LIFT_DISTANCE {
            drag.lifted = true;
        }
        if !drag.lifted {
            return false;
        }
        let inside = reorder.workspaces.borrow().iter().any(|card| {
            card.endpoint == drag.endpoint
                && card.workspace == drag.workspace
                && card.bounds.contains(&position)
        });
        let cards = drag.kin(&reorder.cards.borrow());
        let dragged = cards.iter().position(|card| card.key == drag.key);
        let slot = dragged
            .filter(|&index| inside && !cards[index].resting.contains(&position))
            .map(|dragged| {
                let spans: Vec<_> = cards
                    .iter()
                    .map(|card| {
                        Some((
                            f32::from(card.resting.top()),
                            f32::from(card.resting.bottom()),
                        ))
                    })
                    .collect();
                let card = cards[dragged].resting;
                let lift = f32::from(drag.lift(position.y, scroll_now));
                slot_for(
                    &spans,
                    dragged,
                    (
                        f32::from(card.top()) + lift,
                        f32::from(card.bottom()) + lift,
                    ),
                )
            });
        let kin: Vec<_> = cards.into_iter().map(|card| card.key).collect();
        drag.target = slot
            .zip(dragged)
            .and_then(|(slot, dragged)| landing(&kin, dragged, slot));
        drag.slot = slot;
        cx.notify();
        true
    }

    pub(in crate::sidebar) fn release_nested_tab_drag(
        &mut self,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> bool {
        // The OS may deliver a release at a new point without a final move.
        // Recheck the painted row so an old valid target cannot be dropped on.
        if self
            .sidebar_nested_tab_reorder
            .drag
            .as_ref()
            .is_some_and(Drag::floating)
        {
            self.move_nested_tab_drag(position, true, cx);
        }
        let Some(drag) = self
            .sidebar_nested_tab_reorder
            .drag
            .take_if(|drag| drag.dropped.is_none())
        else {
            return false;
        };
        if !drag.lifted {
            return false;
        }
        cx.notify();
        let Some(target) = drag.target.clone() else {
            return true;
        };
        let (Beside::Before(anchor) | Beside::After(anchor)) = &target;
        let visible = {
            let painted = self.sidebar_nested_tab_reorder.painted.borrow();
            [&drag.key, anchor].into_iter().all(|key| {
                painted.iter().any(|row| {
                    row.key == *key
                        && row.endpoint == drag.endpoint
                        && row.workspace == drag.workspace
                })
            })
        };
        if !visible || !self.nested_tabs_reorderable(drag.endpoint) {
            return true;
        }
        match drag.key.clone() {
            Pick::Herdr(tab) => {
                let beside = target.and_then(|anchor| match anchor {
                    Pick::Herdr(anchor) => Some(anchor),
                    Pick::Page(_) => None,
                });
                if let Some(beside) = beside {
                    self.send_nested_tab_move(drag, tab, beside, cx);
                }
            }
            Pick::Page(tab) => {
                let beside = target.and_then(|anchor| match anchor {
                    Pick::Page(anchor) => Some(anchor),
                    Pick::Herdr(_) => None,
                });
                if let Some(beside) = beside {
                    let (Beside::Before(anchor) | Beside::After(anchor)) = beside;
                    if [tab, anchor]
                        .into_iter()
                        .all(|id| self.workspace_page(id, &drag.workspace, drag.endpoint, cx))
                    {
                        Store::update(cx, |store| store.move_tab(tab, beside));
                    }
                }
            }
        }
        true
    }

    /// Sends a dropped Herdr tab's move and holds its preview until the
    /// daemon's new order arrives, or `SETTLE_TIMEOUT` passes without it.
    fn send_nested_tab_move(
        &mut self,
        mut drag: Drag,
        tab: String,
        beside: Beside<String>,
        cx: &mut Context<Self>,
    ) {
        let (Beside::Before(anchor) | Beside::After(anchor)) = &beside;
        if !self.movable_herdr_tab(&tab, &drag.workspace)
            || !self.movable_herdr_tab(anchor, &drag.workspace)
        {
            return;
        }
        let Some(snapshot) = self
            .live
            .snapshot
            .clone()
            .filter(|snapshot| drag.boot.as_ref() == Some(&snapshot.boot_id))
        else {
            return;
        };
        let Some(params) = tab_move(&snapshot, &tab, &beside) else {
            return;
        };
        let Some(handle) = self.endpoints[drag.endpoint].connection.handle.as_ref() else {
            return;
        };
        match handle.request(&snapshot.boot_id, Method::TabMove, params) {
            Ok(_) => {
                drag.dropped = Some(
                    workspace_tabs(&snapshot, &tab)
                        .into_iter()
                        .map(str::to_owned)
                        .collect(),
                );
                drag._timer = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(SETTLE_TIMEOUT).await;
                    let _ = this.update(cx, |this, cx| {
                        this.sidebar_nested_tab_reorder.drag = None;
                        cx.notify();
                    });
                });
                self.sidebar_nested_tab_reorder.drag = Some(drag);
            }
            Err(error) => {
                self.local_error = Some(fl!(
                    "window-input-tab-move-failed",
                    error = error.localize()
                ));
            }
        }
    }

    /// Drops a lifted tab where it came from. Returns whether one was lifted.
    pub(crate) fn cancel_nested_tab_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self
            .sidebar_nested_tab_reorder
            .drag
            .take_if(|drag| drag.dropped.is_none())
        else {
            return false;
        };
        cx.notify();
        drag.lifted
    }
}
