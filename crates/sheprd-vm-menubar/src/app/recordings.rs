//! Read-only playback. Keep only an index and one decoded image, and never
//! open a live viewer or send input when replaying a saved session.

use super::{
    screens,
    shell::{AppView, Page, empty},
    theme::Palette,
    widgets::{Weight, button, icon_button},
};
use gpui::{
    Bounds, ClickEvent, Context, Div, FontWeight, MouseButton, MouseDownEvent, ObjectFit, Pixels,
    RenderImage, SharedString, Task, Window, canvas, div, img, prelude::*, px, relative,
};
use sheprd_machine_broker::{
    Error,
    recordings::{self, Position, Session},
};
use sheprd_vm_menubar::controller::MenuController;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(crate) struct Library {
    pub(crate) sessions: Option<Vec<Session>>,
    updated: Option<Instant>,
    player: Option<Player>,
    task: Option<Task<()>>,
    error: Option<String>,
    confirming: Option<String>,
    deleting: bool,
}

struct Player {
    session: Session,
    positions: Vec<Position>,
    cursor: usize,
    playing: bool,
    picture: Option<Arc<RenderImage>>,
    shown: Option<Instant>,
    track: Option<Bounds<Pixels>>,
}

impl Player {
    fn new(session: Session) -> Self {
        Self {
            session,
            positions: Vec::new(),
            cursor: 0,
            playing: true,
            picture: None,
            shown: None,
            track: None,
        }
    }

    fn seek(&mut self, index: usize) {
        self.playing = false;
        self.cursor = index.min(self.positions.len().saturating_sub(1));
        self.shown = None;
    }

    fn toggle(&mut self) {
        if !self.playing && self.cursor + 1 >= self.positions.len() {
            self.seek(0);
        }
        self.playing = !self.playing;
    }

    fn advance(&mut self) {
        if self.playing
            && self
                .shown
                .is_some_and(|at| at.elapsed() >= Duration::from_millis(500))
        {
            if self.cursor + 1 < self.positions.len() {
                self.cursor += 1;
                self.shown = None;
            } else {
                self.playing = false;
            }
        }
    }
}

