//! Drawing the tour over the window, and the window's side of it: opening,
//! closing, the offer on a first run, and the keys it takes.
use super::{Chapter, Chrome, Offer, Spot, Stage, Text, content};
use crate::{
    SheprdWindow,
    config::{Theme, corners, mix},
    core_terminals::recent::RecentCorePane,
    direction::Logical,
    i18n::fl,
};
use gpui::{prelude::*, *};
use std::{cell::Cell, rc::Rc};

/// The deck's size, which shrinks to fit a small window.
const DECK_WIDTH: f32 = 640.;
const DECK_HEIGHT: f32 = 380.;
const LIST_WIDTH: f32 = 190.;
/// The interface text size the deck's sizes are drawn for.
const BASE_TEXT: f32 = 12.;
const BUBBLE_WIDTH: f32 = 300.;
/// Room left between the lit area and its bubble, and around the window.
const GAP: f32 = 12.;

fn alpha(color: u32, a: f32) -> Rgba {
    Rgba { a, ..rgb(color) }
}

fn icon(path: &'static str, size: f32, color: u32) -> Svg {
    svg()
        .flex_none()
        .size(px(size))
        .path(path)
        .text_color(rgb(color))
}

fn button(theme: &Theme, id: &'static str, label: String, primary: bool) -> Stateful<Div> {
    let hover = if primary {
        mix(theme.primary(), theme.foreground, 15)
    } else {
        theme.active
    };
    div()
        .id(id)
        .debug_selector(move || format!("tour-{id}"))
        .flex_none()
        .px(px(12.))
        .py(px(5.))
        .rounded(px(corners::CONTROL))
        .cursor_pointer()
        .map(|el| {
            if primary {
                el.bg(rgb(theme.primary()))
                    .text_color(rgb(theme.text_on(theme.primary())))
            } else {
                el.border_1().border_color(rgb(theme.active))
            }
        })
        .hover(move |style| style.bg(rgb(hover)))
        .child(label)
}

fn link(theme: &Theme, id: &'static str, label: String) -> Stateful<Div> {
    let hover = theme.foreground;
    div()
        .id(id)
        .debug_selector(move || format!("tour-{id}"))
        .flex_none()
        .cursor_pointer()
        .text_color(rgb(theme.muted))
        .hover(move |style| style.text_color(rgb(hover)))
        .child(label)
}

/// One dot per chapter, the shown one drawn long.
fn dots(theme: &Theme, current: usize) -> Div {
    div()
        .row()
        .gap(px(5.))
        .children((0..Chapter::ALL.len()).map(|i| {
            div()
                .h(px(6.))
                .w(px(if i == current { 16. } else { 6. }))
                .rounded_full()
                .bg(rgb(if i <= current {
                    theme.primary()
                } else {
                    theme.active
                }))
        }))
}

/// Records where the element it is placed in was laid out, for the
/// spotlight. It takes no room and no pointer.
pub(crate) fn probe(cell: &Rc<Cell<Option<Bounds<Pixels>>>>) -> impl IntoElement {
    let cell = cell.clone();
    canvas(move |bounds, _, _| cell.set(Some(bounds)), |_, _, _, _| {})
        .absolute()
        .size_full()
}

