//! Live virtual machine session viewer inside an ACP chat: a compact header
//! pill when the chat is using a Sheprd VM, and a collapsible inline frame
//! panel with native 20 fps push streaming on local VMs (falling back to
//! adaptive polling for remote/legacy VMs), Muse-style auto-surfacing on agent
//! actions, animated click ripples, and a floating live action pill.
//!
//! Zero frames are captured while the panel is closed, paused, or off screen.

pub(super) mod ripple;
use ripple::{RIPPLE_DURATION, paint_click_ripple};

use super::Hues;
use crate::{
    SheprdWindow,
    browser::{Location, Store},
    chat::chats::ChatPane,
    config::corners,
    i18n::fl,
    machine::{
        live::{self, ActionKind, BoundMachine, Cadence, StreamMode},
        picture::{self, LivePicture},
        stream::{self, StreamSpec, StreamStatus},
    },
    notifications::safe_text,
    teleport::Host,
};
use gpui::{prelude::*, *};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

/// Panel heights for compact and expanded inline viewing.
const COMPACT_HEIGHT: f32 = 240.;
const TALL_HEIGHT: f32 = 420.;
/// Stop capturing if the chat pane has not painted for this long beyond the
/// loop's own poll interval.
const SHOWN_TIMEOUT: Duration = Duration::from_secs(2);

fn watch_visibility_timeout(last_delay: Duration) -> Duration {
    last_delay.saturating_add(SHOWN_TIMEOUT)
}
/// Lease TTL refreshed on each draw for the persistent guest push stream.
const STREAM_LEASE_TTL: Duration = Duration::from_secs(3);
/// How long the floating live action pill lingers after an agent action.
const ACTION_PILL_DURATION: Duration = Duration::from_secs(3);
/// How recently an agent action must have happened to auto-surface the viewer.
const AUTO_SURFACE_WINDOW: Duration = Duration::from_secs(6);

struct Watch {
    machine: String,
    remote: Option<(String, String)>,
    open: bool,
    dismissed: bool,
    tall: bool,
    cadence: Cadence,
    picture: LivePicture,
    frame_size: (u32, u32),
    hash: Option<String>,
    frame_bytes: usize,
    problem: Option<String>,
    drawn: Instant,
    running: bool,
    last_seen_action_seq: u64,
    last_pill_timer_seq: u64,
}

impl Watch {
    fn new(machine: String, remote: Option<(String, String)>) -> Self {
        Self {
            machine,
            remote,
            open: false,
            dismissed: false,
            tall: false,
            cadence: Cadence::default(),
            picture: LivePicture::default(),
            frame_size: (0, 0),
            hash: None,
            frame_bytes: 0,
            problem: None,
            drawn: Instant::now(),
            running: false,
            last_seen_action_seq: 0,
            last_pill_timer_seq: 0,
        }
    }

    /// Returns the texture no longer drawn, for [`picture::release`].
    #[must_use = "pass it to `picture::release`, or its texture is never freed"]
    fn reset_target(
        &mut self,
        machine: String,
        remote: Option<(String, String)>,
    ) -> Option<Arc<RenderImage>> {
        let mut retired = None;
        if self.machine != machine || self.remote != remote {
            self.machine = machine;
            self.remote = remote;
            self.dismissed = false;
            retired = self.picture.clear();
            self.frame_size = (0, 0);
            self.hash = None;
            self.frame_bytes = 0;
            self.problem = None;
            self.cadence.unchanged_streak = 0;
        }
        retired
    }
}

/// Active chat-embedded VM watchers, keyed by chat `pane_id`.
#[derive(Default)]
struct ChatMachineWatches(HashMap<String, Watch>);

impl Global for ChatMachineWatches {}

struct CaptureStep {
    name: String,
    remote: Option<(Host, String, String)>,
    remote_id: Option<String>,
    width: u32,
    quality: u8,
    since: Option<String>,
    tall: bool,
}

fn viewer_id(pane_id: &str) -> String {
    format!("chat:{pane_id}")
}

fn stream_spec(mode: StreamMode, tall: bool) -> StreamSpec {
    match mode {
        StreamMode::Slow => StreamSpec::new(480, 45, 2),
        StreamMode::Live | StreamMode::Paused => {
            if tall {
                StreamSpec::new(1280, 70, 20)
            } else {
                StreamSpec::new(960, 62, 20)
            }
        }
    }
}

