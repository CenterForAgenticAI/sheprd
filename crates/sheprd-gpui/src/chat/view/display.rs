//! Live display viewer inside an ACP chat for remote host desktop displays
//! (macOS, Linux, Windows) and ADB-connected Android devices (remote & local).
//!
//! Mirrors `chat/view/machine.rs` in look and zero-idle behavior:
//! - Header pill shows the active target with a phone or monitor icon.
//! - Docked inline preview streams `SHFM`/`SHCF` over `DisplayStreamHub`
//!   (0% remote CPU and 0 bytes when closed, paused, or off-screen).
//! - Target switcher lets you flip between attached Android devices and the
//!   remote host display cleanly.
//! - Detects privacy-safe `adb` tool actions in the transcript to paint
//!   animated tap ripples and auto-surface the viewer unless dismissed.

use super::{
    Hues,
    machine::ripple::{RIPPLE_DURATION, paint_click_ripple},
};
use crate::{
    SheprdWindow,
    chat::{Route, chats::ChatPane},
    config::corners,
    display::{actions, discovery, live, stream},
    i18n::fl,
    machine::{
        live::{ActionKind, StreamMode},
        picture::{self, LivePicture},
        stream::{StreamSpec, StreamStatus},
    },
    notifications::safe_text,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::screen::{DisplayDescriptor, DisplayKind};
use std::{collections::HashMap, sync::Arc, time::Duration};

const COMPACT_HEIGHT: f32 = 240.;
const TALL_HEIGHT: f32 = 420.;
const STREAM_LEASE_TTL: Duration = Duration::from_secs(3);
const STREAM_LEASE_RENEW: Duration = Duration::from_millis(1200);
const ACTION_PILL_DURATION: Duration = Duration::from_secs(3);
const AUTO_SURFACE_WINDOW: Duration = Duration::from_secs(6);

struct DisplayWatch {
    route: Route,
    target_id: String,
    /// True when the user or CLI explicitly chose `(route, target_id)` (e.g.
    /// `sheprd display open --host ... --target ...` or target switcher click).
    /// Explicit selections never silently fall back to a different device or route.
    explicit: bool,
    open: bool,
    dismissed: bool,
    tall: bool,
    mode: StreamMode,
    resume_mode: StreamMode,
    lease_task_running: bool,
    picture: LivePicture,
    frame_size: (u32, u32),
    frame_bytes: usize,
    backend: Option<String>,
    problem: Option<String>,
    last_seen_action_seq: u64,
    last_pill_timer_seq: u64,
}

impl DisplayWatch {
    fn new(route: Route, target_id: String, explicit: bool) -> Self {
        Self {
            route,
            target_id,
            explicit,
            open: false,
            dismissed: false,
            tall: false,
            mode: StreamMode::Live,
            resume_mode: StreamMode::Live,
            lease_task_running: false,
            picture: LivePicture::default(),
            frame_size: (0, 0),
            frame_bytes: 0,
            backend: None,
            problem: None,
            last_seen_action_seq: 0,
            last_pill_timer_seq: 0,
        }
    }

    /// Returns the texture no longer drawn, for [`picture::release`].
    #[must_use = "pass it to `picture::release`, or its texture is never freed"]
    fn switch_target(
        &mut self,
        route: Route,
        target_id: String,
        explicit: bool,
    ) -> Option<Arc<RenderImage>> {
        let mut retired = None;
        if self.route != route || self.target_id != target_id {
            self.route = route;
            self.target_id = target_id;
            self.dismissed = false;
            retired = self.picture.clear();
            self.frame_size = (0, 0);
            self.frame_bytes = 0;
            self.backend = None;
            self.problem = None;
        }
        self.explicit = explicit;
        retired
    }
}

#[derive(Default)]
struct ChatDisplayWatches(HashMap<String, DisplayWatch>);

impl Global for ChatDisplayWatches {}

fn viewer_id(pane_id: &str) -> String {
    format!("chat-display:{pane_id}")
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

fn target_icon(kind: DisplayKind) -> &'static str {
    match kind {
        DisplayKind::AndroidDevice => "icons/phone.svg",
        DisplayKind::HostDisplay => "icons/computer.svg",
    }
}

impl SheprdWindow {
    /// Translates a desktop chat pane key (`pane-1`, `core:t1`, `core@…`) into
    /// the phone-facing pane ID advertised by `sheprd-remote-control`.
    fn display_remote_pane_id(&self, pane_id: &str) -> Option<String> {
        self.core_terminals.remote_pane_id(pane_id)
    }

    /// Programmatically opens the inline display viewer for `pane_id` (used by `sheprd display open`
    /// and target switcher clicks). Pass `explicit = true` whenever a specific `(route, target_id)`
    /// was chosen so discovery never silently substitutes another device or route.
    pub(crate) fn open_chat_display_panel(
        &mut self,
        pane_id: &str,
        route: Route,
        target_id: String,
        explicit: bool,
        cx: &mut Context<Self>,
    ) {
        let prev = cx
            .default_global::<ChatDisplayWatches>()
            .0
            .get(pane_id)
            .map(|w| (w.route.clone(), w.target_id.clone()));
        if let Some((old_route, old_target)) = prev
            && (old_route != route || old_target != target_id)
        {
            stream::unsubscribe(&viewer_id(pane_id), &old_route, &old_target, cx);
        }
        let watches = cx.default_global::<ChatDisplayWatches>();
        let watch = watches
            .0
            .entry(pane_id.to_owned())
            .or_insert_with(|| DisplayWatch::new(route.clone(), target_id.clone(), explicit));
        let retired = watch.switch_target(route, target_id, explicit);
        watch.open = true;
        watch.dismissed = false;
        if watch.mode == StreamMode::Paused {
            watch.mode = watch.resume_mode;
        }
        picture::release(retired, cx);
        self.ensure_display_lease_timer(pane_id, cx);
        cx.notify();
    }

    /// Programmatically closes the inline display viewer for `pane_id` (used by `sheprd display close`).
    pub(crate) fn close_chat_display_panel(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        let stop_target = {
            let watches = cx.default_global::<ChatDisplayWatches>();
            watches.0.get_mut(pane_id).map(|w| {
                w.open = false;
                w.dismissed = true;
                w.explicit = false;
                w.lease_task_running = false;
                (w.route.clone(), w.target_id.clone())
            })
        };
        if let Some((route, target)) = stop_target {
            stream::unsubscribe(&viewer_id(pane_id), &route, &target, cx);
        }
        live::unbind_pane(pane_id, cx);
        cx.notify();
    }

    /// Renews the viewer lease on a timer while `pane_id` remains visible and
    /// open so quiet displays stay connected without redrawing, and immediately
    /// unsubscribes when the pane is hidden, paused, or closed.
    fn ensure_display_lease_timer(&self, pane_id: &str, cx: &mut Context<Self>) {
        let should_spawn = cx
            .default_global::<ChatDisplayWatches>()
            .0
            .get_mut(pane_id)
            .is_some_and(|w| {
                w.open
                    && w.mode != StreamMode::Paused
                    && !std::mem::replace(&mut w.lease_task_running, true)
            });
        if !should_spawn {
            return;
        }
        let pane_key = pane_id.to_owned();
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            loop {
                cx.background_executor().timer(STREAM_LEASE_RENEW).await;
                let keep_going = this.update(cx, |view, cx| {
                    let visible = view.chats.shown(&pane_key)
                        && view.on_screen_chat_panes(cx).iter().any(|p| p == &pane_key);
                    let state = cx
                        .try_global::<ChatDisplayWatches>()
                        .and_then(|watches| watches.0.get(&pane_key))
                        .map(|w| (w.open, w.mode, w.tall, w.route.clone(), w.target_id.clone()));
                    let Some((open, mode, tall, route, target_id)) = state else {
                        return false;
                    };
                    if !open || mode == StreamMode::Paused || !visible {
                        if let Some(w) = cx
                            .default_global::<ChatDisplayWatches>()
                            .0
                            .get_mut(&pane_key)
                        {
                            w.lease_task_running = false;
                        }
                        stream::unsubscribe(&viewer_id(&pane_key), &route, &target_id, cx);
                        return false;
                    }
                    let _ = stream::subscribe(
                        &viewer_id(&pane_key),
                        &route,
                        &target_id,
                        stream_spec(mode, tall),
                        STREAM_LEASE_TTL,
                        cx,
                    );
                    true
                });
                if !matches!(keep_going, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    fn resolve_chat_displays(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<(Route, Vec<DisplayDescriptor>, DisplayDescriptor)> {
        let watch_state = cx
            .try_global::<ChatDisplayWatches>()
            .and_then(|w| w.0.get(&chat.target.pane_id))
            .map(|w| (w.explicit, w.open, w.route.clone(), w.target_id.clone()));

        let effective_route = match watch_state.as_ref() {
            Some((true, _, route, _)) => route.clone(),
            _ => chat.target.route.clone(),
        };
        let rkey = discovery::route_key(&effective_route);
        let (available, _unsupported) = discovery::displays_for_route(&effective_route, cx);
        let probed = discovery::has_probed_route(&rkey, cx);
        let detected = actions::latest_from_transcript(chat.session.transcript());

        let active = match watch_state {
            Some((true, open, _, target_id))
                if open || available.iter().any(|d| d.id == target_id) =>
            {
                live::resolve_explicit_descriptor(&effective_route, &target_id, &available, probed)
            }
            Some((false, _, old_route, old_target)) => {
                if available.is_empty() {
                    stream::unsubscribe(
                        &viewer_id(&chat.target.pane_id),
                        &old_route,
                        &old_target,
                        cx,
                    );
                    live::unbind_pane(&chat.target.pane_id, cx);
                    return None;
                }
                let picked = live::pick_default_display(&available, detected.as_ref())?.clone();
                if old_route != effective_route || old_target != picked.id {
                    stream::unsubscribe(
                        &viewer_id(&chat.target.pane_id),
                        &old_route,
                        &old_target,
                        cx,
                    );
                    if let Some(w) = cx
                        .default_global::<ChatDisplayWatches>()
                        .0
                        .get_mut(&chat.target.pane_id)
                    {
                        let retired =
                            w.switch_target(effective_route.clone(), picked.id.clone(), false);
                        picture::release(retired, cx);
                    }
                }
                picked
            }
            _ => {
                if available.is_empty() {
                    live::unbind_pane(&chat.target.pane_id, cx);
                    return None;
                }
                live::pick_default_display(&available, detected.as_ref())?.clone()
            }
        };

        let remote_pane_id = self.display_remote_pane_id(&chat.target.pane_id);
        if active.online || !probed {
            live::note_pane_target(
                &chat.target.pane_id,
                remote_pane_id,
                effective_route.clone(),
                active.clone(),
                cx,
            );
        } else {
            live::unbind_pane(&chat.target.pane_id, cx);
        }
        if let Some(ref act) = detected {
            live::note_transcript_action(
                &chat.target.pane_id,
                &effective_route,
                &active.id,
                act,
                cx,
            );
        }
        Some((effective_route, available, active))
    }

    /// Header pill shown when this chat's host has a streamable remote display
    /// or connected Android device.
    pub(super) fn render_chat_display_control(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (route, available, active) = self.resolve_chat_displays(chat, cx)?;
        let pane_id = chat.target.pane_id.clone();
        let open = cx
            .try_global::<ChatDisplayWatches>()
            .and_then(|watches| watches.0.get(&pane_id))
            .is_some_and(|watch| watch.open);
        let theme = &self.theme;
        let hues = Hues::of(theme);
        let dot_color = if active.online {
            hues.green
        } else if active.state == "unauthorized" {
            hues.yellow
        } else {
            theme.muted
        };
        let ink = if open {
            crate::menu::accent(theme)
        } else {
            rgb(theme.subtext())
        };
        let target_id = active.id.clone();
        let count_suffix = if available.len() > 1 {
            format!(" +{}", available.len() - 1)
        } else {
            String::new()
        };
        Some(
            div()
                .id(SharedString::from(format!("chat-display-{pane_id}")))
                .debug_selector(|| "chat-display-toggle".into())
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
                        .path(target_icon(active.kind))
                        .size(px(12.))
                        .text_color(ink),
                )
                .child(format!("{}{count_suffix}", safe_text(&active.label, 22)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    let is_open = cx
                        .try_global::<ChatDisplayWatches>()
                        .and_then(|w| w.0.get(&pane_id))
                        .is_some_and(|w| w.open);
                    if is_open {
                        this.close_chat_display_panel(&pane_id, cx);
                    } else {
                        this.open_chat_display_panel(
                            &pane_id,
                            route.clone(),
                            target_id.clone(),
                            false,
                            cx,
                        );
                    }
                }))
                .into_any_element(),
        )
    }

    /// Docked inline live display viewer panel rendered under the chat header.
    pub(super) fn render_chat_display_panel(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (route, available, active) = self.resolve_chat_displays(chat, cx)?;
        let pane_id = chat.target.pane_id.clone();
        let recent_action = live::last_action(&route, &active.id, cx);

        // Auto-surface on fresh Android `adb` actions unless user dismissed the panel.
        if let Some(action) = recent_action.as_ref()
            && active.online
            && action.at.elapsed() < AUTO_SURFACE_WINDOW
        {
            let watches = cx.default_global::<ChatDisplayWatches>();
            let watch = watches
                .0
                .entry(pane_id.clone())
                .or_insert_with(|| DisplayWatch::new(route.clone(), active.id.clone(), false));
            if !watch.open && !watch.dismissed && action.seq > watch.last_seen_action_seq {
                watch.open = true;
            }
            watch.last_seen_action_seq = watch.last_seen_action_seq.max(action.seq);
        }

        let (
            open,
            tall,
            mode,
            mut frame,
            mut frame_size,
            mut frame_bytes,
            mut backend,
            mut problem,
            schedule_pill_clear,
        ) = {
            let watches = cx.default_global::<ChatDisplayWatches>();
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
                watch.mode,
                watch.picture.current(),
                watch.frame_size,
                watch.frame_bytes,
                watch.backend.clone(),
                watch.problem.clone(),
                schedule_pill_clear,
            )
        };
        if !open {
            return None;
        }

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
                        frame = Some(streamed.image.clone());
                        frame_size = (streamed.width, streamed.height);
                        frame_bytes = streamed.jpeg.len();
                        problem = None;
                        idle = streamed.received_at.elapsed() > Duration::from_secs(2);
                        if let Some(watch) = cx
                            .default_global::<ChatDisplayWatches>()
                            .0
                            .get_mut(&pane_id)
                        {
                            let retired = watch.picture.show(streamed.image.clone());
                            watch.frame_size = frame_size;
                            watch.frame_bytes = frame_bytes;
                            watch.backend = backend.clone();
                            watch.problem = None;
                            picture::release(retired, cx);
                        }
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
                .px(px(7.))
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
                if let Some(w) = cx
                    .default_global::<ChatDisplayWatches>()
                    .0
                    .get_mut(&speed_pane)
                {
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
                if let Some(w) = cx
                    .default_global::<ChatDisplayWatches>()
                    .0
                    .get_mut(&pause_pane)
                {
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
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                if let Some(w) = cx
                    .default_global::<ChatDisplayWatches>()
                    .0
                    .get_mut(&size_pane)
                {
                    w.tall = !w.tall;
                }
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
                .px(px(12.))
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

        Some(
            div()
                .debug_selector(|| "chat-display-panel".into())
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
                        .when(switcher.is_empty(), |bar| {
                            bar.child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_size(self.chat_small_text())
                                    .truncate()
                                    .child(safe_text(&active.label, 28)),
                            )
                        })
                        .children(switcher)
                        .child(
                            div()
                                .text_size(self.chat_small_text())
                                .text_color(rgb(theme.muted))
                                .truncate()
                                .child(status_text),
                        )
                        .child(div().flex_1())
                        .child(refresh_btn)
                        .child(speed_btn)
                        .child(pause_btn)
                        .child(size_btn)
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
                        .when_some(active_pill, |container, label| {
                            container.child(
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
                                            .child(
                                                div().size(px(6.)).rounded_full().bg(accent_color),
                                            )
                                            .child(safe_text(&label, 48)),
                                    ),
                            )
                        }),
                )
                .into_any_element(),
        )
    }
}
