//! The live display drawn in a chat like an image: the device's screen at
//! its own aspect, with a caption line naming it and holding its controls.

use super::{STREAM_LEASE_TTL, retire, stream_spec, target_icon, viewer_id, watch, watch_mut};
use crate::{
    SheprdWindow,
    chat::{
        chats::ChatPane,
        view::{
            Hues,
            machine::ripple::{RIPPLE_DURATION, paint_click_ripple},
        },
    },
    config::corners,
    display::{actions, discovery, live, stream},
    i18n::fl,
    machine::{
        live::{ActionKind, StreamMode},
        stream::StreamStatus,
    },
    notifications::safe_text,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::screen::{DisplayDescriptor, DisplayKind};
use std::{sync::Arc, time::Duration};

/// Screen heights, compact and expanded. The width follows the screen.
const COMPACT_HEIGHT: f32 = 320.;
const TALL_HEIGHT: f32 = 600.;
const CAPTION_HEIGHT: f32 = 28.;
const MIN_WIDTH: f32 = 180.;
const ACTION_PILL_DURATION: Duration = Duration::from_secs(3);

/// Width over height of the screen: the frame's, else what discovery said,
/// else a typical phone or desktop.
fn aspect(frame_size: (u32, u32), active: &DisplayDescriptor) -> f32 {
    let measured = match frame_size {
        (w, h) if w > 0 && h > 0 => Some((w, h)),
        _ => active
            .width
            .zip(active.height)
            .filter(|&(w, h)| w > 0 && h > 0),
    };
    match (measured, active.kind) {
        (Some((w, h)), _) => w as f32 / h as f32,
        (None, DisplayKind::AndroidDevice) => 9. / 19.5,
        (None, DisplayKind::HostDisplay) => 16. / 10.,
    }
}

impl SheprdWindow {
    /// The viewer for `chat`'s open display, or `None` when it has none.
    pub(super) fn render_display_viewer(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let detected = actions::latest_from_transcript(chat.session.transcript());
        let (route, available, active) = self.resolve_chat_displays(chat, detected.as_ref(), cx)?;
        let pane_id = chat.target.pane_id.clone();
        let recent_action = live::last_action(&route, &active.id, cx);

        let (tall, mode, mut frame, mut frame_size, mut frame_bytes, mut backend, mut problem) = {
            let watch = watch(&pane_id, cx).filter(|w| w.open)?;
            (
                watch.tall,
                watch.mode,
                watch.frame.clone(),
                watch.frame_size,
                watch.frame_bytes,
                watch.backend.clone(),
                watch.problem.clone(),
            )
        };
        let schedule_pill_clear = recent_action.as_ref().is_some_and(|action| {
            action.at.elapsed() < ACTION_PILL_DURATION
                && watch_mut(&pane_id, cx).is_some_and(|w| {
                    let new = action.seq > w.last_pill_timer_seq;
                    w.last_pill_timer_seq = w.last_pill_timer_seq.max(action.seq);
                    new
                })
        });
        if schedule_pill_clear {
            let handle = cx.entity().downgrade();
            cx.spawn(async move |_, cx: &mut AsyncApp| {
                cx.background_executor().timer(ACTION_PILL_DURATION).await;
                let _ = handle.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }

        let mut idle = false;
        if mode != StreamMode::Paused && active.online {
            self.ensure_display_lease_timer(&pane_id, cx);
            let (snap, detected_backend) = stream::subscribe(
                &viewer_id(&pane_id),
                &route,
                &active.id,
                stream_spec(mode, tall),
                STREAM_LEASE_TTL,
                cx,
            );
            if detected_backend.is_some() {
                backend = detected_backend;
            }
            match snap.status {
                StreamStatus::Streaming | StreamStatus::Connecting => {
                    if let Some(streamed) = snap.frame {
                        frame = Some(streamed.texture.clone());
                        frame_size = (streamed.width, streamed.height);
                        frame_bytes = streamed.jpeg.len();
                        problem = None;
                        idle = streamed.received_at.elapsed() > Duration::from_secs(2);
                        // Kept so pausing freezes the last image.
                        let released = watch_mut(&pane_id, cx).and_then(|w| {
                            w.frame_size = frame_size;
                            w.frame_bytes = frame_bytes;
                            w.backend = backend.clone();
                            w.problem = None;
                            std::mem::replace(&mut w.frame, frame.clone())
                        });
                        retire(
                            released.filter(|old| !Arc::ptr_eq(old, &streamed.texture)),
                            cx,
                        );
                    }
                }
                StreamStatus::Unsupported => {
                    problem = Some(fl!("chat-display-update-acp"));
                }
                StreamStatus::Failed(msg) => {
                    problem = Some(msg);
                }
                StreamStatus::Stopped => {}
            }
        } else if !active.online {
            problem = Some(if active.state == "unauthorized" {
                fl!(
                    "chat-display-unauthorized",
                    name = safe_text(&active.label, 32)
                )
            } else {
                fl!("chat-display-offline", name = safe_text(&active.label, 32))
            });
        }

        let theme = &self.theme;
        let hues = Hues::of(theme);
        let status_dot = match (mode, active.online) {
            (StreamMode::Paused, _) => theme.muted,
            (_, false) if active.state == "unauthorized" => hues.yellow,
            (_, false) => theme.muted,
            (_, true) if idle => hues.blue,
            (_, true) => hues.green,
        };
        let backend_suffix = backend
            .as_deref()
            .map(|b| format!(" · {b}"))
            .unwrap_or_default();
        let status_text = match (mode, active.online) {
            (StreamMode::Paused, _) => fl!("chat-vm-paused"),
            (_, false) => safe_text(&active.state, 20),
            (StreamMode::Slow, _) => {
                let base = if frame_bytes > 0 {
                    fl!("chat-vm-slow-size", kb = frame_bytes.div_ceil(1024))
                } else {
                    fl!("chat-vm-slow")
                };
                format!("{base}{backend_suffix}")
            }
            (StreamMode::Live, _) => {
                let base = if idle {
                    fl!("chat-vm-idle")
                } else if frame_bytes > 0 {
                    fl!("chat-vm-live-size", kb = frame_bytes.div_ceil(1024))
                } else {
                    fl!("chat-vm-live")
                };
                format!("{base}{backend_suffix}")
            }
        };

        let small_btn = |id: SharedString| {
            div()
                .id(id)
                .flex_none()
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(6.))
                .h(px(22.))
                .rounded(px(corners::CONTROL))
                .text_size(self.chat_small_text())
                .text_color(rgb(theme.subtext()))
                .cursor_pointer()
                .hover(|b| b.bg(rgb(theme.active)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };

        let switcher: Vec<AnyElement> = if available.len() > 1 {
            available
                .iter()
                .take(4)
                .map(|item| {
                    let selected = item.id == active.id;
                    let sw_pane = pane_id.clone();
                    let sw_route = route.clone();
                    let sw_id = item.id.clone();
                    small_btn(SharedString::from(format!(
                        "chat-disp-sw-{pane_id}-{}",
                        item.id
                    )))
                    .when(selected, |b| b.bg(rgb(theme.active)))
                    .child(svg().path(target_icon(item.kind)).size(px(11.)).text_color(
                        if selected {
                            crate::menu::accent(theme)
                        } else {
                            rgb(theme.subtext())
                        },
                    ))
                    .child(safe_text(&item.label, 16))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.open_chat_display_panel(
                            &sw_pane,
                            sw_route.clone(),
                            sw_id.clone(),
                            true,
                            cx,
                        );
                    }))
                    .into_any_element()
                })
                .collect()
        } else {
            Vec::new()
        };

        let speed_pane = pane_id.clone();
        let speed_btn = small_btn(SharedString::from(format!("chat-disp-speed-{pane_id}")))
            .child(match mode {
                StreamMode::Slow => fl!("chat-vm-mode-slow"),
                StreamMode::Live | StreamMode::Paused => fl!("chat-vm-mode-live"),
            })
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                if let Some(w) = watch_mut(&speed_pane, cx) {
                    let next = if w.mode == StreamMode::Slow {
                        StreamMode::Live
                    } else {
                        StreamMode::Slow
                    };
                    w.mode = next;
                    w.resume_mode = next;
                }
                cx.notify();
            }));

        let pause_pane = pane_id.clone();
        let pause_route = route.clone();
        let pause_target = active.id.clone();
        let pause_btn = small_btn(SharedString::from(format!("chat-disp-pause-{pane_id}")))
            .child(if mode == StreamMode::Paused {
                fl!("chat-vm-resume")
            } else {
                fl!("chat-vm-pause")
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                let mut paused_now = false;
                if let Some(w) = watch_mut(&pause_pane, cx) {
                    if w.mode == StreamMode::Paused {
                        w.mode = w.resume_mode;
                    } else {
                        w.resume_mode = w.mode;
                        w.mode = StreamMode::Paused;
                        w.lease_task_running = false;
                        paused_now = true;
                    }
                }
                if paused_now {
                    stream::unsubscribe(&viewer_id(&pause_pane), &pause_route, &pause_target, cx);
                } else {
                    this.ensure_display_lease_timer(&pause_pane, cx);
                }
                cx.notify();
            }));

        let size_pane = pane_id.clone();
        let size_btn = small_btn(SharedString::from(format!("chat-disp-size-{pane_id}")))
            .child(if tall {
                fl!("chat-vm-compact")
            } else {
                fl!("chat-vm-expand")
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                let anchor = watch_mut(&size_pane, cx).and_then(|w| {
                    w.tall = !w.tall;
                    w.anchor
                });
                this.remeasure_display_rows(&size_pane, [anchor, None]);
                cx.notify();
            }));

        let refresh_route = route.clone();
        let refresh_btn = small_btn(SharedString::from(format!("chat-disp-ref-{pane_id}")))
            .child(
                svg()
                    .path("icons/refresh.svg")
                    .size(px(11.))
                    .text_color(rgb(theme.subtext())),
            )
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                discovery::refresh_route(refresh_route.clone(), true, cx);
            }));

        let close_pane = pane_id.clone();
        let close_btn = small_btn(SharedString::from(format!("chat-disp-close-{pane_id}")))
            .child(
                svg()
                    .path("icons/close.svg")
                    .size(px(10.))
                    .text_color(rgb(theme.subtext())),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.close_chat_display_panel(&close_pane, cx);
            }));

        let screen_height = if tall { TALL_HEIGHT } else { COMPACT_HEIGHT };
        let screen_width = (screen_height * aspect(frame_size, &active)).max(MIN_WIDTH);
        let body = match frame {
            Some(frame) => img(frame)
                .size_full()
                .object_fit(ObjectFit::Contain)
                .into_any_element(),
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .px(px(12.))
                .text_center()
                .text_size(self.chat_small_text())
                .text_color(rgb(theme.muted))
                .child(problem.clone().unwrap_or_else(|| {
                    fl!("chat-vm-connecting", name = safe_text(&active.label, 40))
                }))
                .into_any_element(),
        };

        let active_pill = recent_action
            .as_ref()
            .filter(|a| a.at.elapsed() < ACTION_PILL_DURATION)
            .map(|a| a.label.clone());
        let active_ripple = recent_action.as_ref().and_then(|a| {
            let elapsed = a.at.elapsed();
            if elapsed < RIPPLE_DURATION
                && let ActionKind::Click { x, y, count } = a.kind
                && frame_size.0 > 0
                && frame_size.1 > 0
            {
                Some((x, y, count, elapsed))
            } else {
                None
            }
        });
        let accent_color = crate::menu::accent(theme);

        let screen = div()
            .debug_selector(|| "chat-display-screen".into())
            .w(px(screen_width))
            .max_w_full()
            .h(px(screen_height))
            .relative()
            .overflow_hidden()
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.surface))
            .child(body)
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, (), window, _| {
                        if let Some((x, y, count, elapsed)) = active_ripple {
                            paint_click_ripple(
                                bounds,
                                frame_size,
                                x,
                                y,
                                count,
                                elapsed,
                                accent_color.into(),
                                window,
                            );
                        }
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
            .when_some(active_pill, |screen, label| {
                screen.child(
                    div()
                        .absolute()
                        .bottom(px(8.))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .px(px(10.))
                                .py(px(4.))
                                .rounded(px(999.))
                                .bg(rgb(theme.surface))
                                .border_1()
                                .border_color(rgb(theme.active))
                                .text_size(self.chat_small_text())
                                .text_color(rgb(theme.foreground))
                                .child(div().size(px(6.)).rounded_full().bg(accent_color))
                                .child(safe_text(&label, 48)),
                        ),
                )
            });

        let caption = div()
            .h(px(CAPTION_HEIGHT))
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(self.chat_small_text())
            .text_color(rgb(theme.muted))
            .child(div().size(px(6.)).rounded_full().bg(rgb(status_dot)))
            .when(switcher.is_empty(), |bar| {
                bar.child(
                    svg()
                        .path(target_icon(active.kind))
                        .size(px(11.))
                        .text_color(rgb(theme.subtext())),
                )
                .child(
                    div()
                        .text_color(rgb(theme.subtext()))
                        .truncate()
                        .child(safe_text(&active.label, 28)),
                )
            })
            .children(switcher)
            .child(div().min_w_0().truncate().child(status_text))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .child(refresh_btn)
                    .child(speed_btn)
                    .child(pause_btn)
                    .child(size_btn)
                    .child(close_btn),
            );

        Some(
            div()
                .debug_selector(|| "chat-display-panel".into())
                .w_full()
                .flex()
                .flex_col()
                .child(screen)
                .child(caption)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{DisplayDescriptor, DisplayKind, aspect};

    fn android(width: Option<u32>, height: Option<u32>) -> DisplayDescriptor {
        DisplayDescriptor {
            id: "android:emulator-5554".into(),
            kind: DisplayKind::AndroidDevice,
            label: "Pixel".into(),
            state: "device".into(),
            online: true,
            serial: Some("emulator-5554".into()),
            model: None,
            transport: None,
            width,
            height,
        }
    }

    #[test]
    fn the_screen_takes_the_frames_shape_then_discoverys_then_a_phones() {
        let known = android(Some(1080), Some(2400));
        assert_eq!(aspect((800, 400), &known), 2.);
        assert_eq!(aspect((0, 0), &known), 1080. / 2400.);
        assert_eq!(aspect((0, 0), &android(None, None)), 9. / 19.5);
    }
}
