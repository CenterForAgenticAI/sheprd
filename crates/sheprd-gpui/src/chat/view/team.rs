//! The chats this one started, over its composer: a line counting how they
//! stand, and under it a row each with what it asks or what its checks
//! prove. The Board tab of the rail draws the same chats with these parts.
// i18n: migrated

mod send_back;

use super::layout::Look;
use crate::{
    SheprdWindow,
    agent_answers::{Answer, Outbox, Request},
    chat::{
        chats::ChatPane,
        rail_merge::{MERGE_NOW, MergeButton},
        rail_tabs::Front,
        team::{self, Member, Standing},
    },
    config::{FontConfig, Theme, corners, mix},
    i18n::{Localize, fl},
    motion,
    pull_request::{Tone, tone_color},
    sidebar::{ChatMark, Indicators, status_indicator},
    window::Flash,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::proof::{Check, Outcome, Proof, Verdict};
use sheprd_client::protocol::AgentStatus;
use std::time::Instant;

/// Rows shown before the strip scrolls.
const ROWS: f32 = 5.;

/// The status the sidebar marks a chat at `standing` with, for those whose
/// turn is not over: the ones worth a moving mark.
fn live_status(standing: Standing) -> Option<AgentStatus> {
    match standing {
        Standing::Asks | Standing::SignIn => Some(AgentStatus::Blocked),
        Standing::Working => Some(AgentStatus::Working),
        Standing::Failed
        | Standing::Ready
        | Standing::NotReady
        | Standing::Unknown
        | Standing::Done
        | Standing::Merged => None,
    }
}

/// The color a chat's standing is marked and said in: the sidebar's own
/// while its turn runs, so one chat never shows in two colors.
pub(in crate::chat) fn color(standing: Standing, theme: &Theme, indicators: Indicators) -> u32 {
    match standing {
        Standing::Asks | Standing::SignIn => indicators.color(AgentStatus::Blocked),
        Standing::Working => indicators.color(AgentStatus::Working),
        Standing::Failed | Standing::NotReady => theme.ink(theme.palette[1]),
        Standing::Ready => theme.ink(theme.palette[2]),
        Standing::Unknown | Standing::Done => theme.muted,
        Standing::Merged => tone_color(Tone::Merged, theme),
    }
}

/// How a button of a started chat looks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Weight {
    Plain,
    Primary,
    Warning,
}

