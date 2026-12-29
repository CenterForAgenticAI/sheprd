//! The rail's Board tab: the chats this one started, along a line of time.
//! What was merged joins the line above Now; what is open branches off it,
//! a lane each; what the plan still holds waits on the dotted line below.
//! Over it all, the pull request the chat itself is on.
// i18n: migrated

use crate::{
    SheprdWindow,
    chat::{
        chats::ChatPane,
        rail_tabs::Front,
        team::{Member, Standing, worked_on},
        view::team::color,
    },
    config::corners,
    i18n::fl,
    notifications::safe_text,
    pull_request::tone_color,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::PlanStatus;

/// The distance between two lanes, and from the edge to the line of time.
const LANE: f32 = 12.;
const EDGE: f32 = 6.;
/// Lanes kept apart; the chats beyond them share the innermost one.
const LANES: usize = 6;
/// How far down its row a chat's mark sits, level with its title.
const MARK: f32 = 21.;
const DOT: f32 = 4.;
/// How tall the Now line is, which the lanes fan out over.
const NOW: f32 = 34.;
/// Steps of the plan listed.
const PLANNED: usize = 8;

/// One row's part of the graph.
#[derive(Clone, Default)]
struct Track {
    /// Lanes running through the row: how far out, and their color.
    through: Vec<(usize, u32)>,
    kind: Kind,
}

#[derive(Clone, Copy, Default)]
enum Kind {
    /// Off the line and back onto it.
    Merged(u32),
    /// Where the open lanes leave the line, in `u32`'s color.
    Now(u32),
    /// The end of a lane, that far out.
    Open(usize, u32),
    /// On the line, not begun; whether it is the last.
    Planned(bool),
    #[default]
    None,
}

/// How far out the lane of open chat `index` of `count` runs: the first is
/// the outermost, so no lane crosses another.
fn lane(index: usize, count: usize) -> usize {
    count.min(LANES).saturating_sub(index).max(1)
}

fn gutter(count: usize) -> f32 {
    EDGE + LANE * count.clamp(1, LANES) as f32 + DOT + 6.
}

impl SheprdWindow {
    /// The Board's chip, once the chat has started others. It counts the
    /// open ones, and is marked while one asks.
    pub(super) fn render_chat_rail_board_chip(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let team = self.chat_team(chat, cx);
        if team.is_empty() {
            return None;
        }
        let theme = &self.theme;
        let open = team
            .iter()
            .filter(|member| member.standing != Standing::Merged)
            .count();
        let ink = if team
            .first()
            .is_some_and(|first| first.standing == Standing::Asks)
        {
            color(Standing::Asks, theme)
        } else {
            theme.muted
        };
        let pane = chat.target.pane_id.clone();
        let front = chat.rail_state.tabs.front == Front::Board;
        Some(
            self.rail_tab_chip("chat-rail-tab-board", front, cx)
                .child(fl!("chat-board-title"))
                .when(open > 0, |chip| {
                    chip.child(super::chat_rail_badge(
                        open.to_string(),
                        rgb(ink),
                        self.chat_small_text() * 0.9,
                    ))
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.show_chat_board(&pane, cx);
                })),
        )
    }

    pub(super) fn render_chat_rail_board(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let team = self.chat_team(chat, cx);
        if team.is_empty() {
            return None;
        }
        let theme = &self.theme;
        let small = self.chat_small_text();
        let (merged, open): (Vec<_>, Vec<_>) = team
            .iter()
            .partition(|member| member.standing == Standing::Merged);
        let planned: Vec<String> = chat
            .session
            .transcript()
            .plan
            .iter()
            .filter(|step| step.status == PlanStatus::Pending)
            .take(PLANNED)
            .map(|step| safe_text(&step.content, 160))
            .collect();
        let width = gutter(open.len());
        let dotted = !planned.is_empty();
        let inks: Vec<u32> = open
            .iter()
            .map(|member| color(member.standing, theme))
            .collect();
        let count = open.len();
        // The lanes still running below open chat `from`.
        let through = |from: usize| -> Vec<(usize, u32)> {
            (from..count)
                .rev()
                .filter_map(|index| Some((lane(index, count), *inks.get(index)?)))
                .collect()
        };
        let row = |track: Track, dotted: bool, body: Div| {
            div()
                .flex()
                .child(
                    div()
                        .flex_none()
                        .w(px(width))
                        .child(graph(track, dotted, theme).size_full()),
                )
                .child(body.flex_1().min_w_0())
        };
        let mut board = div()
            .debug_selector(|| "chat-board".into())
            .flex()
            .flex_col()
            .text_size(small)
            .child(self.board_head(chat, merged.len(), count, planned.len(), cx));
        for member in &merged {
            let kind = Kind::Merged(color(Standing::Merged, theme));
            let track = Track {
                kind,
                ..Track::default()
            };
            board = board.child(row(track, false, self.board_card(member, cx)));
        }
        let now = Track {
            through: through(0),
            kind: Kind::Now(theme.primary()),
        };
        board = board.child(row(now, dotted, self.board_now()));
        for (index, member) in open.iter().enumerate() {
            let ink = color(member.standing, theme);
            let track = Track {
                through: through(index + 1),
                kind: Kind::Open(lane(index, count), ink),
            };
            board = board.child(row(track, dotted, self.board_card(member, cx)));
        }
        let last = planned.len();
        for (index, step) in planned.into_iter().enumerate() {
            let track = Track {
                kind: Kind::Planned(index + 1 == last),
                ..Track::default()
            };
            let body = div()
                .px(px(9.))
                .py(px(10.))
                .flex()
                .gap(px(8.))
                .text_color(rgb(theme.subtext()))
                .child(div().flex_1().min_w_0().child(step))
                .child(
                    div()
                        .flex_none()
                        .text_color(rgb(theme.muted))
                        .child(fl!("chat-board-planned")),
                );
            board = board.child(row(track, false, body));
        }
        Some(board)
    }

    fn board_head(
        &self,
        chat: &ChatPane,
        merged: usize,
        open: usize,
        planned: usize,
        cx: &App,
    ) -> Div {
        let theme = &self.theme;
        let counts = [
            (merged > 0).then(|| fl!("chat-board-count-merged", count = merged)),
            (open > 0).then(|| fl!("chat-board-count-open", count = open)),
            (planned > 0).then(|| fl!("chat-board-count-planned", count = planned)),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" \u{b7} ");
        let title_line = div()
            .flex()
            .flex_wrap()
            .items_baseline()
            .gap_x(px(8.))
            .children(self.creator_title(chat, cx).map(|title| {
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title)
            }))
            .child(div().text_color(rgb(theme.muted)).child(counts));
        div()
            .pb(px(6.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .children(self.board_pull(chat, cx))
            .child(title_line)
    }

    /// A link to the pull request `chat` is on, its checkout's or else the
    /// last one it worked on, to tell one Board from another.
    fn board_pull(&self, chat: &ChatPane, cx: &App) -> Option<Stateful<Div>> {
        let pull = self
            .chat_own_pull_request(chat)
            // A transcript may come from another computer: open only an
            // address that is the pull request it names.
            .or_else(|| {
                worked_on(chat.session.transcript())
                    .filter(|pull| pull.fits())
                    .cloned()
            })?;
        let known = self.chat_pull_request_known(&pull, cx);
        let theme = &self.theme;
        let ink = known
            .tone
            .map_or(theme.foreground, |tone| tone_color(tone, theme));
        let title = safe_text(known.title.as_deref().unwrap_or(&pull.repo), 200);
        let number = format!("#{}", pull.number);
        let hover = theme.active;
        Some(
            div()
                .id("chat-board-pull")
                .debug_selector(|| "chat-board-pull".into())
                .role(Role::Link)
                .aria_label(format!("{number} {title}"))
                .flex()
                .items_center()
                .gap(px(6.))
                .mx(px(-4.))
                .px(px(4.))
                .py(px(2.))
                .rounded(px(corners::SMALL))
                .cursor_pointer()
                .hover(move |link| link.bg(rgb(hover)))
                .child(
                    svg()
                        .flex_none()
                        .path("icons/pull-request.svg")
                        .size(px(11.))
                        .text_color(rgb(ink)),
                )
                .child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(ink))
                        .child(number),
                )
                .child(div().flex_1().min_w_0().truncate().child(title))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    cx.open_url(&pull.url);
                }),
        )
    }

    fn board_now(&self) -> Div {
        let primary = self.theme.primary();
        div()
            .h(px(NOW))
            .flex()
            .gap(px(8.))
            .child(
                div()
                    .text_color(rgb(primary))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(fl!("chat-board-now")),
            )
            .child(
                div()
                    .flex_1()
                    .mt(px(9.))
                    .h(px(1.))
                    .bg(rgb(primary).opacity(0.4)),
            )
    }

    fn board_card(&self, member: &Member<'_>, cx: &mut Context<Self>) -> Div {
        let look = self.chat_look();
        let theme = look.theme;
        let pane = &member.chat.target.pane_id;
        let selector = format!("chat-board-card-{pane}");
        let asks = member.standing == Standing::Asks;
        let merged = member.standing == Standing::Merged;
        let card = div()
            .debug_selector(move || selector.clone())
            .px(px(8.))
            .py(px(6.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(if asks {
                rgb(theme.active)
            } else {
                transparent_black().into()
            })
            .when(asks, |card| card.bg(rgb(theme.background)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(member.title.clone()),
                    )
                    // Merged work asks nothing more of anyone: its one line
                    // names its pull request too.
                    .when(merged, |head| {
                        head.child(self.chat_member_says(member, &look))
                    })
                    .child(
                        div()
                            .flex_none()
                            .text_color(rgb(color(member.standing, theme)))
                            .child(member.standing.word()),
                    ),
            )
            .when(!merged, |card| {
                card.child(self.chat_member_says(member, &look))
                    .child(self.chat_member_buttons(member, "board", cx))
            });
        div().py(px(3.)).child(card)
    }
}

/// Draws one row of the graph, over the row's whole height.
fn graph(track: Track, dotted: bool, theme: &crate::config::Theme) -> Canvas<()> {
    let (line, ground) = (theme.muted, theme.sidebar_background());
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let x = |lane: usize| bounds.left() + px(EDGE + LANE * lane as f32);
            let (top, bottom, trunk) = (bounds.top(), bounds.bottom(), x(0));
            let mark = top + px(MARK);
            let stroke = |window: &mut Window, path: PathBuilder, color: u32| {
                if let Ok(path) = path.build() {
                    window.paint_path(path, rgb(color));
                }
            };
            let solid = |window: &mut Window, at: Pixels, from: Pixels, to: Pixels, color: u32| {
                let mut path = PathBuilder::stroke(px(1.5));
                path.move_to(point(at, from));
                path.line_to(point(at, to));
                stroke(window, path, color);
            };
            let dots = |window: &mut Window, from: Pixels, to: Pixels| {
                // On one rhythm down the whole board, across its rows.
                let step = 5.;
                let mut y = px((f32::from(from) / step).ceil() * step);
                while y < to {
                    let dash = Bounds::new(point(trunk - px(0.75), y), size(px(1.5), px(2.)));
                    window.paint_quad(fill(dash, rgb(line)));
                    y += px(step);
                }
            };
            let dot = |window: &mut Window, at: Point<Pixels>, color: u32, hollow: bool| {
                let radius = px(DOT);
                let circle = Bounds::new(
                    point(at.x - radius, at.y - radius),
                    size(radius * 2., radius * 2.),
                );
                let inside = if hollow { ground } else { color };
                window.paint_quad(quad(
                    circle,
                    radius,
                    rgb(inside),
                    px(1.5),
                    rgb(color),
                    BorderStyle::Solid,
                ));
            };
            if dotted && !matches!(track.kind, Kind::Now(_)) {
                dots(window, top, bottom);
            }
            if !matches!(track.kind, Kind::Now(_)) {
                for (lane, color) in &track.through {
                    solid(window, x(*lane), top, bottom, *color);
                }
            }
            match track.kind {
                Kind::None => {}
                Kind::Merged(color) => {
                    solid(window, trunk, top, bottom, line);
                    let out = point(x(1), mark);
                    let reach = px(MARK - 4.);
                    let mut path = PathBuilder::stroke(px(1.5));
                    path.move_to(point(trunk, mark - reach));
                    path.cubic_bezier_to(
                        out,
                        point(trunk, mark - reach * 0.4),
                        point(out.x, mark - reach * 0.6),
                    );
                    path.cubic_bezier_to(
                        point(trunk, mark + reach),
                        point(out.x, mark + reach * 0.6),
                        point(trunk, mark + reach * 0.4),
                    );
                    stroke(window, path, color);
                    dot(window, out, color, false);
                }
                Kind::Now(color) => {
                    let node = point(trunk, top + px(9.));
                    solid(window, trunk, top, node.y, line);
                    if dotted {
                        dots(window, node.y, bottom);
                    }
                    for (lane, color) in &track.through {
                        let end = point(x(*lane), bottom);
                        let mut path = PathBuilder::stroke(px(1.5));
                        path.move_to(node);
                        path.cubic_bezier_to(
                            end,
                            point(node.x, node.y + px(14.)),
                            point(end.x, node.y + px(4.)),
                        );
                        stroke(window, path, *color);
                    }
                    dot(window, node, color, false);
                }
                Kind::Open(lane, color) => {
                    solid(window, x(lane), top, mark, color);
                    dot(window, point(x(lane), mark), color, false);
                }
                Kind::Planned(last) => {
                    dots(window, top, if last { mark } else { bottom });
                    dot(window, point(trunk, mark), line, true);
                }
            }
        },
    )
}

#[cfg(test)]
mod tests;
