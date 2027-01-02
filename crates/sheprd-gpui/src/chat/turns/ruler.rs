//! The native turn ruler follows the turns mod's geometry. Only visible turns
//! get elements, and the same expanding slots handle clicks, previews,
//! automated first-prompt styling, and checkpoint links.
use crate::{
    SheprdWindow,
    chat::{
        chats::ChatPane,
        turns::{
            MARGINS, Turn, chat_turns, first_prompt_automated, gutter, history::History, marker,
            reading, stack,
        },
    },
    checkpoint::{Checkout, Checkpoint, direct},
    config::{Theme, corners},
    i18n::fl,
    motion,
    notifications::safe_text,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::EntryId;
use std::{rc::Rc, time::Duration};

mod lens;
use lens::Lens;

/// Extra separation below an automated first prompt's origin dot when personal
/// prompts follow it.
const ORIGIN_GAP: f32 = 6.;

struct RulerData {
    pane: String,
    key: SharedString,
    rows: Vec<Turn>,
    total: Option<usize>,
    /// Present only when the conversation has linked Git checkpoints.
    history: Option<Rc<History>>,
}

impl RulerData {
    fn checkpoint(&self, entry: EntryId) -> Option<&Checkpoint> {
        self.history.as_ref()?.links.get(&entry)
    }
}

impl SheprdWindow {
    pub(in crate::chat) fn render_turn_ruler(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.chat_ruler() {
            return None;
        }
        let data = if let Some(history) = self
            .chat_turns
            .history
            .clone()
            .filter(|history| !history.rows.is_empty() && self.has_turn_history(chat))
        {
            let pane = history.stamp.pane.clone();
            let key = SharedString::from(format!("turn-ruler-{pane}-{}", history.target.chat));
            let rows = history.rows.clone();
            let total = history.total;
            Rc::new(RulerData {
                pane,
                key,
                rows,
                total,
                history: Some(history),
            })
        } else if first_prompt_automated(chat) {
            let (rows, total) = chat_turns(chat);
            if rows.is_empty() {
                return None;
            }
            let counted = chat.session.prompts_known()
                && rows
                    .iter()
                    .all(|turn| turn.hidden.is_none_or(|hidden| hidden.prompts.is_some()));
            let pane = chat.target.pane_id.clone();
            let key = SharedString::from(format!("turn-ruler-{pane}-{}", chat.target.endpoint));
            Rc::new(RulerData {
                pane,
                key,
                rows,
                total: counted.then_some(total),
                history: None,
            })
        } else {
            return None;
        };
        // Follow the transcript probe immediately, independently of Git polling.
        let spot = self.chat_turns.get(&data.pane)?;
        let selected = chat.seeking().or_else(|| {
            reading(&data.rows, spot.top, chat.glide.following()).map(|turn| turn.entry)
        });
        let available = f32::from(spot.area.size.height);
        let stack = stack(data.rows.len(), available);
        let extra = if data.rows.len() > 1
            && data
                .rows
                .first()
                .is_some_and(|row| row.hidden.is_none() && !row.personal)
        {
            ORIGIN_GAP
        } else {
            0.
        };
        let rows_height = (stack.height - MARGINS)
            .max(stack.spacing)
            .min((available - extra).max(stack.spacing));
        let height = (rows_height + extra).min(available);
        let width = gutter(f32::from(spot.area.size.width), self.config.chat.max_width).min(52.);
        Some(
            div()
                .absolute()
                .left_0()
                .top(px((available - height) / 2.))
                .w(px(width))
                .h(px(height))
                .child(Ruler {
                    owner: cx.entity().downgrade(),
                    data,
                    selected,
                    width,
                    rows_height,
                    spacing: stack.spacing,
                })
                .into_any_element(),
        )
    }
}

#[derive(IntoElement)]
struct Ruler {
    owner: WeakEntity<SheprdWindow>,
    data: Rc<RulerData>,
    selected: Option<EntryId>,
    width: f32,
    rows_height: f32,
    spacing: f32,
}

impl RenderOnce for Ruler {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pane = &self.data.pane;
        let key = self.data.key.clone();
        let lens = window.use_keyed_state(key.clone(), cx, |_, _| Lens::default());
        let rows = &self.data.rows;
        let selected = rows.iter().position(|row| Some(row.entry) == self.selected);
        let (page, frame) = lens.update(cx, |lens, cx| {
            let page = lens.page(rows.len(), self.rows_height, self.spacing, selected);
            let frame = lens.frame(motion::now(), cx.reduce_motion() || cfg!(test));
            (page, frame)
        });
        if frame.moving {
            window.request_animation_frame();
        }
        let max = rows.len() - page.len();
        let mut rail = div()
            .id(key)
            .size_full()
            .flex()
            .flex_col()
            .on_hover({
                let lens = lens.clone();
                move |over, _, cx| {
                    if !over {
                        lens.update(cx, |lens, cx| {
                            lens.leave(motion::now());
                            cx.notify();
                        });
                    }
                }
            })
            .on_scroll({
                let lens = lens.clone();
                let spacing = self.spacing;
                move |event: &ScrollEvent, _, cx| {
                    cx.stop_propagation();
                    let delta = f32::from(event.delta.pixel_delta(px(spacing)).y);
                    lens.update(cx, |lens, cx| {
                        lens.scroll(delta, spacing, max);
                        cx.notify();
                    });
                }
            });
        let Some(owner) = self.owner.upgrade() else {
            return rail;
        };
        let theme = &owner.read(cx).theme;
        let amber = theme.ink(theme.palette[3]);
        // Leave room for the green dot even at maximum magnification.
        let scale = ((self.width - 16.) / 34.).min(1.);
        for (slot, index) in page.enumerate() {
            let influence = frame.influence(slot);
            let row = &rows[index];
            let entry = row.entry;
            let chosen = Some(index) == selected;
            let automated = row.hidden.is_none() && !row.personal;
            let linked = row.hidden.is_none() && self.data.checkpoint(entry).is_some();
            let (width, height, ink) = if automated {
                let dot = 6. * scale.max(0.75);
                let width = if chosen {
                    scale * (16. + 18. * influence)
                } else {
                    dot + (scale * 19.) * influence
                };
                let height = if chosen {
                    4.5 + 1.5 * influence
                } else {
                    dot.max(2. + 4. * influence)
                };
                (width, height, amber)
            } else {
                let base = if chosen {
                    16.
                } else if row.hidden.is_some() {
                    12.
                } else {
                    6.
                };
                let width = scale * (base + 18. * influence);
                let height = (if chosen { 4. } else { 2. }) + 4. * influence;
                let ink = if chosen { theme.primary() } else { theme.muted };
                (width, height, ink)
            };
            let lens = lens.clone();
            let data = self.data.clone();
            let owner = self.owner.clone();
            let jump = owner.clone();
            let pane = pane.clone();
            rail = rail.child(
                div()
                    .id(("turn-tick", entry.0))
                    .debug_selector(move || format!("turn-tick-{}", entry.0))
                    .role(Role::Button)
                    .aria_label(row.label.clone())
                    .flex_1()
                    .min_h_0()
                    // Moonframe scales its default spread by (magnification - 1) / 3.5.
                    .flex_grow(1. + (1.8 * 3. / 3.5) * influence)
                    .when(automated && index + 1 < rows.len(), |tick| {
                        tick.mb(px(ORIGIN_GAP))
                    })
                    .flex()
                    .items_center()
                    .gap(px(3.))
                    .pl(px(8.))
                    .w_full()
                    .cursor_pointer()
                    .child(
                        div()
                            .debug_selector(move || format!("turn-mark-{}", entry.0))
                            .w(px(width))
                            .h(px(height))
                            .rounded_full()
                            .bg(rgb(ink)),
                    )
                    .when(linked && frame.strength > 0., |tick| {
                        tick.child(
                            div()
                                .debug_selector(move || format!("turn-checkpoint-{}", entry.0))
                                .size(px(4.))
                                .rounded_full()
                                .opacity(frame.strength)
                                .bg(rgb(theme.ink(theme.palette[2]))),
                        )
                    })
                    .on_hover(move |over, _, cx| {
                        if *over {
                            lens.update(cx, |lens, cx| {
                                lens.point(slot, motion::now());
                                cx.notify();
                            });
                        }
                    })
                    .hoverable_tooltip(move |_, cx| {
                        cx.new(|_| Card {
                            owner: owner.clone(),
                            data: data.clone(),
                            index,
                            patch: Patch::Closed,
                        })
                        .into()
                    })
                    .tooltip_show_delay(Duration::from_millis(40))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        let _ =
                            jump.update(cx, |this, cx| this.go_to_chat_turn(&pane, entry.0, cx));
                    }),
            );
        }
        rail
    }
}

