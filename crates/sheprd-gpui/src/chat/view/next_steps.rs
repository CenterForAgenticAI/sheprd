//! The agent's suggested next messages (`::next`) as chips above the
//! composer: a click sends one, a hold or Alt-click starts a draft,
//! subsequent clicks add to it, and ✕ puts them all away until the next reply. After
//! Stop the same row can return the original prompt to the composer. A suggestion
//! naming a text shortcut shows its title and sends its text.

mod hover;

use crate::chat::{
    chats::{ChatPane, Menu},
    next_steps::{Chip, Draft, Offer, current, stopped},
    shortcuts::run::Ran,
    view::shortcuts::TEXT_SHORTCUT_ICON,
};
use crate::i18n::fl;
use crate::{
    SheprdWindow,
    config::{corners, mix},
    motion,
    notifications::safe_text,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{Command, EntryId, run_step};
use sheprd_remote_control::control::{autopilot::Phase, recommendations::Recommendations};
use std::time::Duration;

const HOLD: Duration = Duration::from_millis(450);
type Activate = Box<dyn Fn(&bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
struct NextButton {
    button: Stateful<Div>,
    adding: bool,
    activate: Activate,
    index: usize,
    runs: bool,
    fill: u32,
    hovered: u32,
    ink: u32,
}

impl RenderOnce for NextButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let hover = window.use_keyed_state(("next-hover", self.index), cx, |_, _| {
            hover::Hover::default()
        });
        let (amount, offset, moving) = hover.read(cx).frame(motion::now(), cx.reduce_motion());
        if moving {
            window.request_animation_frame();
        }
        let fill = mix(self.fill, self.hovered, (amount * 100.).round() as u32);
        let press = window.use_keyed_state(("next-press", self.index), cx, |_, _| None);
        let down = press.clone();
        let cancel = press.clone();
        let adding = self.adding
            || press
                .read(cx)
                .is_some_and(|at| cx.background_executor().now() >= at);
        self.button
            .active(|style| style.opacity(0.7))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cx.stop_propagation();
                if self.adding {
                    return;
                }
                down.update(cx, |deadline, cx| {
                    let at = cx.background_executor().now() + HOLD;
                    *deadline = Some(at);
                    // Show + when a release will add instead of sending.
                    let timer = cx.background_executor().timer(HOLD);
                    cx.spawn(async move |press, cx| {
                        timer.await;
                        let _ = press.update(cx, |deadline, cx| {
                            if *deadline == Some(at) {
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                });
            })
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                if cancel.read(cx).is_some() {
                    cancel.update(cx, |deadline, cx| {
                        *deadline = None;
                        cx.notify();
                    });
                }
            })
            .on_click(move |event, window, cx| {
                cx.stop_propagation();
                let held = press.update(cx, |deadline, cx| {
                    cx.notify();
                    deadline
                        .take()
                        .is_some_and(|at| cx.background_executor().now() >= at)
                });
                (self.activate)(&(self.adding || held || event.modifiers().alt), window, cx);
            })
            .bg(rgb(fill))
            .when(self.index == 0, |button| button.border_color(rgb(fill)))
            .on_hover(move |inside, _, cx| {
                hover.update(cx, |hover, cx| {
                    hover.set(*inside, motion::now(), cx.reduce_motion());
                    cx.notify();
                });
            })
            .child(
                svg()
                    .when(self.runs, |icon| {
                        icon.debug_selector(|| format!("chat-next-runs-{}", self.index))
                    })
                    .flex_none()
                    .path(if adding {
                        "icons/plus.svg"
                    } else if self.runs {
                        "icons/terminal.svg"
                    } else {
                        "icons/arrow-up.svg"
                    })
                    .size(px(10.))
                    .text_color(rgb(self.ink))
                    .with_transformation(Transformation::translate(point(px(0.), px(offset)))),
            )
    }
}

struct Shown {
    offer: Offer,
    chips: Vec<Chip>,
    keys: Vec<String>,
    adding: bool,
}

impl ChatPane {
    pub(super) fn can_agree(&self, id: EntryId) -> bool {
        self.session.live()
            && !self.session.sending_prompt()
            && self.uploading == 0
            && self.attachments.is_empty()
            && sheprd_chat_protocol::reaction::latest(self.session.transcript()) == Some(id)
    }
}

impl SheprdWindow {
    fn shown_next_steps(&self, chat: &ChatPane, cx: &App) -> Option<Shown> {
        if matches!(chat.menu, Some(Menu::Suggestions(_)))
            || !chat.attachments.is_empty()
            || chat.uploading > 0
            || super::autopilot::hides_chips(&chat.autopilot.phase())
        {
            return None;
        }
        let input = chat.composer.as_ref()?.read(cx);
        if input.is_composing() {
            return None;
        }
        let adding = !input.text().is_empty();
        let draft = chat
            .next
            .draft
            .as_ref()
            .filter(|draft| draft.text == input.text());
        if adding && draft.is_none() {
            return None;
        }
        let live = self.chat_recommendations(chat, cx);
        let (offer, mut chips) = current(
            chat.session.transcript(),
            chat.next.dismissed,
            &chat.next.hidden_hints,
            &live,
            &crate::text_shortcuts::Store::current(cx),
        )?;
        if let Some(draft) = draft {
            if draft.entry != offer.entry {
                return None;
            }
            chips.retain(|chip| draft.remaining(chip));
        }
        let keys = live.hints.into_iter().map(|hint| hint.key).collect();
        (!chips.is_empty()).then_some(Shown {
            offer,
            chips,
            keys,
            adding,
        })
    }

    pub(super) fn render_chat_next_steps(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let Shown {
            offer,
            chips,
            keys,
            adding,
        } = self.shown_next_steps(chat, cx)?;
        let auto = chat.autopilot.phase();
        let theme = &self.theme;
        let small = self.chat_small_text();
        let pane_id = chat.target.pane_id.clone();
        let dismissed_in = pane_id.clone();
        let entry = offer.entry;
        let continues = offer.continues;
        let switch =
            (!adding && auto == Phase::Off).then(|| self.render_chat_autopilot_switch(chat, cx));
        let all = (chips.len() > 1).then(|| {
            let pane_id = pane_id.clone();
            let choices = chips.clone();
            div()
                .id("chat-next-all")
                .debug_selector(|| "chat-next-all".into())
                .text_size(small)
                .text_color(rgb(theme.primary()))
                .px(px(6.))
                .py(px(4.))
                .rounded(px(corners::CONTROL))
                .cursor_pointer()
                .hover(|style| style.bg(rgb(theme.active)))
                .active(|style| style.opacity(0.7))
                .child(fl!("chat-next-all"))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.add_chat_next_steps(&pane_id, entry, &choices, window, cx);
                }))
        });
        let chips = chips.into_iter().enumerate().map(|(index, chip)| {
            let main = index == 0;
            let (fill, hovered, ink) = if main {
                let fill = theme.primary();
                (fill, mix(fill, theme.foreground, 12), theme.text_on(fill))
            } else {
                (theme.surface, theme.active, theme.foreground)
            };
            let pane_id = pane_id.clone();
            let command = chip.runs(chat.session.transcript());
            let runs = command.is_some();
            let button = div()
                .id(("chat-next", index))
                .debug_selector(move || format!("chat-next-{index}"))
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(10.))
                .py(px(4.))
                .max_w(px(420.))
                .rounded(px(corners::CONTROL))
                .border_1()
                .border_color(rgb(theme.active))
                .text_size(small)
                .text_color(rgb(ink))
                .cursor_pointer()
                .when(chip.shortcut.is_some(), |button| {
                    button.child(
                        svg()
                            .path(TEXT_SHORTCUT_ICON)
                            .id("shortcut-icon")
                            .debug_selector(move || format!("chat-next-shortcut-{index}"))
                            .role(Role::Image)
                            .aria_label(fl!("chat-shortcuts-button"))
                            .flex_none()
                            .size(small)
                            .text_color(rgb(ink)),
                    )
                })
                .child(div().min_w_0().child(safe_text(&chip.label, 200)))
                // The label says what a click does; hovering shows the
                // command it runs, word for word.
                .when_some(command, |button, line| {
                    let line = safe_text(&line, run_step::MAX_LINE);
                    button
                        .role(Role::Button)
                        .aria_label(format!("{}. {line}", safe_text(&chip.label, 200)))
                        .tooltip(self.chat_hint(line.to_string()))
                });
            NextButton {
                runs,
                button,
                adding,
                activate: Box::new(cx.listener(move |this, edit: &bool, window, cx| {
                    if *edit {
                        this.add_chat_next_steps(
                            &pane_id,
                            entry,
                            std::slice::from_ref(&chip),
                            window,
                            cx,
                        );
                    } else {
                        this.send_chat_next_step(&pane_id, entry, &chip, window, cx);
                    }
                })),
                index,
                fill,
                hovered,
                ink,
            }
        });
        let dismiss = div()
            .id("chat-next-dismiss")
            .debug_selector(|| "chat-next-dismiss".into())
            .flex_none()
            .size(px(22.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .hover(|button| button.bg(rgb(theme.active)))
            .child(
                svg()
                    .path("icons/close.svg")
                    .size(px(9.))
                    .text_color(rgb(theme.subtext())),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.dismiss_chat_next_steps(&dismissed_in, entry, &keys, cx);
            }));
        let row = div()
            .id(SharedString::from(format!(
                "next-steps-{pane_id}-{}",
                entry.0
            )))
            .debug_selector(|| "chat-next-steps".into())
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .px(px(4.));
        if continues {
            let row = row.justify_end();
            let transcript = chat.session.transcript();
            if adding
                || !matches!(
                    transcript.entry(entry).map(|e| &e.kind),
                    Some(sheprd_chat_protocol::EntryKind::Turn(_))
                )
            {
                return Some(row.children(chips));
            }
            let dismiss = dismiss
                .role(Role::Button)
                .aria_label(fl!("chat-next-keep-stopped"))
                .tooltip(self.chat_hint(fl!("chat-next-keep-stopped")));
            if stopped::prompt(transcript, entry).is_none() {
                return Some(row.children(chips).child(dismiss));
            }
            let edit_pane = pane_id.clone();
            let edit = div()
                .id("chat-next-edit-prompt")
                .debug_selector(|| "chat-next-edit-prompt".into())
                .role(Role::Button)
                .aria_label(fl!("chat-next-edit-prompt"))
                .text_size(small)
                .text_color(rgb(theme.primary()))
                .px(px(8.))
                .py(px(4.))
                .rounded(px(corners::CONTROL))
                .cursor_pointer()
                .hover(|style| style.bg(rgb(theme.active)))
                .active(|style| style.opacity(0.7))
                .child(fl!("chat-next-edit-prompt"))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.edit_stopped_prompt(&edit_pane, entry, window, cx);
                }));
            return Some(row.child(edit).children(chips).child(dismiss));
        }
        Some(
            row.children(switch)
                .child(
                    div()
                        .text_size(small)
                        .text_color(rgb(theme.subtext()))
                        .child(if adding {
                            fl!("chat-next-add")
                        } else {
                            fl!("chat-next-label")
                        }),
                )
                .children(chips)
                .children(all)
                .child(dismiss)
                .when(!adding, |row| {
                    row.child(
                        div()
                            .text_size(small)
                            .text_color(rgb(theme.muted))
                            .child(fl!("chat-next-hint")),
                    )
                }),
        )
    }

    /// Sends `chip`, one of `entry`'s suggestions, as the next prompt, as
    /// if typed and sent, counting a use of the shortcut it names. Once
    /// sent, `entry`'s chips go away at once, before the prompt reaches the
    /// transcript, so a second click sends nothing. True when this chat's
    /// window now asks or says something about a shortcut instead.
    pub(crate) fn send_chat_next_step(
        &mut self,
        pane_id: &str,
        entry: EntryId,
        chip: &Chip,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(chat) = self.chats.pane(pane_id) else {
            return false;
        };
        let runs = chip.runs(chat.session.transcript()).is_some();
        let live = self.chat_recommendations(chat, cx);
        let Some((offer, chips)) = current(
            chat.session.transcript(),
            chat.next.dismissed,
            &chat.next.hidden_hints,
            &live,
            &crate::text_shortcuts::Store::current(cx),
        ) else {
            return false;
        };
        if offer.entry != entry
            || !chips.contains(chip)
            || !chat.attachments.is_empty()
            || chat
                .composer
                .as_ref()
                .is_some_and(|input| !input.read(cx).text().is_empty())
        {
            return false;
        }
        if let Some(line) = &chip.run {
            // Keep a legacy runner's chip a command. Falling back to a
            // message here would send its shell text to the agent.
            if !chat.session.transcript().runs_private_commands() {
                self.show_flash(
                    crate::window::Flash::warning(fl!("chat-run-unsupported")),
                    cx,
                );
                return false;
            }
            self.run_chat_next_step(pane_id, entry, line, live, cx);
            return false;
        }
        if let Some(id) = &chip.shortcut {
            let again = (pane_id.to_owned(), chip.clone());
            let shortcut = (id.as_str(), chip.label.as_str(), chip.text.as_str());
            if runs
                && self.asks_before_running(
                    pane_id,
                    shortcut,
                    window,
                    cx,
                    move |this, window, cx| {
                        let (pane_id, chip) = again;
                        this.send_chat_next_step(&pane_id, entry, &chip, window, cx);
                    },
                )
            {
                return true;
            }
            match self.run_shortcut(pane_id, id, &chip.text, Some(entry), cx) {
                Ran::Sends => {}
                Ran::Failed => return true,
                Ran::Started => {
                    self.answer_chat_next_step(pane_id, entry, live);
                    return false;
                }
            }
        }
        self.send_chat_quick_reply(
            pane_id,
            entry,
            &chip.text,
            chip.shortcut.as_deref(),
            live,
            cx,
        );
        false
    }

    pub(super) fn agree_with_reply(
        &mut self,
        pane_id: &str,
        entry: EntryId,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = self
            .chats
            .pane(pane_id)
            .filter(|chat| chat.can_agree(entry))
        else {
            return;
        };
        let live = self.chat_recommendations(chat, cx);
        self.send_chat_quick_reply(
            pane_id,
            entry,
            sheprd_chat_protocol::reaction::AGREE,
            None,
            live,
            cx,
        );
    }

    fn send_chat_quick_reply(
        &mut self,
        pane_id: &str,
        entry: EntryId,
        text: &str,
        shortcut: Option<&str>,
        live: Recommendations,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return;
        };
        if pane.uploading > 0 {
            return;
        }
        pane.history.push(text, pane.session.transcript());
        let mut origin = pane.target.origin(cx);
        // The agent hears the order this use makes; the count itself is
        // saved only once the prompt went.
        if let Some(id) = shortcut {
            origin.shortcuts = crate::text_shortcuts::Store::hints_after_use(cx, id);
        }
        let origin = Some(origin);
        pane.error = match crate::day_journal::send_chat(
            pane,
            Command::Prompt {
                attachments: Vec::new(),
                origin,
                text: text.to_owned(),
            },
        ) {
            Ok(_) => {
                pane.autopilot.person_sent();
                crate::chat::autopilot::forget(&pane.chat_target);
                pane.next.dismissed = Some(entry);
                pane.next.hidden_hints = live.hints.into_iter().map(|hint| hint.key).collect();
                if let Some(id) = shortcut {
                    crate::text_shortcuts::Store::record_use(cx, id);
                }
                None
            }
            Err(error) => Some(crate::i18n::Localize::localize(&error)),
        };
        cx.notify();
    }

    /// Runs `line`, one of `entry`'s suggestions, where the chat runs. The
    /// agent is not prompted; the chips go away as for one sent.
    fn run_chat_next_step(
        &mut self,
        pane_id: &str,
        entry: EntryId,
        line: &str,
        live: Recommendations,
        cx: &mut Context<Self>,
    ) {
        let line = line.to_owned();
        self.chat_send(pane_id, Command::RunCommand { line }, cx);
        self.answer_chat_next_step(pane_id, entry, live);
    }

    /// Puts `entry`'s chips away once one of them ran something.
    fn answer_chat_next_step(&mut self, pane_id: &str, entry: EntryId, live: Recommendations) {
        if let Some(pane) = self.chats.pane_mut(pane_id)
            && pane.error.is_none()
        {
            pane.next.dismissed = Some(entry);
            pane.next.hidden_hints = live.hints.into_iter().map(|hint| hint.key).collect();
        }
    }

    fn add_chat_next_steps(
        &mut self,
        pane_id: &str,
        entry: EntryId,
        choices: &[Chip],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = self.chats.pane(pane_id) else {
            return;
        };
        let Some(shown) = self.shown_next_steps(chat, cx) else {
            return;
        };
        if shown.offer.entry != entry || !choices.iter().all(|chip| shown.chips.contains(chip)) {
            return;
        }
        let previous = chat.next.draft.as_ref().filter(|_| shown.adding);
        let draft = Draft::add(previous, entry, choices, shown.keys);
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return;
        };
        let Some(input) = &pane.composer else { return };
        input.update(cx, |input, cx| {
            let end = input.text().encode_utf16().count();
            let suffix = &draft.text[input.text().len()..];
            input.replace_text_in_range(Some(end..end), suffix, window, cx);
        });
        pane.next.draft = Some(draft);
        window.focus(&input.read(cx).focus.clone(), cx);
        cx.notify();
    }

    fn edit_stopped_prompt(
        &mut self,
        pane_id: &str,
        entry: EntryId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = self.chats.pane(pane_id) else {
            return;
        };
        let Some(shown) = self.shown_next_steps(chat, cx) else {
            return;
        };
        if shown.adding || shown.offer.entry != entry {
            return;
        }
        let Some(text) = stopped::prompt(chat.session.transcript(), entry) else {
            return;
        };
        let text = text.to_owned();
        self.dismiss_chat_next_steps(pane_id, entry, &shown.keys, cx);
        self.edit_chat_next_step(pane_id, &text, window, cx);
    }

    /// Puts `text` in the composer and focuses it, to edit before sending.
    pub(super) fn edit_chat_next_step(
        &mut self,
        pane_id: &str,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(input) = self
            .chats
            .pane(pane_id)
            .and_then(|pane| pane.composer.clone())
        else {
            return;
        };
        input.update(cx, |input, cx| input.set_text_at(text, text.len(), cx));
        let focus = input.read(cx).focus.clone();
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Hides `entry`'s suggestions in `pane_id` until another reply.
    fn dismiss_chat_next_steps(
        &mut self,
        pane_id: &str,
        entry: EntryId,
        keys: &[String],
        cx: &mut Context<Self>,
    ) {
        if let Some(pane) = self.chats.pane_mut(pane_id) {
            pane.next.dismissed = Some(entry);
            pane.next.hidden_hints = keys.to_vec();
            cx.notify();
        }
    }
}