pub(super) fn button(
    theme: &Theme,
    size: Pixels,
    id: String,
    label: String,
    weight: Weight,
) -> Stateful<Div> {
    let (fill, ink, edge) = match weight {
        Weight::Plain => (theme.background, theme.foreground, theme.active),
        Weight::Primary => (theme.primary(), theme.background, theme.primary()),
        Weight::Warning => {
            let color = theme.ink(theme.palette[3]);
            (mix(theme.background, color, 16), color, color)
        }
    };
    let hover = mix(fill, theme.foreground, 12);
    let selector = id.clone();
    div()
        .id(SharedString::from(id))
        .debug_selector(move || selector.clone())
        .role(Role::Button)
        .aria_label(label.clone())
        .flex_none()
        .max_w_full()
        .min_h(px(22.))
        .px(px(8.))
        .flex()
        .items_center()
        .rounded(px(corners::SMALL))
        .border_1()
        .border_color(rgb(edge))
        .bg(rgb(fill))
        .text_size(size)
        .text_color(rgb(ink))
        .cursor_pointer()
        .hover(move |button| button.bg(rgb(hover)))
        .child(div().min_w_0().whitespace_normal().child(label))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// What `proof` shows: a mark and name for each check, then when it ran.
pub(crate) fn proof_line(proof: &Proof, theme: &Theme) -> Option<Div> {
    let verdict = proof.verdict();
    if verdict == Verdict::NoEdits {
        return None;
    }
    let when = match verdict {
        Verdict::Stale => fl!("chat-board-proof-stale"),
        Verdict::Unproven if proof.checks.is_empty() => fl!("chat-board-proof-none"),
        _ => fl!("chat-board-proof-after"),
    };
    // In the order they ran: the proof keeps the newest first.
    let checks = proof.checks.iter().rev().map(|(check, outcome)| {
        let name = match check {
            Check::Build => fl!("chat-board-check-build"),
            Check::Checks => fl!("chat-board-check-checks"),
            Check::Lint => fl!("chat-board-check-lint"),
            Check::Tests => fl!("chat-board-check-tests"),
        };
        let (mark, color) = match outcome {
            Outcome::Passed => ("\u{2713}", theme.ink(theme.palette[2])),
            Outcome::Failed => ("\u{2715}", theme.ink(theme.palette[1])),
            Outcome::Running => ("\u{25cc}", theme.ink(theme.palette[3])),
            Outcome::Unknown => ("?", theme.muted),
        };
        div()
            .flex_none()
            .text_color(rgb(color))
            .child(format!("{mark} {name}"))
    });
    Some(
        div()
            .min_w_0()
            .flex()
            .flex_wrap()
            .gap_x(px(6.))
            .text_color(rgb(theme.muted))
            .children(checks)
            .child(div().min_w_0().child(when)),
    )
}

impl SheprdWindow {
    /// The marks the sidebar draws agents with, for the chat's own lists.
    pub(super) fn chat_indicators(&self, cx: &App) -> Indicators {
        self.sidebar_view.read(cx).indicators()
    }

    /// The sidebar's mark for `status`, in the set the person chose, centered
    /// in a square of [`Self::chat_status_size`].
    pub(super) fn chat_status_mark(&self, status: AgentStatus, cx: &App) -> Div {
        self.chat_status_mark_as(status, None, cx)
    }

    /// [`Self::chat_status_mark`], with `mark` in place of the status's own.
    fn chat_status_mark_as(&self, status: AgentStatus, mark: Option<ChatMark>, cx: &App) -> Div {
        let font = self.chat_mark_font();
        div()
            .flex_none()
            .size(px(self.chat_status_size(cx)))
            .flex()
            .items_center()
            .justify_center()
            .child(status_indicator(status, &font, self.chat_indicators(cx).marked(mark)).mt_0())
    }

    pub(super) fn chat_status_size(&self, cx: &App) -> f32 {
        self.chat_indicators(cx).width(&self.chat_mark_font())
    }

    /// The sidebar's font at the size of the chat's small text.
    fn chat_mark_font(&self) -> FontConfig {
        FontConfig {
            size: f32::from(self.chat_small_text()),
            ..self.config.sidebar.clone()
        }
    }

    /// The sidebar's mark for `member`, or `None` when it rests.
    pub(super) fn chat_standing_mark(&self, member: &Member<'_>, cx: &App) -> Option<Div> {
        let mark = (member.running > 0).then_some(ChatMark::Background);
        live_status(member.standing).map(|status| self.chat_status_mark_as(status, mark, cx))
    }

    /// The strip, unless the Board is in front beside it, saying the same.
    pub(super) fn render_chat_team(
        &self,
        chat: &ChatPane,
        rail_shows: bool,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if rail_shows && chat.rail_state.tabs.front == Front::Board {
            return None;
        }
        let team = self.chat_team(chat, cx);
        if team.is_empty() {
            return None;
        }
        let look = self.chat_look();
        let theme = look.theme;
        let small = self.chat_small_text();
        let now = motion::now();
        let shown = chat.team.strip.shown(now);
        let rows = (shown > 0.).then(|| {
            let line = f32::from(small) * 1.5 + 16.;
            div()
                .id("chat-team-rows")
                .flex()
                .flex_col()
                .max_h(px(line * ROWS * shown))
                .opacity(shown)
                .overflow_y_scroll()
                .children(
                    team.iter()
                        .filter(|member| member.standing != Standing::Merged)
                        .map(|member| self.chat_team_row(member, &look, cx)),
                )
        });
        Some(
            div()
                .debug_selector(|| "chat-team".into())
                .mx(px(16.))
                .mb(px(6.))
                .rounded(px(corners::CONTROL))
                .border_1()
                .border_color(rgb(theme.active))
                .bg(rgb(theme.surface))
                .overflow_hidden()
                .text_size(small)
                .child(self.chat_team_head(chat, &team, cx))
                .children(rows)
                .when(chat.team.strip.moving(now), |strip| {
                    strip.child(super::effects::next_frame())
                }),
        )
    }

    fn chat_team_head(
        &self,
        chat: &ChatPane,
        team: &[Member<'_>],
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let open = chat.team.strip.is_open();
        let pane = chat.target.pane_id.clone();
        let board = pane.clone();
        let hover = theme.active;
        let indicators = self.chat_indicators(cx);
        let counts = team::counts(team)
            .enumerate()
            .map(|(index, (standing, words))| {
                let ink = match standing {
                    Standing::Asks | Standing::SignIn | Standing::Failed => {
                        color(standing, theme, indicators)
                    }
                    _ => theme.muted,
                };
                div()
                    .flex_none()
                    .flex()
                    .gap(px(5.))
                    .when(index > 0, |part| part.child("\u{b7}"))
                    .child(div().text_color(rgb(ink)).child(words))
            });
        div()
            .id("chat-team-head")
            .debug_selector(|| "chat-team-head".into())
            .role(Role::Button)
            .aria_expanded(open)
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .py(px(5.))
            .cursor_pointer()
            .hover(move |head| head.bg(rgb(hover)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if let Some(chat) = this.chats.pane_mut(&pane) {
                    let open = !chat.team.strip.is_open();
                    chat.team.strip.set(open, motion::now(), false);
                }
                cx.notify();
            }))
            .child(
                svg()
                    .flex_none()
                    .size(px(10.))
                    .path(if open {
                        "icons/chevron-down.svg"
                    } else {
                        "icons/chevron-right.svg"
                    })
                    .text_color(rgb(theme.muted)),
            )
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(fl!("chat-board-started", count = team.len())),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .gap(px(5.))
                    .overflow_hidden()
                    .text_color(rgb(theme.muted))
                    .children(counts),
            )
            .child(
                button(
                    theme,
                    self.chat_small_text(),
                    "chat-team-board".into(),
                    fl!("chat-board-title"),
                    Weight::Plain,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.show_chat_board(&board, cx);
                })),
            )
    }

    /// Opens the rail of `pane` with its Board in front.
    pub(crate) fn show_chat_board(&mut self, pane: &str, cx: &mut Context<Self>) {
        if let Some(chat) = self.chats.pane_mut(pane) {
            chat.rail = true;
            chat.rail_state.pinned_open = true;
            chat.rail_state.customize_open = false;
            chat.rail_state.tabs.front = Front::Board;
        }
        cx.notify();
    }

    fn chat_team_row(
        &self,
        member: &Member<'_>,
        look: &Look<'_>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = look.theme;
        let pane = &member.chat.target.pane_id;
        let selector = format!("chat-team-row-{pane}");
        let ink = color(member.standing, theme, self.chat_indicators(cx));
        div()
            .id(SharedString::from(selector.clone()))
            .debug_selector(move || selector.clone())
            .flex_none()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(10.))
            .gap_y(px(4.))
            .px(px(10.))
            .py(px(5.))
            .border_t_1()
            .border_color(rgb(theme.active))
            .child(
                // One slot for every mark, so the names line up.
                div()
                    .flex_none()
                    .w(px(self.chat_status_size(cx).max(7.)))
                    .flex()
                    .justify_center()
                    .child(
                        self.chat_standing_mark(member, cx)
                            .unwrap_or_else(|| div().size(px(7.)).rounded_full().bg(rgb(ink))),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(150.))
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(member.title.clone()),
            )
            .child(
                div()
                    .flex_1()
                    // Room for a check line whole; the buttons wrap first.
                    .min_w(px(250.))
                    .child(self.chat_member_says(member, look)),
            )
            .child(self.chat_member_buttons(member, "strip", cx))
    }

    /// What there is to know of `member`: its question, what its checks
    /// prove, or what it does now.
    pub(super) fn chat_member_says(&self, member: &Member<'_>, look: &Look<'_>) -> Div {
        let theme = look.theme;
        let line = div()
            .min_w_0()
            .flex()
            .flex_wrap()
            .gap_x(px(6.))
            .text_color(rgb(theme.subtext()));
        if !member.live {
            return line.child(member.standing.word());
        }
        if let Some(request) = &member.request {
            // Whole, with what it would run: nobody should allow a command
            // whose end they were not shown.
            return line
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .min_w_0()
                        .whitespace_normal()
                        .text_color(rgb(theme.foreground))
                        .child(request.text.clone()),
                )
                .children(request.detail.clone().map(|detail| {
                    div()
                        .min_w_0()
                        .whitespace_normal()
                        .px(px(6.))
                        .py(px(3.))
                        .rounded(px(corners::SMALL))
                        .bg(rgb(theme.background))
                        .font_family(look.mono.family.clone())
                        .child(detail)
                }));
        }
        let pull = member.pull.as_ref().map(|pull| {
            div()
                .flex_none()
                .text_color(rgb(tone_color(Tone::Merged, theme)))
                .child(format!("#{}", pull.number))
        });
        match member.standing {
            Standing::SignIn | Standing::Unknown => line.child(member.standing.word()),
            Standing::Working => line.child(match &member.doing {
                Some(doing) => div()
                    .min_w_0()
                    .truncate()
                    .font_family(look.mono.family.clone())
                    .child(doing.clone()),
                None => div().child(fl!("chat-board-thinking")),
            }),
            Standing::Merged => line.children(pull),
            Standing::Asks => line.child(fl!("chat-board-asks-in-chat")),
            Standing::Failed | Standing::Ready | Standing::NotReady | Standing::Done => {
                let proof = proof_line(&member.proof, theme);
                let nothing = proof.is_none() && pull.is_none();
                line.children(proof)
                    .children(pull)
                    .when(nothing, |line| line.child(member.standing.word()))
            }
        }
    }

    /// `member`'s answers, its merge, sending it back, and the way into its
    /// chat.
    pub(super) fn chat_member_buttons(
        &self,
        member: &Member<'_>,
        place: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let size = self.chat_small_text();
        let pane = &member.chat.target.pane_id;
        let row = div().min_w_0().flex().flex_wrap().gap(px(6.));
        let row = match &member.request {
            Some(request) => self.chat_member_answers(member, request, place, row, cx),
            None => row,
        };
        let row = row.children(
            member
                .pull
                .as_ref()
                .filter(|_| member.standing == Standing::Ready && member.own_pull)
                .and_then(|pull| {
                    let label = fl!("chat-board-merge");
                    let (state, label) = self.rail_merge_button(pane, MERGE_NOW, &pull.url, &label);
                    let weight = match state {
                        MergeButton::Blocked => return None,
                        MergeButton::Confirm => Weight::Warning,
                        MergeButton::Merging => Weight::Plain,
                        MergeButton::Ready => Weight::Primary,
                    };
                    let (key, url) = (pane.clone(), pull.url.clone());
                    let id = format!("chat-team-merge-{place}-{pane}");
                    Some(button(theme, size, id, label, weight).on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            this.click_rail_merge(&key, MERGE_NOW, &url, window, cx);
                        },
                    )))
                }),
        );
        let row = row.children(self.chat_send_back_button(member, place, cx));
        let origin = member.origin();
        let id = format!("chat-team-open-{place}-{pane}");
        row.child(
            button(theme, size, id, fl!("chat-board-open"), Weight::Plain).on_click(cx.listener(
                move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_space_origin(&origin, window, cx);
                },
            )),
        )
    }

    fn chat_member_answers(
        &self,
        member: &Member<'_>,
        request: &Request,
        place: &'static str,
        row: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let size = self.chat_small_text();
        let pane = &member.chat.target.pane_id;
        if let Some(given) = Outbox::given(request, cx) {
            let text = if given.held {
                fl!("overview-answer-sending", answer = given.label)
            } else {
                fl!("overview-answer-sent", answer = given.label)
            };
            let undo = given.held.then(|| {
                let request = request.clone();
                let id = format!("chat-team-undo-{place}-{pane}");
                button(theme, size, id, fl!("overview-answer-undo"), Weight::Plain).on_click(
                    cx.listener(move |_, event: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        // The second half of a double click on the answer.
                        if event.click_count() < 2 {
                            Outbox::undo(Some(&request), cx);
                        }
                        cx.notify();
                    }),
                )
            });
            return row
                .items_center()
                .child(div().text_color(rgb(theme.subtext())).child(text))
                .children(undo);
        }
        member.chat.team.note(request, Instant::now());
        row.children(request.answers.iter().enumerate().map(|(index, answer)| {
            let id = format!("chat-team-answer-{place}-{index}-{pane}");
            let request = request.clone();
            button(theme, size, id, answer.label.clone(), weight(answer)).on_click(cx.listener(
                move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.answer_chat_member(&request, index, cx);
                },
            ))
        }))
    }

    fn answer_chat_member(&mut self, request: &Request, index: usize, cx: &mut Context<Self>) {
        let settled = self
            .chats
            .at(&request.target)
            .is_some_and(|chat| chat.team.settled(request, Instant::now()));
        if !settled {
            return;
        }
        let why = match self.give_answer(request, index, cx) {
            Ok(true) => None,
            Ok(false) => Some(fl!("inbox-moved-on")),
            Err(error) => Some(error.localize()),
        };
        if let Some(why) = why {
            self.show_flash(Flash::warning(why), cx);
        }
        cx.notify();
    }
}

/// Only allowing stands out: an agent's first choice is not advice.
fn weight(answer: &Answer) -> Weight {
    if answer.allows == Some(true) {
        Weight::Primary
    } else {
        Weight::Plain
    }
}