enum Patch {
    Closed,
    Loading,
    Failed,
    Ready(Vec<String>),
}

struct Card {
    owner: WeakEntity<SheprdWindow>,
    data: Rc<RulerData>,
    index: usize,
    patch: Patch,
}

impl Card {
    fn toggle(&mut self, cx: &mut Context<Self>) {
        if matches!(self.patch, Patch::Loading) {
            return;
        }
        if !matches!(self.patch, Patch::Closed) {
            self.patch = Patch::Closed;
            cx.notify();
            return;
        }
        let Some(history) = self.data.history.as_ref() else {
            return;
        };
        let Some(checkpoint) = self
            .data
            .rows
            .get(self.index)
            .and_then(|row| history.links.get(&row.entry))
            .cloned()
        else {
            return;
        };
        let checkout = history.target.checkout.clone();
        self.patch = Patch::Loading;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let patch = cx
                .background_executor()
                .spawn(async move { read_patch(&checkout, &checkpoint) })
                .await;
            let _ = this.update(cx, |card, cx| {
                card.patch = patch;
                cx.notify();
            });
        })
        .detach();
    }

    fn actions(
        &self,
        history: &Rc<History>,
        entry: EntryId,
        linked: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let jump_history = history.clone();
        let restore_history = history.clone();
        let button = |id: &'static str| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .role(Role::Button)
                .rounded(px(corners::CONTROL))
                .px(px(6.))
                .py(px(5.))
                .cursor_pointer()
                .hover(|b| b.bg(rgb(theme.active)))
        };
        div()
            .flex()
            .items_center()
            .justify_between()
            .border_t_1()
            .border_color(rgb(theme.active))
            .pt(px(6.))
            .child(
                button("turn-jump")
                    .text_color(rgb(theme.primary()))
                    .child(fl!("checkpoints-jump"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        let _ = this.owner.update(cx, |owner, cx| {
                            if owner
                                .chat_turns
                                .history
                                .as_ref()
                                .is_some_and(|h| h.target == jump_history.target)
                            {
                                owner.go_to_chat_turn(&jump_history.stamp.pane, entry.0, cx);
                            }
                        });
                    })),
            )
            .when(linked, |bar| {
                bar.child(
                    button("turn-restore")
                        .child(fl!("checkpoints-before"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            let _ = this.owner.update(cx, |owner, cx| {
                                owner.open_turn_history(&restore_history, Some(entry), window, cx)
                            });
                        })),
                )
            })
    }
}

