//! The rail's Board tab: the chats this one started, as the sidebar lists
//! agents. The ones that need the person come first and say why, the ones at
//! work take a line each however many there are, and what is over folds away.
//! Above them, the pull request the chat itself is on.
// i18n: migrated

use crate::{
    SheprdWindow,
    chat::{
        chats::ChatPane,
        rail_tabs::Front,
        team::{self, Member, Standing, worked_on},
        view::team::color,
    },
    config::{corners, mix},
    i18n::fl,
    motion,
    notifications::safe_text,
    pull_request::tone_color,
    sidebar::{running_for, since},
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::PlanStatus;

/// Steps of the plan listed.
const PLANNED: usize = 8;
/// With more chats than this at work, each keeps to its title's line.
const DETAILED: usize = 5;
/// The least width of the column of marks.
const MARK: f32 = 14.;
/// The space above and below a row's text.
const ROW_PAD: f32 = 2.;
/// How tall the bar of finished work is.
const BAR: f32 = 4.;
/// The gap between a row's mark and its text.
const GAP: f32 = 6.;

/// `team`, already most urgent first, by what the Board does with it.
struct Groups<'a, 'b> {
    needs: Vec<&'b Member<'a>>,
    working: Vec<&'b Member<'a>>,
    unknown: Vec<&'b Member<'a>>,
    over: Vec<&'b Member<'a>>,
}

impl<'a, 'b> Groups<'a, 'b> {
    fn of(team: &'b [Member<'a>]) -> Self {
        let mut groups = Self {
            needs: Vec::new(),
            working: Vec::new(),
            unknown: Vec::new(),
            over: Vec::new(),
        };
        for member in team {
            match member.standing {
                Standing::Asks
                | Standing::SignIn
                | Standing::Failed
                | Standing::Ready
                | Standing::NotReady => {
                    groups.needs.push(member);
                }
                Standing::Unknown => groups.unknown.push(member),
                Standing::Working => groups.working.push(member),
                // As `Standing::is_over` says.
                Standing::Done | Standing::Merged => groups.over.push(member),
            }
        }
        groups
    }
}