/// Like [`probe`], for parts drawn more than once a frame, such as a tab
/// strip per group: the cell grows to hold every one.
pub(crate) fn probe_union(cell: &Rc<Cell<Option<Bounds<Pixels>>>>) -> impl IntoElement {
    let cell = cell.clone();
    canvas(
        move |bounds, _, _| {
            cell.set(Some(match cell.get() {
                Some(drawn) => drawn.union(&bounds),
                None => bounds,
            }));
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

/// Where the bubble sits beside `lit` in a `viewport`-sized window: past
/// the lit area's end when there is room, else above or below it.
pub(crate) fn bubble_origin(
    lit: Bounds<Pixels>,
    viewport: Size<Pixels>,
    bubble: Size<Pixels>,
) -> Point<Pixels> {
    let (gap, width, height) = (px(GAP), bubble.width, bubble.height);
    let clamp_x = |x: Pixels| x.min(viewport.width - width - gap).max(gap);
    let clamp_y = |y: Pixels| y.min(viewport.height - height - gap).max(gap);
    if lit.size.width < viewport.width / 2. {
        let after = lit.right() + gap;
        if after + width + gap <= viewport.width {
            return point(after, clamp_y(lit.top() + px(24.)));
        }
        let before = lit.left() - gap - width;
        if before >= gap {
            return point(before, clamp_y(lit.top() + px(24.)));
        }
    }
    let x = clamp_x(lit.left() + px(24.));
    if lit.top() > viewport.height / 2. {
        point(x, clamp_y(lit.top() - gap - height))
    } else {
        point(x, clamp_y(lit.bottom() + gap))
    }
}

impl SheprdWindow {
    /// Opens the tour at `chapter` over this window. A menu open in it
    /// closes first, as the tour covers the whole window.
    pub(crate) fn open_tour(
        &mut self,
        chapter: Chapter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // The tour stays off until enabled under Settings > Labs. An agent's
        // card, such as a secret prompt, is never covered: the tour waits
        // until it is answered.
        if !self.config.features.onboarding_tour
            || self.hosted
            || self.agent_interaction_shown(window, cx)
        {
            return false;
        }
        if self.menu.page.is_some() {
            self.dismiss_menu(window, cx);
            if self.menu.page.is_some() {
                return false;
            }
        }
        // What holds the keyboard now gets it back when the tour closes.
        if !self.tour.is_open() {
            self.tour.return_focus = window.focused(cx).filter(|focus| *focus != self.tour.focus);
        }
        // However it opens, it was seen: the first-run offer is spent.
        if let Some(save) = Offer::take(cx) {
            save.detach();
        }
        self.tour.open(chapter);
        window.focus(&self.tour.focus, cx);
        cx.notify();
        true
    }

    /// Whether the tour draws over the window this frame, fading out
    /// included. Native pages hide (on Windows and Linux X11) or refuse drops
    /// (on macOS) meanwhile.
    pub(crate) fn tour_drawn(&self) -> bool {
        !self.hosted && !self.tour.held && self.menu.page.is_none() && self.tour.stage().is_some()
    }

    /// Whether the tour steps aside this frame: behind a menu, which takes
    /// the window until it closes, or an agent's card, which it never covers.
    fn tour_held(&self, window: &Window, cx: &App) -> bool {
        self.hosted || self.menu.page.is_some() || self.agent_interaction_shown(window, cx)
    }

    pub(crate) fn close_tour(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tour.close();
        self.return_tour_focus(window, cx);
        cx.notify();
    }

    /// Gives the keyboard back as the tour closes: to what held it when the
    /// tour opened, else to the pane in front. The window's own handle alone
    /// is not enough: a Herdr 2 tab or shell keeps its own, and on a first
    /// run the tour opens before that pane ever had the keyboard.
    fn return_tour_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let held = self
            .tour
            .return_focus
            .take()
            .filter(|focus| *focus != self.focus);
        if let Some(focus) = held {
            window.focus(&focus, cx);
            return;
        }
        window.focus(&self.focus, cx);
        match self.recent_core_focus(None, cx) {
            Some(RecentCorePane::Tab { tab, .. }) => {
                self.focus_core_terminal(tab, window, cx);
            }
            Some(RecentCorePane::Shell { .. }) => {
                if let Some(view) = self.core_fallback_view() {
                    window.focus(&view.read(cx).focus_handle().clone(), cx);
                }
            }
            None => {}
        }
    }

    /// Offers the tour on a new install's first run, once a window is ready
    /// for it, then keeps the keyboard in an open tour: it covers the window,
    /// so nothing under it should take typing. Runs every tick.
    pub(crate) fn tick_tour(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.config.features.onboarding_tour {
            if self.tour_held(window, cx) {
                if self.tour.stage().is_some() {
                    self.tour.drop_hidden();
                    cx.notify();
                }
            } else if self.tour.is_open() {
                self.close_tour(window, cx);
            }
            return;
        }
        if self.tour_held(window, cx) {
            return;
        }
        if self.tour.is_open() {
            if !self.tour.focus.is_focused(window) {
                window.focus(&self.tour.focus, cx);
            }
            return;
        }
        if !self.active || self.tour.stage().is_some() {
            return;
        }
        if cx.try_global::<Offer>().is_some_and(Offer::pending) {
            self.open_tour(Chapter::Welcome, window, cx);
        }
    }

    fn tour_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        // The app's own shortcuts, such as Quit, still work.
        if keystroke.modifiers.platform || keystroke.modifiers.control {
            return;
        }
        let rtl = crate::direction::is_rtl();
        match (keystroke.key.as_str(), self.tour.stage()) {
            ("escape", Some(Stage::Spot(..))) => self.tour.back(),
            ("escape", _) => return self.close_tour(window, cx),
            ("enter" | "space", Some(Stage::Deck(chapter)))
                if keystroke.modifiers.shift && self.spot_shown(chapter).is_some() =>
            {
                self.tour.show_me();
            }
            // Show me with nothing drawn to show: the deck stays.
            ("enter" | "space", Some(Stage::Deck(_))) if keystroke.modifiers.shift => {}
            ("enter" | "space", _) => self.tour.next(),
            ("right", _) if !rtl => self.tour.next(),
            ("left", _) if rtl => self.tour.next(),
            ("left" | "right", _) => self.tour.back(),
            _ => {}
        }
        cx.stop_propagation();
        if !self.tour.is_open() {
            self.return_tour_focus(window, cx);
        }
        cx.notify();
    }

    /// Where `stage` lights the window, if it is a spot whose part is drawn.
    fn tour_lit(&self, stage: Stage) -> Option<Bounds<Pixels>> {
        match stage {
            Stage::Spot(_, spot) => self.tour_chrome()?.area(spot),
            Stage::Deck(_) => None,
        }
    }

    /// Whether `stage` draws a bubble the last frame did not measure, which
    /// is placed from an estimate and again once the next frame knows its
    /// size. Only a lit spot draws one: a spot whose part is hidden shows
    /// the deck, with nothing to measure and no frame to wait for.
    pub(super) fn bubble_unmeasured(&self, stage: Stage) -> bool {
        self.tour_lit(stage).is_some() && self.tour.anchors.bubble.get().is_none()
    }

    /// The part of the window `chapter` points at, while it is drawn: what
    /// Show me, by button or Shift-Enter, can light.
    fn spot_shown(&self, chapter: Chapter) -> Option<Spot> {
        let spot = Spot::of(chapter)?;
        self.tour_chrome()?.area(spot).map(|_| spot)
    }

    pub(super) fn tour_chrome(&self) -> Option<Chrome> {
        let zen = self.zen_layout();
        Some(Chrome {
            body: self.tour.anchors.body.get()?,
            column: self.tour.anchors.column.get()?,
            activity_bar: self.activity_bar_leads(),
            tabs: self.tour.anchors.tabs_drawn(),
            status_bar: (self.status_bar_visible && !zen).then(|| self.status_bar_height()),
        })
    }

    /// The tour over the window, while it shows. A menu that opens over it
    /// takes the window until it closes; the tour waits behind it.
    pub(crate) fn render_tour(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.tour.held = self.tour_held(window, cx);
        if self.tour.held {
            return None;
        }
        let shown = self.tour.shown();
        let stage = self.tour.stage()?;
        let viewport = window.viewport_size();
        let lit = self.tour_lit(stage);
        if self.tour.moving() || self.bubble_unmeasured(stage) {
            window.request_animation_frame();
        }
        let root = div()
            .id("tour")
            .debug_selector(|| "tour".into())
            .absolute()
            .inset_0()
            .occlude()
            .track_focus(&self.tour.focus)
            .on_key_down(cx.listener(Self::tour_key))
            .text_color(rgb(self.theme.foreground))
            .opacity(shown);
        Some(match (stage, lit) {
            (Stage::Spot(chapter, spot), Some(lit)) => root
                .children(self.render_spot(chapter, spot, lit, viewport, cx))
                .into_any_element(),
            // A part that is hidden now, such as a sidebar toggled off,
            // leaves the deck at its chapter.
            (stage, _) => root
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(alpha(self.theme.background, 0.74)),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .pt(px(8. * (1. - shown)))
                        .child(self.render_deck(stage.chapter(), viewport, cx)),
                )
                .into_any_element(),
        })
    }

    fn render_deck(
        &self,
        current: Chapter,
        viewport: Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let size_ui = self.config.ui.size;
        let small = px(size_ui - 1.5);
        let scale = (size_ui / BASE_TEXT).max(1.);
        let text = Text::chapter(current);
        let step = current.index();
        let last = step + 1 == Chapter::ALL.len();
        let list = div()
            .id("tour-chapters")
            .debug_selector(|| "tour-chapters".into())
            .flex_none()
            .w(px(LIST_WIDTH * scale))
            .h_full()
            .overflow_y_scroll()
            .p(px(12.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .bg(rgb(theme.background))
            .child(
                div()
                    .px(px(8.))
                    .pb(px(8.))
                    .text_size(small)
                    .text_color(rgb(theme.muted))
                    .child(fl!("tour-heading")),
            )
            .children(Chapter::ALL.iter().enumerate().map(|(i, chapter)| {
                let chapter = *chapter;
                let here = i == step;
                let done = i < step;
                let hover = theme.surface;
                div()
                    .id(("tour-chapter", i))
                    .debug_selector(move || format!("tour-chapter-{}", chapter.name()))
                    .px(px(8.))
                    .py(px(5.))
                    .rounded(px(corners::SMALL))
                    .row()
                    .items_center()
                    .gap(px(8.))
                    .cursor_pointer()
                    .hover(move |style| style.bg(rgb(hover)))
                    .when(here, |el| el.bg(rgb(theme.primary_wash())))
                    .text_color(rgb(if here || done {
                        theme.foreground
                    } else {
                        theme.muted
                    }))
                    .child(if done {
                        icon("icons/check.svg", 13., theme.ink(theme.palette[2]))
                    } else {
                        icon(
                            content::icon(chapter),
                            13.,
                            if here { theme.foreground } else { theme.muted },
                        )
                    })
                    .child(Text::chapter(chapter).name)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tour.go_to(chapter);
                        cx.notify();
                    }))
            }));
        let show_me = self.spot_shown(current);
        let page = div()
            .flex_1()
            .min_w_0()
            .p(px(20.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .row()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .text_size(small)
                            .text_color(rgb(theme.muted))
                            .child(fl!(
                                "tour-step",
                                step = step + 1,
                                count = Chapter::ALL.len()
                            )),
                    )
                    .child(link(theme, "skip", fl!("tour-skip")).on_click(cx.listener(
                        |this, _, window, cx| {
                            this.close_tour(window, cx);
                        },
                    ))),
            )
            .child(
                // Larger text than the deck holds scrolls here, under a
                // header and over a footer that stay in view.
                div()
                    .id("tour-page")
                    .debug_selector(|| "tour-page".into())
                    .track_scroll(&self.tour.page)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        div()
                            .size(px(52.))
                            .flex_none()
                            .rounded(px(corners::PANEL))
                            .bg(rgb(theme.primary_wash()))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(content::icon(current), 26., theme.primary())),
                    )
                    .child(
                        div()
                            .debug_selector(|| "tour-title".into())
                            .text_size(px(size_ui + 6.))
                            .line_height(px((size_ui + 6.) * 1.3))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(text.title),
                    )
                    .child(div().text_color(rgb(theme.subtext())).child(text.body))
                    .child(
                        div()
                            .px(px(12.))
                            .py(px(8.))
                            .rounded(px(corners::CONTROL))
                            .bg(rgb(theme.background))
                            .text_size(small)
                            .text_color(rgb(theme.subtext()))
                            .child(text.hint),
                    ),
            )
            .child(
                // Wraps its buttons onto another line rather than clip them.
                div()
                    .debug_selector(|| "tour-footer".into())
                    .flex_none()
                    .row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .child(dots(theme, step))
                    .child(div().flex_1())
                    .when_some(show_me, |row, _| {
                        row.child(
                            button(theme, "show-me", fl!("tour-show-me"), false).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.tour.show_me();
                                    cx.notify();
                                }),
                            ),
                        )
                    })
                    .when(step > 0, |row| {
                        row.child(button(theme, "back", fl!("tour-back"), false).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.tour.back();
                                cx.notify();
                            }),
                        ))
                    })
                    .child(
                        button(
                            theme,
                            "next",
                            if last {
                                fl!("tour-finish")
                            } else {
                                fl!("tour-next")
                            },
                            true,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.tour.next();
                            if !this.tour.is_open() {
                                this.return_tour_focus(window, cx);
                            }
                            cx.notify();
                        })),
                    ),
            );
        // The deck grows with the interface text; the chapter list gives way
        // first in a narrow window.
        let narrow = viewport.width < px((DECK_WIDTH - LIST_WIDTH) * scale + 2. * GAP + 160.);
        div()
            .id("tour-deck")
            .debug_selector(|| "tour-deck".into())
            .role(Role::Dialog)
            .aria_label(fl!("tour-deck-label"))
            .w(px(DECK_WIDTH * scale)
                .min(viewport.width - px(2. * GAP))
                .max(px(0.)))
            .h(px(DECK_HEIGHT * scale)
                .min(viewport.height - px(2. * GAP))
                .max(px(0.)))
            .row()
            .overflow_hidden()
            .rounded(px(corners::PANEL))
            .bg(rgb(theme.surface))
            .border_1()
            .border_color(rgb(theme.active))
            .shadow_lg()
            .when(!narrow, |deck| deck.child(list))
            .child(page)
    }

    fn render_spot(
        &self,
        chapter: Chapter,
        spot: Spot,
        lit: Bounds<Pixels>,
        viewport: Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = &self.theme;
        let veil = alpha(theme.background, 0.78);
        let text = Text::spot(spot);
        // The bubble grows with the interface text, within the window; its
        // height is what the last frame measured, else an estimate.
        let scale = (self.config.ui.size / BASE_TEXT).max(1.);
        let room = size(
            (viewport.width - px(2. * GAP)).max(px(0.)),
            (viewport.height - px(2. * GAP)).max(px(0.)),
        );
        let width = px(BUBBLE_WIDTH * scale).min(room.width);
        let height = self
            .tour
            .anchors
            .bubble
            .get()
            .map_or(px(150. * scale), |drawn| drawn.size.height)
            .min(room.height);
        let origin = bubble_origin(lit, viewport, size(width, height));
        let pane = |left: Pixels, top: Pixels, width: Pixels, height: Pixels| {
            div()
                .absolute()
                .left(left)
                .top(top)
                .w(width.max(px(0.)))
                .h(height.max(px(0.)))
                .bg(veil)
                .into_any_element()
        };
        let bubble = div()
            .id("tour-bubble")
            .debug_selector(|| "tour-bubble".into())
            .role(Role::Dialog)
            .aria_label(fl!("tour-spot-label"))
            .absolute()
            .left(origin.x)
            .top(origin.y)
            .w(width)
            .max_h(room.height)
            .p(px(12.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(probe(&self.tour.anchors.bubble))
            .rounded(px(corners::PANEL))
            .bg(rgb(theme.surface))
            .border_1()
            .border_color(rgb(theme.primary()))
            .shadow_lg()
            .child(
                // Text taller than the window scrolls; the buttons stay.
                div()
                    .id("tour-bubble-text")
                    .debug_selector(|| "tour-bubble-text".into())
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .debug_selector(|| "tour-bubble-title".into())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(text.title),
                    )
                    .child(div().text_color(rgb(theme.subtext())).child(text.body)),
            )
            .child(
                div()
                    .debug_selector(|| "tour-bubble-footer".into())
                    .flex_none()
                    .pt(px(4.))
                    .row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(self.config.ui.size - 1.5))
                            .text_color(rgb(theme.muted))
                            .child(Text::chapter(chapter).name),
                    )
                    .child(link(theme, "end", fl!("tour-end")).on_click(cx.listener(
                        |this, _, window, cx| {
                            this.close_tour(window, cx);
                        },
                    )))
                    .child(
                        button(theme, "continue", fl!("tour-continue"), true).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.tour.next();
                                cx.notify();
                            }),
                        ),
                    ),
            );
        vec![
            // Four panes of veil around the lit area, which stays clear.
            pane(px(0.), px(0.), viewport.width, lit.top()),
            pane(
                px(0.),
                lit.bottom(),
                viewport.width,
                viewport.height - lit.bottom(),
            ),
            pane(px(0.), lit.top(), lit.left(), lit.size.height),
            pane(
                lit.right(),
                lit.top(),
                viewport.width - lit.right(),
                lit.size.height,
            ),
            div()
                .debug_selector(|| "tour-ring".into())
                .absolute()
                .left(lit.left() + px(1.))
                .top(lit.top() + px(1.))
                .w((lit.size.width - px(2.)).max(px(0.)))
                .h((lit.size.height - px(2.)).max(px(0.)))
                .rounded(px(corners::SMALL))
                .border_2()
                .border_color(rgb(theme.primary()))
                .into_any_element(),
            bubble.into_any_element(),
        ]
    }
}
