//! Reorder a workspace's tabs by dragging their nested agent rows. The rows
//! are handles for tabs; the daemon or browser store remains the order owner.

use crate::{
    SheprdWindow,
    browser::{Store, TabId},
    config::AgentsPlacement,
    i18n::Localize,
    preferences::AgentSort,
    reorder::{Beside, LIFT_DELAY, LIFT_DISTANCE, SLIDE, Slide, preview, slot_for},
    sidebar::Listed,
};
use gpui::{Bounds, Context, IntoElement, Pixels, Point, Task, canvas, prelude::*, px};
use sheprd_client::Method;
use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Instant};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::sidebar) enum TabKey {
    Herdr(String),
    Core(TabId),
}

impl TabKey {
    pub(in crate::sidebar) fn of(agent: &Listed<'_>) -> Option<Self> {
        match agent {
            Listed::Herdr1 { agent, .. } => Some(Self::Herdr(agent.tab_id.clone())),
            Listed::Core(core) => core
                .agent
                .tab
                .parse::<u64>()
                .ok()
                .map(|id| Self::Core(id.into())),
        }
    }

    fn same_kind(&self, other: &Self) -> bool {
        matches!(
            (self, other),
            (Self::Herdr(_), Self::Herdr(_)) | (Self::Core(_), Self::Core(_))
        )
    }
}

#[derive(Clone)]
pub(in crate::sidebar) struct Painted {
    pub(in crate::sidebar) key: TabKey,
    pub(in crate::sidebar) workspace: String,
    pub(in crate::sidebar) endpoint: usize,
}

#[derive(Clone)]
pub(in crate::sidebar) struct CardPaint {
    pub(in crate::sidebar) key: TabKey,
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
    key: TabKey,
    workspace: String,
    endpoint: usize,
    boot: Option<String>,
    origin: Point<Pixels>,
    pointer: Point<Pixels>,
    scroll_at_press: Pixels,
    lifted: bool,
    slot: Option<usize>,
    target: Option<Beside<TabKey>>,
    slides: RefCell<HashMap<TabKey, Slide>>,
    _timer: Task<()>,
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

    /// The displacement, carried state, insertion side and animation state
    /// of one whole tab card. The painter records resting bounds separately.
    pub(in crate::sidebar) fn visual(
        &self,
        key: &TabKey,
        workspace: &str,
        endpoint: usize,
        now: Instant,
        scroll_now: Pixels,
    ) -> (Pixels, bool, Option<bool>, bool) {
        let Some(drag) = self
            .drag
            .as_ref()
            .filter(|drag| drag.lifted && drag.workspace == workspace && drag.endpoint == endpoint)
        else {
            return (px(0.), false, None, false);
        };
        let mut cards: Vec<_> = self
            .previous_cards
            .borrow()
            .iter()
            .filter(|card| {
                card.endpoint == endpoint
                    && card.workspace == workspace
                    && card.key.same_kind(&drag.key)
            })
            .cloned()
            .collect();
        cards.sort_by(|a, b| f32::from(a.resting.top()).total_cmp(&f32::from(b.resting.top())));
        let dragged = cards.iter().position(|card| card.key == drag.key);
        let shifts = dragged.map(|index| {
            let heights: Vec<_> = cards
                .iter()
                .map(|card| f32::from(card.resting.size.height))
                .collect();
            preview(&heights, index, drag.slot.unwrap_or(index))
        });
        let desired = if *key == drag.key {
            f32::from(drag.pointer.y - drag.origin.y - (scroll_now - drag.scroll_at_press))
        } else {
            cards
                .iter()
                .position(|card| &card.key == key)
                .and_then(|index| shifts.as_ref().and_then(|shifts| shifts.get(index)))
                .copied()
                .unwrap_or(0.)
        };
        let (shift, moving) = if *key == drag.key {
            (desired, false)
        } else {
            let mut slides = drag.slides.borrow_mut();
            let slide = slides.entry(key.clone()).or_insert(Slide {
                from: 0.,
                to: 0.,
                start: now,
            });
            *slide = slide.toward(desired, now, SLIDE);
            (slide.at(now, SLIDE), slide.progress(now, SLIDE) < 1.)
        };
        let side = drag.target.as_ref().and_then(|target| match target {
            Beside::Before(anchor) if anchor == key => Some(true),
            Beside::After(anchor) if anchor == key => Some(false),
            _ => None,
        });
        (px(shift), *key == drag.key, side, moving)
    }