impl SheprdWindow {
    /// The Board's chip, once the chat has started others. It counts the
    /// open ones, and is marked while one asks.
    pub(super) fn render_chat_rail_board_chip(
        &self,
        chat: &ChatPane,
        team: &[Member<'_>],
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if team.is_empty() {
            return None;
        }
        let theme = &self.theme;
        let open = team
            .iter()
            .filter(|member| !member.standing.is_over())
            .count();
        let ink = if team
            .first()
            .is_some_and(|first| matches!(first.standing, Standing::Asks | Standing::SignIn))
        {
            color(Standing::Asks, theme, self.chat_indicators(cx))
        } else {
            theme.muted
        };
        let pane = chat.target.pane_id.clone();
        let front = chat.rail_state.tabs.front == Front::Board;
        Some(
            self.rail_tab_chip("chat-rail-tab-board", front, cx)
                .child(fl!("chat-board-title"))
                .when(open > 0, |chip| {
                    chip.child(
                        super::chat_rail_badge(
                            open.to_string(),
                            rgb(ink),
                            self.chat_small_text() * 0.9,
                        )
                        .debug_selector(move || format!("chat-board-open-{open}")),
                    )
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
        team: &[Member<'_>],
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if team.is_empty() {
            return None;
        }
        let groups = Groups::of(team);
        let detailed = groups.working.len() <= DETAILED;
        let now = motion::now();
        let shown = chat.team.over.shown(now);
        let mut board = div()
            .debug_selector(|| "chat-board".into())
            .flex()
            .flex_col()
            .text_size(self.chat_small_text())
            .line_height(self.board_line())
            .child(self.board_head(chat, team, groups.over.len(), cx));
        if !groups.needs.is_empty() {
            board =
                board.child(self.board_section(fl!("chat-board-needs-you"), groups.needs.len()));
            for member in &groups.needs {
                board = board.child(self.board_row(member, true, cx));
            }
        }
        if !groups.working.is_empty() {
            board = board
                .child(self.board_section(fl!("chat-board-section-working"), groups.working.len()));
            for member in &groups.working {
                board = board.child(self.board_row(member, detailed, cx));
            }
        }
        if !groups.unknown.is_empty() {
            board = board
                .child(self.board_section(fl!("chat-board-section-unknown"), groups.unknown.len()));
            for member in &groups.unknown {
                board = board.child(self.board_row(member, false, cx));
            }
        }
        if !groups.over.is_empty() {
            board = board.child(self.board_fold(chat, groups.over.len(), cx));
            if shown > 0. {
                let full = self.board_line() * groups.over.len() as f32
                    + px(ROW_PAD * 2. * groups.over.len() as f32);
                board = board.child(
                    div()
                        .overflow_hidden()
                        .when(shown < 1., |rows| rows.max_h(full * shown))
                        .opacity(shown)
                        .children(
                            groups
                                .over
                                .iter()
                                .map(|member| self.board_row(member, false, cx)),
                        ),
                );
            }
        }
        Some(board.children(self.board_planned(chat, cx)))
    }

    fn board_line(&self) -> Pixels {
        self.chat_small_text() * 1.5
    }

    /// The chat's name, how much of its team's work is over, and how many
    /// stand where.
    fn board_head(&self, chat: &ChatPane, team: &[Member<'_>], over: usize, cx: &App) -> Div {
        let theme = &self.theme;
        let indicators = self.chat_indicators(cx);
        let done = theme.ink(theme.palette[2]);
        // What is over fills the bar from its start.
        let bar = team.iter().rev().map(|member| {
            let ink = if member.standing.is_over() {
                done
            } else {
                color(member.standing, theme, indicators)
            };
            div().flex_1().h_full().rounded(px(BAR / 2.)).bg(rgb(ink))
        });
        let counts = team::counts(team)
            .filter(|(standing, _)| *standing != Standing::Merged)
            .map(|(standing, words)| (color(standing, theme, indicators), words))
            .chain((over > 0).then(|| (theme.muted, fl!("chat-board-count-done", count = over))))
            .map(|(ink, words)| div().flex_none().text_color(rgb(ink)).child(words));
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .children(self.board_pull(chat, cx))
            .children(self.creator_title(chat, cx).map(|title| {
                div()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title)
            }))
            .child(
                div()
                    .debug_selector(|| "chat-board-bar".into())
                    .my(px(2.))
                    .h(px(BAR))
                    .flex()
                    // The gaps give way before the segments do.
                    .gap(px(if team.len() > 30 { 1. } else { 2. }))
                    .overflow_hidden()
                    .children(bar),
            )
            .child(div().flex().flex_wrap().gap_x(px(10.)).children(counts))
    }

    fn board_section(&self, name: String, count: usize) -> Div {
        div()
            .pt(px(10.))
            .pb(px(2.))
            .flex()
            .gap(px(GAP))
            .text_color(rgb(self.theme.muted))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
            .child(count.to_string())
    }

    /// The line that shows and hides the chats whose work is over.
    fn board_fold(&self, chat: &ChatPane, count: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = &self.theme;
        let hover = theme.active;
        let open = chat.team.over.is_open();
        let pane = chat.target.pane_id.clone();
        let toggle = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            if let Some(chat) = this.chats.pane_mut(&pane) {
                let open = !chat.team.over.is_open();
                chat.team.over.set(open, motion::now(), false);
            }
            cx.notify();
        };
        let line = div()
            .id("chat-board-over")
            .debug_selector(|| "chat-board-over".into());
        crate::accessibility::expandable(line, open, cx.entity().downgrade(), toggle.clone())
            .role(Role::Button)
            .mt(px(8.))
            .mx(px(-4.))
            .px(px(4.))
            .py(px(ROW_PAD))
            .rounded(px(corners::SMALL))
            .cursor_pointer()
            .hover(move |line| line.bg(rgb(hover)))
            .flex()
            .items_center()
            .gap(px(GAP))
            .text_color(rgb(theme.muted))
            .child(
                div()
                    .flex_none()
                    .w(px(self.chat_status_size(cx).max(MARK)))
                    .flex()
                    .justify_center()
                    .child(super::super::disclosure::chevron(open, theme)),
            )
            .child(fl!("chat-board-count-done", count = count))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                toggle(this, window, cx);
            }))
    }

    /// `member`'s sidebar mark while its turn runs, else how it ended.
    fn board_mark(&self, member: &Member<'_>, cx: &App) -> Div {
        let pane = member.chat.target.pane_id.clone();
        let slot = div()
            .flex_none()
            .w(px(self.chat_status_size(cx).max(MARK)))
            .h(self.board_line())
            .flex()
            .items_center()
            .justify_center();
        if let Some(live) = self.chat_standing_mark(member, cx) {
            return slot.child(live.debug_selector(move || format!("chat-board-live-{pane}")));
        }
        if member.standing == Standing::Unknown {
            return slot;
        }
        let path = match member.standing {
            Standing::Failed | Standing::NotReady => "icons/error.svg",
            _ => "icons/status-solid-done.svg",
        };
        let ink = color(member.standing, &self.theme, self.chat_indicators(cx));
        slot.child(svg().path(path).size(px(12.)).text_color(rgb(ink)))
    }

    /// How long `member`'s turn runs, what it left running, or how long ago
    /// it ended, as the sidebar says it.
    pub(in crate::chat) fn board_time(member: &Member<'_>) -> Option<String> {
        if !member.live {
            return None;
        }
        if member.running > 0 {
            return Some(fl!("sidebar-word-running", count = member.running));
        }
        let transcript = member.chat.session.transcript();
        let now = crate::chat::now_ms();
        match transcript.turn {
            Some(turn) => Some(running_for(now.saturating_sub(turn.started_ms))),
            None => transcript
                .last_turn_ended_ms()
                .map(|ended| since(now.saturating_sub(ended))),
        }
    }

    /// One chat, which a press opens. `detailed` rows say what it does or
    /// asks below its title.
    pub(super) fn board_row(
        &self,
        member: &Member<'_>,
        detailed: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let look = self.chat_look();
        let theme = look.theme;
        let ink = color(member.standing, theme, self.chat_indicators(cx));
        let selector = format!("chat-board-card-{}", member.chat.target.pane_id);
        let asks = member.standing == Standing::Asks;
        let over = member.standing.is_over();
        // The section or the mark says it for the others.
        let word = match member.standing {
            Standing::SignIn | Standing::Unknown => !detailed,
            Standing::Failed | Standing::Ready | Standing::NotReady => true,
            Standing::Asks | Standing::Working | Standing::Done | Standing::Merged => false,
        };
        let pull = member
            .pull
            .as_ref()
            .filter(|_| member.standing == Standing::Merged)
            .map(|pull| {
                div()
                    .flex_none()
                    .text_color(rgb(ink))
                    .child(format!("#{}", pull.number))
            });
        let title = div()
            .flex()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(asks, |title| title.font_weight(FontWeight::SEMIBOLD))
                    .when(over, |title| title.text_color(rgb(theme.subtext())))
                    .child(member.title.clone()),
            )
            .children(pull)
            .children(word.then(|| {
                div()
                    .flex_none()
                    .text_color(rgb(ink))
                    .child(member.standing.word())
            }))
            .children(
                Self::board_time(member)
                    .map(|time| div().flex_none().text_color(rgb(theme.muted)).child(time)),
            );
        let hover = theme.active;
        let origin = member.origin();
        div()
            .id(SharedString::from(selector.clone()))
            .debug_selector(move || selector.clone())
            .role(Role::Button)
            .aria_label(format!("{}, {}", member.title, member.standing.word()))
            .text_size(self.chat_small_text())
            .line_height(self.board_line())
            .mx(px(-4.))
            .px(px(4.))
            .py(px(ROW_PAD))
            .flex()
            .gap(px(GAP))
            .rounded(px(corners::SMALL))
            .cursor_pointer()
            .map(|row| {
                if asks {
                    row.mx_0()
                        .my(px(3.))
                        .p(px(8.))
                        .rounded(px(corners::CONTROL))
                        .border_1()
                        .border_color(rgb(mix(theme.active, ink, 45)))
                        .bg(rgb(theme.background))
                } else {
                    row.when(detailed, |row| row.py(px(ROW_PAD * 2.)))
                        .hover(move |row| row.bg(rgb(hover)))
                }
            })
            .child(self.board_mark(member, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(if asks { 5. } else { 2. }))
                    .child(title)
                    .when(detailed, |text| {
                        text.child(self.chat_member_says(member, &look))
                    })
                    .when(detailed && member.standing != Standing::Working, |text| {
                        text.child(
                            // A press beside a button was meant for one.
                            div()
                                .debug_selector({
                                    let pane = member.chat.target.pane_id.clone();
                                    move || format!("chat-board-buttons-{pane}")
                                })
                                .block_mouse_except_scroll()
                                .child(self.chat_member_buttons(member, "board", cx)),
                        )
                    }),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                cx.stop_propagation();
                // The second half of a double click on a button that is gone,
                // or on the row, which the first half opened.
                if event.click_count() > 1 {
                    return;
                }
                this.open_space_origin(&origin, window, cx);
            }))
    }

    /// The steps the chat's plan still holds.
    fn board_planned(&self, chat: &ChatPane, cx: &App) -> Option<Div> {
        let plan = &chat.session.transcript().plan;
        let pending = || {
            plan.iter()
                .filter(|step| step.status == PlanStatus::Pending)
        };
        let count = pending().count();
        if count == 0 {
            return None;
        }
        let theme = &self.theme;
        let steps = pending().take(PLANNED).map(|step| {
            div()
                .py(px(ROW_PAD))
                .flex()
                .gap(px(GAP))
                .text_color(rgb(theme.subtext()))
                .child(
                    div()
                        .flex_none()
                        .w(px(self.chat_status_size(cx).max(MARK)))
                        .h(self.board_line())
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .size(px(7.))
                                .rounded_full()
                                .border_1()
                                .border_color(rgb(theme.muted)),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(safe_text(&step.content, 160)),
                )
        });
        Some(
            div()
                .child(self.board_section(fl!("chat-board-section-planned"), count))
                .children(steps)
                .children((count > PLANNED).then(|| {
                    div()
                        .text_color(rgb(theme.muted))
                        .child(fl!("chat-more", count = count - PLANNED))
                })),
        )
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
}
