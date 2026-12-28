//! The card that shows every automatic move: waiting and moving, with
//! Cancel, then where the work went or why it stayed.

use super::{
    consent::open_question,
    mover::{Ending, Moved, Untold},
    queue::{Queue, State, Subject},
};
use crate::{
    SheprdWindow,
    i18n::{errors::Localize, fl},
    progress::{self, Progress},
    remote::{DialogTone as Tone, dialog_button as button},
    teleport::{Error, Step, text},
    window::{NoticeCard, chrome_focus::Region},
};
use gpui::{prelude::*, *};

/// The card's height before it scrolls.
const MAX_HEIGHT: f32 = 360.;

impl SheprdWindow {
    pub(crate) fn auto_teleport_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.notice_shown(NoticeCard::AutoTeleport) {
            return None;
        }
        let theme = &self.theme;
        let queue = cx.try_global::<Queue>()?;
        let mut rows = Vec::new();
        // One question for a host, however many moves wait for its answer.
        let mut asked: Vec<&str> = Vec::new();
        for queued in &queue.moves {
            let id = queued.id;
            let question = match &queued.state {
                State::Asking(question) if !asked.contains(&&*question.endpoint_id) => {
                    asked.push(&question.endpoint_id);
                    Some(question)
                }
                _ => None,
            };
            let (title, detail, share, stopping) = match &queued.state {
                State::Waiting { .. } => (
                    fl!("teleport-auto-queued", worktree = name(&queued.subject)),
                    fl!("teleport-auto-queued-detail"),
                    None,
                    false,
                ),
                State::Asking(waits) if question.is_none() => (
                    fl!("teleport-auto-queued", worktree = name(&queued.subject)),
                    fl!("teleport-auto-asking", host = waits.host.as_str()),
                    None,
                    false,
                ),
                State::Asking(question) => (
                    fl!(
                        "teleport-auto-ask",
                        worktree = name(&queued.subject),
                        host = question.host.as_str()
                    ),
                    fl!("teleport-auto-ask-detail", host = question.host.as_str()),
                    None,
                    false,
                ),
                State::Checking { .. } | State::Saving(_) => (
                    fl!("teleport-auto-queued", worktree = name(&queued.subject)),
                    fl!("teleport-auto-checking"),
                    Some(Progress::Busy),
                    false,
                ),
                State::Moving(running) => {
                    let stopping = running.cancelled.load(std::sync::atomic::Ordering::Acquire);
                    let detail = if stopping {
                        fl!("teleport-auto-stopping")
                    } else {
                        text::step(running.step)
                    };
                    let title = fl!(
                        "teleport-auto-moving",
                        worktree = name(&queued.subject),
                        host = running.host.as_str()
                    );
                    let share = Progress::Working(running.step.map_or(0., Step::progress));
                    (title, detail, Some(share), stopping)
                }
            };
            let label = fl!("teleport-cancel");
            let cancel = self
                .auto_button("auto-teleport-cancel", label, Tone::Plain, !stopping)
                .when(!stopping, |button| {
                    button.on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.cancel_auto_move(id, cx);
                    }))
                });
            let mut buttons = vec![cancel];
            if let Some(question) = question {
                buttons.extend(self.auto_answers(&question.endpoint_id, cx));
            }
            rows.push(self.auto_row(id, title, detail, share, buttons));
        }
        for ended in queue.ended.iter().rev() {
            let id = ended.id;
            let worktree = name(&ended.subject);
            let question = open_question(&ended.ending, &self.config.teleport)
                .filter(|(endpoint_id, _)| !asked.contains(endpoint_id));
            if let Some((endpoint_id, _)) = question {
                asked.push(endpoint_id);
            }
            let (title, detail, shown) = match &ended.ending {
                Ending::Stayed(_) if let Some((_, host)) = question => (
                    fl!("teleport-auto-ask", worktree = worktree, host = host),
                    [
                        fl!("teleport-auto-ask-late"),
                        fl!("teleport-auto-ask-detail", host = host),
                    ]
                    .join("\n"),
                    false,
                ),
                Ending::Moved(moved) => (
                    fl!(
                        "teleport-auto-moved",
                        worktree = worktree,
                        host = moved.host.as_str()
                    ),
                    moved_detail(moved, &ended.subject.place.label, Localize::localize),
                    moved.workspace.is_some(),
                ),
                Ending::Stayed(reason) => (
                    fl!("teleport-auto-stayed", worktree = worktree),
                    reason.localize(),
                    false,
                ),
            };
            let label = fl!("teleport-auto-dismiss");
            let mut buttons = vec![
                self.auto_button("auto-teleport-dismiss", label, Tone::Plain, true)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.dismiss_auto_move(id, cx);
                    })),
            ];
            if let Some((endpoint_id, _)) = question {
                buttons.extend(self.auto_answers(endpoint_id, cx));
            }
            if shown {
                let label = fl!("teleport-auto-show");
                buttons.push(
                    self.auto_button("auto-teleport-show", label, Tone::Plain, true)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.show_auto_move(id, cx);
                        })),
                );
            }
            rows.push(self.auto_row(id, title, detail, None, buttons));
        }
        if rows.is_empty() {
            return None;
        }
        let card = div()
            .id("auto-teleport")
            .debug_selector(|| "auto-teleport".into())
            .min_w_0()
            .w_full()
            .max_w(px(360.))
            .max_h(px(MAX_HEIGHT))
            .overflow_y_scroll()
            .occlude()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(10.))
            .rounded(px(crate::config::corners::PANEL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.surface))
            .text_color(rgb(theme.foreground))
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .children(rows)
            .children(
                self.overlay_probe(crate::browser::Overlay::Notice(NoticeCard::AutoTeleport)),
            );
        Some(card.into_any_element())
    }

    fn auto_button(
        &self,
        id: &'static str,
        label: String,
        tone: Tone,
        enabled: bool,
    ) -> Stateful<Div> {
        button(&self.theme, id, label, tone, enabled)
            .map(|control| self.chrome_stop(Region::Notices, control))
    }

    /// The two answers for a host the person is asked about.
    fn auto_answers(&self, endpoint_id: &str, cx: &Context<Self>) -> [Stateful<Div>; 2] {
        [
            (
                "auto-teleport-refuse",
                fl!("teleport-auto-refuse"),
                Tone::Plain,
                false,
            ),
            (
                "auto-teleport-allow",
                fl!("teleport-auto-allow"),
                Tone::Primary,
                true,
            ),
        ]
        .map(|(id, label, tone, allowed)| {
            let endpoint_id = endpoint_id.to_owned();
            self.auto_button(id, label, tone, true)
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.answer_auto_moves(endpoint_id.clone(), allowed, window, cx);
                }))
        })
    }

    fn auto_row(
        &self,
        id: u64,
        title: String,
        detail: String,
        share: Option<Progress>,
        buttons: Vec<Stateful<Div>>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        div()
            .id(("auto-teleport-move", id))
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(6.))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
            .children(share.map(|share| {
                progress::bar(
                    "auto-teleport-progress",
                    share,
                    crate::menu::accent(theme).into(),
                    rgb(theme.active).into(),
                )
            }))
            .child(div().text_color(rgb(theme.muted)).child(detail))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap(px(6.))
                    .children(buttons),
            )
    }
}

fn name(subject: &Subject) -> &str {
    &subject.branch
}

/// What stayed behind, and what the person has to look at.
pub(super) fn moved_detail(moved: &Moved, from: &str, error: impl Fn(&Error) -> String) -> String {
    let mut lines = vec![match moved.files {
        0 => fl!("teleport-auto-moved-detail", host = from),
        files => fl!("teleport-auto-moved-files", count = files, host = from),
    }];
    match moved.untold {
        None => {}
        Some(Untold::Failed) => lines.push(fl!("teleport-auto-untold")),
        Some(Untold::WentOnHere) => lines.push(fl!("teleport-auto-went-on", host = from)),
        Some(Untold::Unsure) => lines.push(fl!("teleport-auto-unsure", host = from)),
    }
    lines.extend(
        moved
            .warnings
            .iter()
            .map(|warning| text::warning_with(warning, &error)),
    );
    lines.join("\n")
}