    #[cfg(test)]
    pub(crate) fn lifted(&self) -> bool {
        self.drag.as_ref().is_some_and(|drag| drag.lifted)
    }

    #[cfg(test)]
    pub(crate) fn armed(&self) -> bool {
        self.drag.is_some()
    }

    #[cfg(test)]
    pub(crate) fn has_target(&self) -> bool {
        self.drag.as_ref().is_some_and(|drag| drag.target.is_some())
    }

    #[cfg(test)]
    pub(in crate::sidebar) fn target_key(&self) -> Option<Beside<TabKey>> {
        self.drag.as_ref()?.target.clone()
    }
}

impl SheprdWindow {
    #[cfg(test)]
    pub(crate) fn test_lift_nested_tab(&mut self) {
        self.sidebar_nested_tab_reorder.drag = Some(Drag {
            key: TabKey::Core(TabId::from(0)),
            workspace: String::new(),
            endpoint: 0,
            boot: None,
            origin: Point::default(),
            pointer: Point::default(),
            scroll_at_press: px(0.),
            lifted: true,
            slot: None,
            target: None,
            slides: RefCell::default(),
            _timer: Task::ready(()),
        });
    }

    /// Only the ordinary nested workspace list has tab-ordered rows. A
    /// priority or plugin view intentionally owns its own agent ordering.
    pub(in crate::sidebar) fn press_nested_tab(
        &mut self,
        key: TabKey,
        workspace: &str,
        endpoint: usize,
        origin: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if endpoint != self.selected_endpoint
            || !self.config.show_agents
            || self.config.agents_placement != AgentsPlacement::Nested
            || self.agent_sort != AgentSort::Grouped
            || self.menu.page.is_some()
            || self.workspace_drag.is_some()
            || self.device_drag.is_some()
            || self.tab_drag.is_some()
            || self
                .live
                .snapshot
                .as_ref()
                .is_some_and(|s| s.agent_view_label.is_some())
        {
            return;
        }
        let boot = match &key {
            TabKey::Herdr(tab) => {
                let Some(snapshot) = self.live.snapshot.as_ref().filter(|s| {
                    self.live.status.is_connected()
                        && self.live.supports_tab_move
                        && s.tabs
                            .iter()
                            .any(|t| t.tab_id == *tab && t.workspace_id == workspace)
                }) else {
                    return;
                };
                Some(snapshot.boot_id.clone())
            }
            TabKey::Core(tab) => {
                let Some(store) = cx.try_global::<Store>() else {
                    return;
                };
                let Some(page) = store.get(*tab) else { return };
                if page.workspace_id != workspace
                    || page.scope != crate::browser::scope(&self.endpoints[endpoint])
                {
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
        let Some(drag) = self.sidebar_nested_tab_reorder.drag.as_mut() else {
            return false;
        };
        if !held {
            let lifted = drag.lifted;
            self.sidebar_nested_tab_reorder.drag = None;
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
        let inside = self
            .sidebar_nested_tab_reorder
            .workspaces
            .borrow()
            .iter()
            .any(|card| {
                card.endpoint == drag.endpoint
                    && card.workspace == drag.workspace
                    && card.bounds.contains(&position)
            });
        let mut cards: Vec<_> = self
            .sidebar_nested_tab_reorder
            .cards
            .borrow()
            .iter()
            .filter(|card| {
                card.endpoint == drag.endpoint
                    && card.workspace == drag.workspace
                    && card.key.same_kind(&drag.key)
            })
            .cloned()
            .collect();
        cards.sort_by(|a, b| f32::from(a.resting.top()).total_cmp(&f32::from(b.resting.top())));
        let dragged = cards.iter().position(|card| card.key == drag.key);
        let slot =
            if inside && !dragged.is_some_and(|index| cards[index].resting.contains(&position)) {
                dragged.map(|dragged| {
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
                    let lift = f32::from(
                        position.y
                            - drag.origin.y
                            - (self.sidebar_scroll[0].offset().y - drag.scroll_at_press),
                    );
                    slot_for(
                        &spans,
                        dragged,
                        (
                            f32::from(card.top()) + lift,
                            f32::from(card.bottom()) + lift,
                        ),
                    )
                })
            } else {
                None
            };
        drag.target = slot.and_then(|slot| {
            let dragged = dragged?;
            if slot == dragged || slot == dragged + 1 {
                return None;
            }
            match cards.get(slot) {
                Some(card) => Some(Beside::Before(card.key.clone())),
                None => cards.last().map(|card| Beside::After(card.key.clone())),
            }
        });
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
            .is_some_and(|drag| drag.lifted)
        {
            self.move_nested_tab_drag(position, true, cx);
        }
        let Some(drag) = self.sidebar_nested_tab_reorder.drag.take() else {
            return false;
        };
        if !drag.lifted {
            return false;
        }
        let Some(target) = drag.target else {
            cx.notify();
            return true;
        };
        let (Beside::Before(anchor) | Beside::After(anchor)) = &target;
        let anchor = anchor.clone();
        let valid_view = drag.endpoint == self.selected_endpoint
            && self.config.show_agents
            && self.config.agents_placement == AgentsPlacement::Nested
            && self.agent_sort == AgentSort::Grouped
            && self.menu.page.is_none()
            && self
                .live
                .snapshot
                .as_ref()
                .is_none_or(|snapshot| snapshot.agent_view_label.is_none());
        let painted = self.sidebar_nested_tab_reorder.painted.borrow();
        let visible = [drag.key.clone(), anchor.clone()].into_iter().all(|key| {
            painted.iter().any(|row| {
                row.key == key && row.endpoint == drag.endpoint && row.workspace == drag.workspace
            })
        });
        drop(painted);
        if !valid_view || !visible {
            cx.notify();
            return true;
        }
        match (drag.key, anchor) {
            (TabKey::Herdr(tab), TabKey::Herdr(anchor)) => {
                let Some(snapshot) = self.live.snapshot.as_ref().filter(|snapshot| {
                    drag.boot.as_ref() == Some(&snapshot.boot_id)
                        && self.live.status.is_connected()
                        && self.live.supports_tab_move
                        && snapshot
                            .tabs
                            .iter()
                            .any(|t| t.tab_id == tab && t.workspace_id == drag.workspace)
                        && snapshot
                            .tabs
                            .iter()
                            .any(|t| t.tab_id == anchor && t.workspace_id == drag.workspace)
                }) else {
                    cx.notify();
                    return true;
                };
                let Some(beside) = target.and_then(|key| match key {
                    TabKey::Herdr(id) => Some(id),
                    _ => None,
                }) else {
                    return true;
                };
                if let Some(params) = crate::window::tab_drag::tab_move(snapshot, &tab, &beside)
                    && let Some(handle) = self.endpoints[drag.endpoint].connection.handle.as_ref()
                    && let Err(error) = handle.request(&snapshot.boot_id, Method::TabMove, params)
                {
                    self.local_error = Some(crate::i18n::fl!(
                        "window-input-tab-move-failed",
                        error = error.localize()
                    ));
                }
            }
            (TabKey::Core(tab), TabKey::Core(anchor)) => {
                let scope = crate::browser::scope(&self.endpoints[drag.endpoint]);
                let valid = cx.try_global::<Store>().is_some_and(|store| {
                    [tab, anchor].into_iter().all(|id| {
                        store.get(id).is_some_and(|item| {
                            item.workspace_id == drag.workspace && item.scope == scope
                        })
                    })
                });
                let Some(beside) = target.and_then(|key| match key {
                    TabKey::Core(id) => Some(id),
                    _ => None,
                }) else {
                    return true;
                };
                if valid && Store::update(cx, |store| store.move_tab(tab, beside)) {
                    cx.notify();
                }
            }
            _ => {}
        }
        cx.notify();
        true
    }

    pub(crate) fn cancel_nested_tab_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.sidebar_nested_tab_reorder.drag.take() else {
            return false;
        };
        let lifted = drag.lifted;
        cx.notify();
        lifted
    }
}