fn read_patch(checkout: &Checkout, checkpoint: &Checkpoint) -> Patch {
    let Some(link) = &checkpoint.turn else {
        return Patch::Failed;
    };
    let Ok(bytes) = direct::diff(
        checkout,
        &link.before,
        Some(&checkpoint.id),
        direct::here_bytes,
    ) else {
        return Patch::Failed;
    };
    let text = String::from_utf8_lossy(&bytes);
    let mut lines = text
        .lines()
        .take(257)
        .map(|line| safe_text(line, 300))
        .collect::<Vec<_>>();
    if lines.len() > 256 {
        lines.pop();
        lines.push(fl!("checkpoints-truncated"));
    }
    Patch::Ready(lines)
}

impl Render for Card {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(owner) = self.owner.upgrade() else {
            return div();
        };
        let theme = owner.read(cx).theme.clone();
        let Some(row) = self.data.rows.get(self.index) else {
            return div();
        };
        let checkpoint = self
            .data
            .checkpoint(row.entry)
            .filter(|_| row.hidden.is_none());
        let automated = row.hidden.is_none() && !row.personal;
        let mut label = if row.hidden.is_none() && row.label.is_empty() {
            "…".to_owned()
        } else {
            row.label.clone()
        };
        let mut detail = None;
        if let Some(hidden) = row.hidden {
            let gap = marker("", hidden);
            label = gap["label"].as_str().unwrap_or_default().to_owned();
            detail = gap["summary"].as_str().map(str::to_owned);
        }
        let green = rgb(theme.ink(theme.palette[2]));
        let red = rgb(theme.ink(theme.palette[1]));
        let amber = theme.ink(theme.palette[3]);
        let amber_wash = crate::config::mix(theme.surface, amber, 16);
        let muted = rgb(theme.subtext());
        let timestamp = checkpoint.and_then(|cp| {
            chrono::DateTime::from_timestamp(cp.created, 0).map(|date| {
                format!(
                    "  ·  {}",
                    date.with_timezone(&chrono::Local).format("%H:%M")
                )
            })
        });
        let header = if row.hidden.is_some() {
            None
        } else if automated {
            Some(
                div()
                    .debug_selector(|| "turn-card-automated".into())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_color(rgb(amber))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(div().size(px(6.)).rounded_full().bg(rgb(amber)))
                            .child(fl!("chat-first-prompt"))
                            .when_some(timestamp, |header, time| {
                                header.child(
                                    div()
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(muted)
                                        .child(time),
                                )
                            }),
                    )
                    .child(
                        div()
                            .px(px(6.))
                            .py(px(1.))
                            .rounded(px(corners::CONTROL))
                            .bg(rgb(amber_wash))
                            .text_color(rgb(amber))
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(fl!("chat-first-prompt-automated")),
                    ),
            )
        } else {
            let text = match self.data.total {
                Some(total) if total > 1 => format!("{}/{total}", row.number),
                _ => fl!("chat-you"),
            };
            Some(
                div()
                    .text_color(muted)
                    .child(text)
                    .when_some(timestamp, |header, time| header.child(time)),
            )
        };
        let mut card = div()
            .flex()
            .flex_col()
            .gap(px(7.))
            .w(px(338.).min(window.viewport_size().width * 0.9))
            .bg(rgb(theme.surface))
            .text_color(rgb(theme.foreground))
            .border_1()
            .border_color(rgb(theme.active))
            .rounded(px(corners::CONTROL + 5.))
            .shadow_lg()
            .p(px(12.))
            .text_size(px(12.))
            .line_height(px(17.))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(header)
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_clamp(7)
                    .text_ellipsis()
                    .child(label),
            )
            .when_some(detail, |card, detail| {
                card.child(
                    div()
                        .line_clamp(3)
                        .text_ellipsis()
                        .text_color(muted)
                        .child(detail),
                )
            });
        if let Some(cp) = checkpoint {
            let diff = cp.diff;
            let action = match self.patch {
                Patch::Closed => fl!("checkpoints-diff"),
                Patch::Loading => fl!("checkpoints-reading"),
                _ => fl!("checkpoints-hide"),
            };
            card = card.child(
                div()
                    .id("turn-diff")
                    .debug_selector(|| "turn-diff".into())
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .py(px(5.))
                    .border_t_1()
                    .border_color(rgb(theme.active))
                    .cursor_pointer()
                    .child(
                        div()
                            .text_color(green)
                            .child(format!("+{}", diff.additions)),
                    )
                    .child(div().text_color(red).child(format!("−{}", diff.deletions)))
                    .child(
                        div()
                            .flex_1()
                            .child(fl!("checkpoints-changes", count = diff.files)),
                    )
                    .child(div().text_color(rgb(theme.primary())).child(action))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle(cx)
                    })),
            );
            match &self.patch {
                Patch::Ready(lines) => {
                    card = card.child(
                        div()
                            .id("turn-patch")
                            .max_h(px(190.))
                            .overflow_y_scroll()
                            .text_size(px(11.))
                            .children(lines.iter().map(|line| {
                                let color = match line.as_bytes().first() {
                                    Some(b'+') => green,
                                    Some(b'-') => red,
                                    _ => muted,
                                };
                                div().text_color(color).child(line.clone())
                            })),
                    );
                }
                Patch::Failed => card = card.child(fl!("checkpoints-unavailable")),
                _ => {}
            }
        }
        card.when_some(self.data.history.as_ref(), |card, history| {
            card.child(self.actions(history, row.entry, checkpoint.is_some(), &theme, cx))
        })
    }
}