impl SheprdWindow {
    fn chat_bound_machine(&self, chat: &ChatPane, cx: &App) -> Option<BoundMachine> {
        let workspace_id = self.browser_key().map(|(_, workspace)| workspace);
        live::for_chat(
            &chat.target.pane_id,
            workspace_id.as_deref(),
            chat.session.transcript(),
            cx,
        )
    }

    fn resolve_remote_host(&self, endpoint: &str) -> Option<(Host, String, String)> {
        let known = self.endpoints.iter().find(|item| item.id == endpoint)?;
        let host = Host::new(&known.connection.target).ok()?;
        Some((host, known.id.clone(), known.label.clone()))
    }

    /// Header pill shown when this chat is using a Sheprd VM. Clicking toggles
    /// the inline live VM session viewer.
    pub(super) fn render_chat_machine_control(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let bound = self.chat_bound_machine(chat, cx)?;
        let pane_id = chat.target.pane_id.clone();
        let open = cx
            .try_global::<ChatMachineWatches>()
            .and_then(|watches| watches.0.get(&pane_id))
            .is_some_and(|watch| watch.open);
        let theme = &self.theme;
        let hues = Hues::of(theme);
        let dot_color = match bound.state.as_str() {
            "running" => hues.green,
            "starting" => hues.yellow,
            _ => theme.muted,
        };
        let ink = if open {
            crate::menu::accent(theme)
        } else {
            rgb(theme.subtext())
        };
        let machine_name = bound.name.clone();
        let remote = bound.remote.clone();
        Some(
            div()
                .id(SharedString::from(format!("chat-vm-{pane_id}")))
                .debug_selector(|| "chat-vm-toggle".into())
                .flex_none()
                .flex()
                .items_center()
                .gap(px(5.))
                .px(px(7.))
                .h(px(22.))
                .rounded(px(corners::CONTROL))
                .when(open, |btn| btn.bg(rgb(theme.active)))
                .text_color(ink)
                .cursor_pointer()
                .hover(|btn| btn.bg(rgb(theme.active)))
                .child(div().size(px(6.)).rounded_full().bg(rgb(dot_color)))
                .child(
                    svg()
                        .path("icons/computer.svg")
                        .size(px(12.))
                        .text_color(ink),
                )
                .child(safe_text(&bound.name, 24))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.toggle_chat_machine_panel(
                        &pane_id,
                        machine_name.clone(),
                        remote.clone(),
                        cx,
                    );
                }))
                .into_any_element(),
        )
    }

    /// Docked inline live VM preview panel rendered under the chat header while
    /// open. Auto-surfaces when the agent actively interacts with the VM unless
    /// the user dismissed it, and uses the native binary push stream locally.
    pub(super) fn render_chat_machine_panel(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let bound = self.chat_bound_machine(chat, cx)?;
        let pane_id = chat.target.pane_id.clone();
        let host_id = bound.remote.as_ref().map(|(id, _)| id.as_str());
        let recent_action = live::last_action(&bound.name, host_id, cx);

        // Muse-style auto-surface: when an agent interacts with a running VM
        // bound to this chat and the user has not dismissed the panel, open it
        // compactly so the user sees live interactions immediately.
        if let Some(action) = recent_action.as_ref()
            && bound.state == "running"
            && action.at.elapsed() < AUTO_SURFACE_WINDOW
        {
            let watches = cx.default_global::<ChatMachineWatches>();
            let watch = watches
                .0
                .entry(pane_id.clone())
                .or_insert_with(|| Watch::new(bound.name.clone(), bound.remote.clone()));
            let retired = watch.reset_target(bound.name.clone(), bound.remote.clone());
            if !watch.open && !watch.dismissed && action.seq > watch.last_seen_action_seq {
                watch.open = true;
                watch.drawn = Instant::now();
            }
            watch.last_seen_action_seq = watch.last_seen_action_seq.max(action.seq);
            picture::release(retired, cx);
        }

        let (
            open,
            tall,
            mode,
            mut frame,
            mut frame_size,
            mut frame_bytes,
            mut problem,
            mut unchanged_streak,
            was_running,
            schedule_pill_clear,
        ) = {
            let watches = cx.default_global::<ChatMachineWatches>();
            let watch = watches.0.get_mut(&pane_id)?;
            if !watch.open {
                return None;
            }
            let schedule_pill_clear = recent_action.as_ref().is_some_and(|a| {
                a.at.elapsed() < ACTION_PILL_DURATION && a.seq > watch.last_pill_timer_seq
            });
            if schedule_pill_clear && let Some(a) = recent_action.as_ref() {
                watch.last_pill_timer_seq = a.seq;
            }
            (
                watch.open,
                watch.tall,
                watch.cadence.mode,
                watch.picture.current(),
                watch.frame_size,
                watch.frame_bytes,
                watch.problem.clone(),
                watch.cadence.unchanged_streak,
                watch.running,
                schedule_pill_clear,
            )
        };
        if !open {
            return None;
        }

        // Schedule a one-shot refresh when the floating action pill expires so
        // it clears cleanly even when the VM screen is completely idle.
        if schedule_pill_clear {
            let handle = cx.entity().downgrade();
            cx.spawn(async move |_, cx: &mut AsyncApp| {
                cx.background_executor().timer(ACTION_PILL_DURATION).await;
                let _ = handle.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }

        // For local running VMs, subscribe to the persistent binary push stream
        // (20 fps damage-driven on macOS; fast wake-on-action on Linux).
        // Fall back to the adaptive polling loop for remote borrowed VMs or
        // older guest agents that do not support `op: "stream"`.
        let mut use_polling = bound.remote.is_some();
        if bound.remote.is_none() && mode != StreamMode::Paused && bound.state == "running" {
            let snap = stream::subscribe(
                &viewer_id(&pane_id),
                &bound.name,
                stream_spec(mode, tall),
                STREAM_LEASE_TTL,
                cx,
            );
            match snap.status {
                StreamStatus::Streaming | StreamStatus::Connecting => {
                    if let Some(streamed) = snap.frame {
                        frame = Some(streamed.texture.clone());
                        frame_size = (streamed.width, streamed.height);
                        frame_bytes = streamed.jpeg.len();
                        problem = None;
                        unchanged_streak =
                            if streamed.received_at.elapsed() > Duration::from_secs(2) {
                                2
                            } else {
                                0
                            };
                        // Persist pushed frame in `Watch` so pausing freezes the last image.
                        if let Some(watch) = cx
                            .default_global::<ChatMachineWatches>()
                            .0
                            .get_mut(&pane_id)
                        {
                            let retired = watch.picture.show(streamed.texture.clone());
                            watch.frame_size = frame_size;
                            watch.frame_bytes = frame_bytes;
                            watch.hash = Some(streamed.hash.clone());
                            watch.problem = None;
                            picture::release(retired, cx);
                        }
                    }
                }
                StreamStatus::Unsupported => {
                    use_polling = true;
                }
                StreamStatus::Failed(msg) => {
                    if let Some(streamed) = snap.frame {
                        frame = Some(streamed.texture.clone());
                        frame_size = (streamed.width, streamed.height);
                        frame_bytes = streamed.jpeg.len();
                        if let Some(watch) = cx
                            .default_global::<ChatMachineWatches>()
                            .0
                            .get_mut(&pane_id)
                        {
                            let retired = watch.picture.show(streamed.texture.clone());
                            watch.frame_size = frame_size;
                            watch.frame_bytes = frame_bytes;
                            picture::release(retired, cx);
                        }
                    }
                    problem = Some(msg);
                }
                StreamStatus::Stopped => {}
            }
        }

        if use_polling && !was_running && mode != StreamMode::Paused {
            let touch_pane = pane_id.clone();
            let touch_name = bound.name.clone();
            let touch_remote = bound.remote.clone();
            let handle = cx.entity().downgrade();
            cx.defer(move |cx| {
                let _ = handle.update(cx, |view, cx| {
                    view.resume_chat_machine_watch(&touch_pane, touch_name, touch_remote, cx);
                });
            });
        }

        let theme = &self.theme;
        let hues = Hues::of(theme);
        let status_dot = match (mode, bound.state.as_str()) {
            (StreamMode::Paused, _) => theme.muted,
            (_, "running") if unchanged_streak >= 2 => hues.blue,
            (_, "running") => hues.green,
            (_, "starting") => hues.yellow,
            _ => theme.muted,
        };
        let status_text = match (mode, bound.state.as_str()) {
            (StreamMode::Paused, _) => fl!("chat-vm-paused"),
            (_, "starting") => fl!("chat-vm-starting"),
            (_, state) if state != "running" => fl!("chat-vm-stopped"),
            (StreamMode::Slow, _) => {
                if frame_bytes > 0 {
                    fl!("chat-vm-slow-size", kb = frame_bytes.div_ceil(1024))
                } else {
                    fl!("chat-vm-slow")
                }
            }
            (StreamMode::Live, _) => {
                if unchanged_streak >= 2 {
                    fl!("chat-vm-idle")
                } else if frame_bytes > 0 {
                    fl!("chat-vm-live-size", kb = frame_bytes.div_ceil(1024))
                } else {
                    fl!("chat-vm-live")
                }
            }
        };

        let small_btn = |id: SharedString| {
            div()
                .id(id)
                .flex_none()
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(7.))
                .h(px(22.))
                .rounded(px(corners::CONTROL))
                .text_size(self.chat_small_text())
                .text_color(rgb(theme.subtext()))
                .cursor_pointer()
                .hover(|b| b.bg(rgb(theme.active)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };

        let speed_pane = pane_id.clone();
        let speed_label = match mode {
            StreamMode::Slow => fl!("chat-vm-mode-slow"),
            StreamMode::Live | StreamMode::Paused => fl!("chat-vm-mode-live"),
        };
        let speed_btn = small_btn(SharedString::from(format!("chat-vm-speed-{pane_id}")))
            .debug_selector(|| "chat-vm-speed".into())
            .child(speed_label)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.toggle_chat_machine_speed(&speed_pane, cx);
            }));

        let pause_pane = pane_id.clone();
        let pause_label = if mode == StreamMode::Paused {
            fl!("chat-vm-resume")
        } else {
            fl!("chat-vm-pause")
        };
        let pause_btn = small_btn(SharedString::from(format!("chat-vm-pause-{pane_id}")))
            .debug_selector(|| "chat-vm-pause".into())
            .child(pause_label)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.toggle_chat_machine_pause(&pause_pane, cx);
            }));

        let size_pane = pane_id.clone();
        let size_label = if tall {
            fl!("chat-vm-compact")
        } else {
            fl!("chat-vm-expand")
        };
        let size_btn = small_btn(SharedString::from(format!("chat-vm-size-{pane_id}")))
            .debug_selector(|| "chat-vm-size".into())
            .child(size_label)
            .on_click(cx.listener(move |_this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                if let Some(watch) = cx
                    .default_global::<ChatMachineWatches>()
                    .0
                    .get_mut(&size_pane)
                {
                    watch.tall = !watch.tall;
                    watch.cadence.unchanged_streak = 0;
                }
                cx.notify();
            }));

        let open_name = bound.name.clone();
        let open_remote = bound.remote.clone();
        let open_tab_btn = small_btn(SharedString::from(format!("chat-vm-open-{pane_id}")))
            .debug_selector(|| "chat-vm-open-tab".into())
            .child(fl!("chat-vm-open-tab"))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.open_chat_bound_machine(&open_name, open_remote.as_ref(), window, cx);
            }));

        let close_pane = pane_id.clone();
        let close_btn = small_btn(SharedString::from(format!("chat-vm-close-{pane_id}")))
            .debug_selector(|| "chat-vm-close".into())
            .child(
                svg()
                    .path("icons/close.svg")
                    .size(px(10.))
                    .text_color(rgb(theme.subtext())),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.close_chat_machine_panel(&close_pane, cx);
            }));

        let body_height = px(if tall { TALL_HEIGHT } else { COMPACT_HEIGHT });
        let body = match frame {
            Some(frame) => img(frame)
                .w_full()
                .h(body_height)
                .max_h(body_height)
                .object_fit(ObjectFit::Contain)
                .into_any_element(),
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(self.chat_small_text())
                .text_color(rgb(theme.muted))
                .child(problem.clone().unwrap_or_else(|| {
                    fl!("chat-vm-connecting", name = safe_text(&bound.name, 40))
                }))
                .into_any_element(),
        };

        let host_badge = bound.remote.as_ref().map(|(_, label)| {
            div()
                .px(px(6.))
                .py(px(1.))
                .rounded(px(corners::SMALL))
                .bg(rgb(theme.active))
                .text_size(self.chat_small_text())
                .text_color(rgb(theme.subtext()))
                .child(safe_text(label, 24))
        });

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

        let drawn_pane = pane_id.clone();
        Some(
            div()
                .debug_selector(|| "chat-vm-panel".into())
                .flex_none()
                .mx(px(12.))
                .mt(px(8.))
                .rounded(px(corners::CONTROL))
                .border_1()
                .border_color(rgb(theme.active))
                .bg(rgb(theme.surface))
                .overflow_hidden()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(10.))
                        .h(px(32.))
                        .border_b_1()
                        .border_color(rgb(theme.active))
                        .child(div().size(px(7.)).rounded_full().bg(rgb(status_dot)))
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .text_size(self.chat_small_text())
                                .truncate()
                                .child(safe_text(&bound.name, 32)),
                        )
                        .children(host_badge)
                        .child(
                            div()
                                .text_size(self.chat_small_text())
                                .text_color(rgb(theme.muted))
                                .truncate()
                                .child(status_text),
                        )
                        .child(div().flex_1())
                        .child(speed_btn)
                        .child(pause_btn)
                        .child(size_btn)
                        .child(open_tab_btn)
                        .child(close_btn),
                )
                .child(
                    div()
                        .w_full()
                        .h(body_height)
                        .relative()
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(rgb(theme.background))
                        .child(body)
                        .child(
                            canvas(
                                move |_, _, cx| {
                                    if let Some(watch) = cx
                                        .default_global::<ChatMachineWatches>()
                                        .0
                                        .get_mut(&drawn_pane)
                                    {
                                        watch.drawn = Instant::now();
                                    }
                                },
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
                        .when_some(active_pill, |container, label| {
                            container.child(
                                div()
                                    .absolute()
                                    .bottom(px(8.))
                                    .left(px(10.))
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .px(px(9.))
                                    .py(px(4.))
                                    .rounded_full()
                                    .border_1()
                                    .border_color(rgb(theme.active))
                                    .bg(hsla(0., 0., 0., 0.72))
                                    .text_size(self.chat_small_text())
                                    .text_color(rgb(0xf4f4f6))
                                    .child(div().size(px(6.)).rounded_full().bg(accent_color))
                                    .child(safe_text(&label, 64)),
                            )
                        })
                        .when_some(problem.filter(|_| frame_bytes > 0), |container, text| {
                            container.child(
                                div()
                                    .absolute()
                                    .top(px(8.))
                                    .left(px(10.))
                                    .right(px(10.))
                                    .px(px(8.))
                                    .py(px(4.))
                                    .rounded(px(corners::SMALL))
                                    .bg(rgb(theme.surface))
                                    .text_size(self.chat_small_text())
                                    .text_color(rgb(theme.muted))
                                    .child(safe_text(&text, 120)),
                            )
                        }),
                )
                .into_any_element(),
        )
    }

    fn resume_chat_machine_watch(
        &mut self,
        pane_id: &str,
        name: String,
        remote: Option<(String, String)>,
        cx: &mut Context<Self>,
    ) {
        let should_start = {
            let watches = cx.default_global::<ChatMachineWatches>();
            let Some(watch) = watches.0.get_mut(pane_id) else {
                return;
            };
            let retired = watch.reset_target(name, remote);
            watch.drawn = Instant::now();
            let should_start = watch.open
                && watch.cadence.mode != StreamMode::Paused
                && !std::mem::replace(&mut watch.running, true);
            picture::release(retired, cx);
            should_start
        };
        if should_start {
            self.run_chat_machine_watch(pane_id.to_owned(), cx);
        }
    }

    fn toggle_chat_machine_panel(
        &mut self,
        pane_id: &str,
        name: String,
        remote: Option<(String, String)>,
        cx: &mut Context<Self>,
    ) {
        let (should_start, unsub_name, retired) = {
            let watches = cx.default_global::<ChatMachineWatches>();
            let watch = watches
                .0
                .entry(pane_id.to_owned())
                .or_insert_with(|| Watch::new(name.clone(), remote.clone()));
            let retired = watch.reset_target(name, remote.clone());
            watch.open = !watch.open;
            watch.dismissed = !watch.open;
            watch.drawn = Instant::now();
            if watch.open {
                watch.cadence.unchanged_streak = 0;
                if watch.cadence.mode == StreamMode::Paused {
                    watch.cadence.set_mode(watch.cadence.resume_mode);
                }
                let start_poll = remote.is_some() && !std::mem::replace(&mut watch.running, true);
                (start_poll, None, retired)
            } else {
                (false, Some(watch.machine.clone()), retired)
            }
        };
        picture::release(retired, cx);
        if let Some(machine) = unsub_name {
            stream::unsubscribe(&viewer_id(pane_id), &machine, cx);
        }
        if should_start {
            self.run_chat_machine_watch(pane_id.to_owned(), cx);
        }
        cx.notify();
    }

    fn close_chat_machine_panel(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        let machine = {
            let watches = cx.default_global::<ChatMachineWatches>();
            watches.0.get_mut(pane_id).map(|watch| {
                watch.open = false;
                watch.dismissed = true;
                watch.machine.clone()
            })
        };
        if let Some(machine) = machine {
            stream::unsubscribe(&viewer_id(pane_id), &machine, cx);
        }
        cx.notify();
    }

    fn toggle_chat_machine_speed(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        let should_start = {
            let watches = cx.default_global::<ChatMachineWatches>();
            let Some(watch) = watches.0.get_mut(pane_id) else {
                return;
            };
            let next = watch.cadence.mode.toggle_speed();
            watch.cadence.set_mode(next);
            watch.drawn = Instant::now();
            watch.open && watch.remote.is_some() && !std::mem::replace(&mut watch.running, true)
        };
        if should_start {
            self.run_chat_machine_watch(pane_id.to_owned(), cx);
        }
        cx.notify();
    }

    fn toggle_chat_machine_pause(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        let (should_start, unsub_name) = {
            let watches = cx.default_global::<ChatMachineWatches>();
            let Some(watch) = watches.0.get_mut(pane_id) else {
                return;
            };
            let next = watch.cadence.mode.toggle_pause(watch.cadence.resume_mode);
            watch.cadence.set_mode(next);
            watch.drawn = Instant::now();
            if next == StreamMode::Paused {
                (false, Some(watch.machine.clone()))
            } else {
                let start_poll = watch.open
                    && watch.remote.is_some()
                    && !std::mem::replace(&mut watch.running, true);
                (start_poll, None)
            }
        };
        if let Some(machine) = unsub_name {
            stream::unsubscribe(&viewer_id(pane_id), &machine, cx);
        }
        if should_start {
            self.run_chat_machine_watch(pane_id.to_owned(), cx);
        }
        cx.notify();
    }

    fn open_chat_bound_machine(
        &mut self,
        name: &str,
        remote: Option<&(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(parsed) = crate::machine::Name::try_from(name.to_owned()) else {
            return;
        };
        if let Some((endpoint, _)) = remote {
            let Some((scope, workspace)) = self.browser_key() else {
                return;
            };
            if let Some(id) = Store::update(cx, |store| {
                store.open_location(
                    scope,
                    &workspace,
                    Location::RemoteMachine {
                        endpoint: endpoint.clone(),
                        name: parsed,
                    },
                )
            }) {
                self.show_browser_tab(id, window, cx);
                cx.notify();
            }
            return;
        }
        #[cfg(target_os = "macos")]
        self.open_machine(parsed, window, cx);
        #[cfg(not(target_os = "macos"))]
        let _ = (parsed, window, cx);
    }

    /// Adaptive polling fallback loop for borrowed remote VMs or older guest
    /// agents that do not support `op: "stream"`.
    fn run_chat_machine_watch(&mut self, pane_id: String, cx: &mut Context<Self>) {
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let mut last_delay = Duration::ZERO;
            loop {
                let visibility_timeout = watch_visibility_timeout(last_delay);
                let step = this.update(cx, |view, cx| {
                    let watches = cx.default_global::<ChatMachineWatches>();
                    let watch = watches.0.get_mut(&pane_id)?;
                    if !watch.open
                        || watch.cadence.mode == StreamMode::Paused
                        || watch.drawn.elapsed() > visibility_timeout
                    {
                        watch.running = false;
                        return None;
                    }
                    let (width, quality) = watch.cadence.params(watch.tall);
                    let name = watch.machine.clone();
                    let since = watch.hash.clone();
                    let tall = watch.tall;
                    let remote_id = watch.remote.as_ref().map(|(id, _)| id.clone());
                    let remote = watch
                        .remote
                        .as_ref()
                        .and_then(|(endpoint, _)| view.resolve_remote_host(endpoint));
                    Some(CaptureStep {
                        name,
                        remote,
                        remote_id,
                        width,
                        quality,
                        since,
                        tall,
                    })
                });
                let Ok(Some(CaptureStep {
                    name,
                    remote,
                    remote_id,
                    width,
                    quality,
                    since,
                    tall,
                })) = step
                else {
                    break;
                };

                let started = Instant::now();
                let capture_task =
                    cx.update(|cx| live::capture(name.clone(), remote, width, quality, since, cx));
                // Decoded before it is shown, so the last frame stays until then.
                let result = match capture_task.await {
                    Ok(captured) => cx.background_spawn(async move { captured.decode() }).await,
                    Err(failure) => Err(failure),
                };
                let took = started.elapsed();

                let delay = this.update(cx, |_, cx| {
                    let seq = live::activity_seq(&name, remote_id.as_deref(), cx);
                    let watches = cx.default_global::<ChatMachineWatches>();
                    let watch = watches.0.get_mut(&pane_id)?;
                    if watch.machine != name
                        || watch.remote.as_ref().map(|(id, _)| id.as_str()) != remote_id.as_deref()
                    {
                        let next = if watch.open && watch.cadence.mode != StreamMode::Paused {
                            Some(Duration::ZERO)
                        } else {
                            watch.running = false;
                            None
                        };
                        cx.notify();
                        return next;
                    }
                    let mut retired = None;
                    let changed = match result {
                        Ok((captured, decoded)) => {
                            watch.problem = None;
                            watch.hash = Some(captured.hash);
                            watch.frame_size = (captured.width, captured.height);
                            if let Some(bytes) = captured.jpeg {
                                watch.frame_bytes = bytes.len();
                            }
                            let changed = decoded.is_some();
                            retired = decoded.and_then(|frame| watch.picture.show(frame));
                            changed
                        }
                        Err(failure) => {
                            watch.problem = Some(failure.to_string());
                            false
                        }
                    };
                    let delay = watch.cadence.on_frame(changed, took, seq, tall);
                    let next = if watch.open && watch.cadence.mode != StreamMode::Paused {
                        Some(delay)
                    } else {
                        watch.running = false;
                        None
                    };
                    picture::release(retired, cx);
                    cx.notify();
                    next
                });

                let Ok(Some(delay)) = delay else {
                    break;
                };
                last_delay = delay;
                cx.background_executor().timer(delay).await;
            }
        })
        .detach();
    }
}

#[cfg(feature = "integration-test")]
#[allow(clippy::too_many_arguments)]
pub(crate) fn seed_preview(
    pane_id: &str,
    name: String,
    remote: Option<(String, String)>,
    tall: bool,
    png_bytes: Vec<u8>,
    frame_size: (u32, u32),
    frame_bytes: usize,
    cx: &mut App,
) {
    let watches = cx.default_global::<ChatMachineWatches>();
    let mut watch = Watch::new(name, remote);
    watch.open = true;
    watch.tall = tall;
    watch.running = true;
    if let Ok(frame) = picture::decode(&png_bytes, image::ImageFormat::Png) {
        let _ = watch.picture.show(frame);
    }
    watch.frame_size = frame_size;
    watch.frame_bytes = frame_bytes;
    watch.drawn = Instant::now();
    watches.0.insert(pane_id.to_owned(), watch);
}