impl AppView {
    fn close_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(player) = self.recordings.player.take()
            && let Some(picture) = player.picture
        {
            cx.drop_image(picture, Some(window));
        }
        self.recordings.task = None;
        self.recordings.error = None;
        self.recordings.updated = None;
        cx.notify();
    }

    pub(super) fn follow_recordings(
        &mut self,
        controller: &MenuController,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.page != Page::Recordings {
            if self.recordings.player.is_some() {
                self.close_recording(window, cx);
            }
            self.recordings.confirming = None;
            return;
        }
        let library = &mut self.recordings;
        if library.task.is_some() {
            return;
        }
        let path = controller.recordings_path().to_owned();
        let Some(player) = &mut library.player else {
            if library
                .updated
                .is_some_and(|at| at.elapsed() < Duration::from_secs(4))
            {
                return;
            }
            let read = cx
                .background_executor()
                .spawn(async move { recordings::list(&path) });
            library.task = Some(cx.spawn(async move |view, cx| {
                let result = read.await;
                let _ = view.update(cx, |view, cx| {
                    let library = &mut view.recordings;
                    library.task = None;
                    library.updated = Some(Instant::now());
                    match result {
                        Ok(sessions) => {
                            library.sessions = Some(sessions);
                            library.error = None;
                        }
                        Err(error) => library.error = Some(error.to_string()),
                    }
                    cx.notify();
                });
            }));
            return;
        };
        if library.error.is_some() {
            return;
        }
        let playing = player.playing;
        player.advance();
        if playing != player.playing {
            cx.notify();
        }
        if player.shown.is_some() {
            return;
        }
        let session = player.session.id.clone();
        let cursor = player.cursor;
        let position = player.positions.get(cursor).copied();
        let read = cx.background_executor().spawn(async move {
            let mut index = None;
            let position = match position {
                Some(value) => value,
                None => {
                    let entries = recordings::positions(&path, &session)?;
                    let first = entries
                        .first()
                        .copied()
                        .ok_or_else(|| Error::NotFound("Recording no longer available".into()))?;
                    index = Some(entries);
                    first
                }
            };
            let bytes = recordings::frame(&path, &session, position.id)?;
            let picture = screens::decode(&bytes)
                .ok_or_else(|| Error::InvalidRequest("Cannot decode this picture".into()))?;
            Ok::<_, Error>((index, picture))
        });
        library.task = Some(cx.spawn_in(window, async move |view, cx| {
            let result = read.await;
            let _ = view.update_in(cx, |view, window, cx| {
                let library = &mut view.recordings;
                library.task = None;
                let Some(player) = &mut library.player else {
                    return;
                };
                if player.cursor != cursor {
                    return;
                }
                match result {
                    Ok((index, picture)) => {
                        if let Some(index) = index {
                            player.positions = index;
                        }
                        if let Some(old) = player.picture.replace(picture) {
                            cx.drop_image(old, Some(window));
                        }
                        player.shown = Some(Instant::now());
                        if cursor + 1 == player.positions.len() {
                            player.playing = false;
                        }
                    }
                    Err(error) => {
                        player.playing = false;
                        library.error = Some(error.to_string());
                    }
                }
                cx.notify();
            });
        }));
    }

    fn delete_recording(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(controller) = &self.controller else {
            return;
        };
        let path = controller.recordings_path().to_owned();
        let library = &mut self.recordings;
        if library.deleting {
            return;
        }
        library.deleting = true;
        let delete = cx
            .background_executor()
            .spawn(async move { recordings::delete(&path, &id) });
        library.task = Some(cx.spawn(async move |view, cx| {
            let result = delete.await;
            let _ = view.update(cx, |view, cx| {
                let library = &mut view.recordings;
                library.task = None;
                library.deleting = false;
                library.confirming = None;
                library.updated = None;
                match result {
                    Ok(()) => library.sessions = None,
                    Err(error) => view.say(error.to_string(), true, cx),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn recordings_page(&self, colors: &Palette, cx: &mut Context<Self>) -> Div {
        let library = &self.recordings;
        if let Some(player) = &library.player {
            return self.player_page(player, colors, cx);
        }
        let enabled = self
            .data
            .snapshot
            .settings
            .as_ref()
            .is_some_and(|s| s.record_agents);
        let page = div().child(div().text_color(colors.sub).pb(px(12.)).child(if enabled {
            "Automatic recording is on. Playback skips unchanged pictures."
        } else {
            "Turn on Record agent sessions in Settings → General to save VM screens here."
        }));
        let page = page.children(
            self.data
                .snapshot
                .recording_problem
                .as_ref()
                .map(|message| {
                    div()
                        .text_color(colors.danger)
                        .pb(px(12.))
                        .child(message.clone())
                }),
        );
        if let Some(error) = &library.error {
            return page.child(empty(error.clone(), colors));
        }
        let Some(sessions) = &library.sessions else {
            return page.child(empty("Loading recordings…", colors));
        };
        if sessions.is_empty() {
            return page.child(empty("No recorded sessions yet.", colors));
        }
        page.children(sessions.iter().map(|session| {
            let id = session.id.clone();
            let key = |action| SharedString::from(format!("{action}-{id}"));
            let start = self.clock.precise(session.start_ms, self.data.now_ms);
            let end = self.clock.precise(session.end_ms, self.data.now_ms);
            let detail = if session.frames == 1 {
                format!("{start} · 1 picture")
            } else {
                format!("{start} – {end} · {} pictures", session.frames)
            };
            let mut row = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .py(px(12.))
                .border_b_1()
                .border_color(colors.line)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .truncate()
                                .child(format!("{} · {}", session.machine, session.agent)),
                        )
                        .child(
                            div()
                                .text_color(colors.sub)
                                .text_size(px(12.))
                                .child(detail),
                        ),
                );
            if library.confirming.as_ref() == Some(&id) {
                if library.deleting {
                    return row.child("Deleting…");
                }
                return row
                    .child(
                        button(key("cancel"), None, "Cancel", Weight::Plain, true, colors)
                            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                                view.recordings.confirming = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        button(
                            key("confirm"),
                            None,
                            "Delete recording",
                            Weight::Danger,
                            true,
                            colors,
                        )
                        .on_click(cx.listener(
                            move |view, _: &ClickEvent, _, cx| {
                                view.delete_recording(id.clone(), cx)
                            },
                        )),
                    );
            }
            let clip = session.clone();
            if !library.deleting {
                row = row
                    .child(
                        button(
                            key("replay"),
                            Some("icons/play.svg"),
                            "Replay",
                            Weight::Plain,
                            true,
                            colors,
                        )
                        .on_click(cx.listener(
                            move |view, _: &ClickEvent, _, cx| {
                                view.recordings.task = None;
                                view.recordings.confirming = None;
                                view.recordings.player = Some(Player::new(clip.clone()));
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        icon_button(
                            key("delete"),
                            "icons/trash.svg",
                            "Delete recording…",
                            Weight::Plain,
                            colors,
                        )
                        .on_click(cx.listener(
                            move |view, _: &ClickEvent, _, cx| {
                                view.recordings.confirming = Some(id.clone());
                                cx.notify();
                            },
                        )),
                    );
            }
            row
        }))
    }

    fn player_page(&self, player: &Player, colors: &Palette, cx: &mut Context<Self>) -> Div {
        let page = div().child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .pb(px(12.))
                .child(
                    button("back", None, "All recordings", Weight::Plain, true, colors).on_click(
                        cx.listener(|view, _: &ClickEvent, window, cx| {
                            view.close_recording(window, cx)
                        }),
                    ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(format!(
                            "{} · {}",
                            player.session.machine, player.session.agent
                        )),
                ),
        );
        if let Some(error) = &self.recordings.error {
            return page.child(empty(error.clone(), colors));
        }
        let Some(picture) = &player.picture else {
            return page.child(empty("Loading recording…", colors));
        };
        let at = player.cursor;
        let count = player.positions.len();
        let time = self
            .clock
            .precise(player.positions[at].at_ms, self.data.now_ms);
        let view = cx.entity().downgrade();
        let track = div()
            .relative()
            .h(px(22.))
            .py(px(9.))
            .cursor_pointer()
            .child(
                div().rounded_full().bg(colors.line).h_full().child(
                    div()
                        .rounded_full()
                        .h_full()
                        .bg(colors.agent)
                        .w(relative((at + 1) as f32 / count as f32)),
                ),
            )
            .child(
                canvas(
                    move |bounds, _, cx| {
                        let _ = view.update(cx, |view, _| {
                            if let Some(player) = &mut view.recordings.player {
                                player.track = Some(bounds);
                            }
                        });
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, event: &MouseDownEvent, _, cx| {
                    if let Some(player) = &mut view.recordings.player
                        && let Some(track) = player.track
                    {
                        let part = f32::from(event.position.x - track.left())
                            / f32::from(track.size.width).max(1.);
                        player.seek((part * player.positions.len() as f32) as usize);
                        cx.notify();
                    }
                }),
            );
        let step = |label: &'static str, next: bool, cx: &mut Context<Self>| {
            let enabled = if next { at + 1 < count } else { at > 0 };
            button(label, None, label, Weight::Plain, enabled, colors).when(enabled, |button| {
                button.on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                    if let Some(player) = &mut view.recordings.player {
                        player.seek(if next { at + 1 } else { at.saturating_sub(1) });
                        cx.notify();
                    }
                }))
            })
        };
        let label = if player.playing {
            "Pause"
        } else if at + 1 == count {
            "Replay"
        } else {
            "Play"
        };
        page.child(
            div()
                .w_full()
                .h(px(360.))
                .rounded(px(8.))
                .overflow_hidden()
                .bg(colors.side)
                .child(
                    img(picture.clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                ),
        )
        .child(track)
        .child(
            div()
                .flex()
                .items_center()
                .flex_wrap()
                .gap(px(8.))
                .child(step("Previous", false, cx))
                .child(
                    button("play", None, label, Weight::Primary, count > 1, colors).when(
                        count > 1,
                        |button| {
                            button.on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                                if let Some(player) = &mut view.recordings.player {
                                    player.toggle();
                                    cx.notify();
                                }
                            }))
                        },
                    ),
                )
                .child(step("Next", true, cx))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.sub)
                        .child(format!("{time} · {} / {count}", at + 1)),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player() -> Player {
        let mut player = Player::new(Session {
            id: "clip".into(),
            machine: "dev".into(),
            agent: "Codex".into(),
            start_ms: 1,
            end_ms: 60_000,
            frames: 3,
        });
        player.positions = vec![
            Position { id: 1, at_ms: 1 },
            Position {
                id: 2,
                at_ms: 30_000,
            },
            Position {
                id: 3,
                at_ms: 60_000,
            },
        ];
        player
    }

    #[gpui::test]
    #[allow(clippy::unwrap_used)]
    fn clicking_the_recording_track_seeks_without_controlling_a_machine(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::app::{shell::Data, theme};
        use sheprd_vm_menubar::{clock::Clock, model::BrokerSnapshot};
        cx.update(|cx| {
            gpui_kit::init(cx);
            theme::apply(gpui::WindowAppearance::Light, cx);
        });
        let window = cx.add_window(|_, cx| {
            let mut view = AppView::with_data(
                Data {
                    snapshot: BrokerSnapshot::default(),
                    history: None,
                    agent_log: None,
                    now_ms: 60_000,
                },
                Clock {
                    zone: chrono::Local,
                    twelve_hour: false,
                },
                cx,
            );
            view.page = Page::Recordings;
            let mut player = player();
            player.picture = Some(Arc::new(RenderImage::new(vec![image::Frame::new(
                image::RgbaImage::new(32, 24),
            )])));
            view.recordings.player = Some(player);
            view
        });
        let mut cx = gpui::VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let center = window
            .update(&mut cx, |view, _, _| {
                view.recordings
                    .player
                    .as_ref()
                    .unwrap()
                    .track
                    .unwrap()
                    .center()
            })
            .unwrap();
        cx.simulate_click(center, gpui::Modifiers::none());
        window
            .update(&mut cx, |view, _, _| {
                let player = view.recordings.player.as_ref().unwrap();
                assert_eq!(player.cursor, 1);
                assert!(!player.playing);
                assert!(view.pending.is_empty() && view.live.is_none());
            })
            .unwrap();
    }

    #[test]
    fn playback_skips_idle_time_pauses_on_seek_and_restarts_at_the_end() {
        let mut player = player();
        player.advance();
        assert_eq!(player.cursor, 0);
        player.shown = Some(Instant::now() - Duration::from_secs(1));
        player.advance();
        assert_eq!(player.cursor, 1);
        player.seek(100);
        assert_eq!(player.cursor, 2);
        assert!(!player.playing);
        player.toggle();
        assert!(player.playing);
        assert_eq!(player.cursor, 0);
        player.toggle();
        assert!(!player.playing);
    }
}
