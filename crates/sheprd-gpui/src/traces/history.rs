//! Chat history is independent of the Traces dashboard's date and host
//! filters. It can be opened even after the last chat was closed.
use super::view::{note, when};
use crate::{
    SheprdWindow,
    chat::resume::{self, Resumable},
    config::corners,
    fonts::StyledFont,
    i18n::fl,
    notifications::safe_text,
    orchestrator::Look,
    search_input::{self, SearchInput},
};
use gpui::{prelude::*, *};
use sheprd_control_protocol::ActivityPanel;
use std::time::Duration;

const LIMIT: usize = 100;

pub(super) struct History {
    input: Entity<SearchInput>,
    closed: bool,
    window: WindowId,
    _changed: Subscription,
    task: Option<Task<()>>,
    results: Option<sheprd_traces::Result<Vec<Resumable>>>,
    scroll: ScrollHandle,
}

impl SheprdWindow {
    pub(crate) fn open_saved_chats(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.zen_layout() {
            self.command(crate::controls::Command::ToggleZenMode, window, cx);
        }
        self.end_first_chat();
        self.config.sidebar_style.activity_bar = true;
        self.show_activity_panel(ActivityPanel::Traces, window, cx);
        if !self.config.traces.enabled {
            return;
        }
        self.ensure_traces_page(cx);
        let input = cx.new(|cx| {
            let mut field = SearchInput::new(cx);
            field.set_placeholder_with(|| fl!("chat-resume-history-search"), cx);
            field.set_appearance(self.config.ui.clone(), self.theme.clone(), cx);
            field
        });
        let changed = cx.subscribe(&input, |this, _, _: &search_input::Changed, cx| {
            this.search_chat_history(cx);
        });
        window.focus(&input.read(cx).focus.clone(), cx);
        if let Some(page) = &mut self.traces.page {
            page.history = Some(History {
                input,
                closed: false,
                window: window.window_handle().window_id(),
                _changed: changed,
                task: None,
                results: None,
                scroll: ScrollHandle::new(),
            });
        }
        self.search_chat_history(cx);
    }

    // The first scan can finish after history opened. Populate an empty
    // list then, without reordering results under a user's pointer.
    pub(super) fn refresh_empty_history(&mut self, cx: &mut Context<Self>) {
        if let Some(history) = self
            .traces
            .page
            .as_ref()
            .and_then(|page| page.history.as_ref())
            && history.task.is_none()
            && !matches!(&history.results, Some(Ok(rows)) if !rows.is_empty())
        {
            self.search_chat_history(cx);
        }
    }

    fn search_chat_history(&mut self, cx: &mut Context<Self>) {
        let Some(history) = self
            .traces
            .page
            .as_mut()
            .and_then(|page| page.history.as_mut())
        else {
            return;
        };
        let closed = history.closed;
        let window = history.window;
        let query = history
            .input
            .read(cx)
            .text()
            .trim()
            .chars()
            .take(256)
            .collect::<String>();
        history.results = None;
        history.scroll.set_offset(Point::default());
        cx.notify();
        let pool = resume::traces_pool(cx);
        // Dropping the previous task cancels its pending UI update.
        history.task = Some(cx.spawn(async move |this, cx| {
            if !query.is_empty() {
                cx.background_executor()
                    .timer(Duration::from_millis(160))
                    .await;
            }
            let mut results = cx
                .background_executor()
                .spawn(async move {
                    let pool = pool.ok_or(sheprd_traces::Error::NoStateDirectory)?;
                    if closed {
                        resume::recently_closed(&pool, &resume::Scope::All, &query)
                    } else {
                        resume::search(&pool, &resume::Scope::All, &query, LIMIT + 1)
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if closed && let Ok(rows) = &mut results {
                    let others = crate::window::main_window::MainWindow::all(cx);
                    rows.retain(|row| {
                        this.chat_running(&row.session).is_none()
                            && !others.iter().any(|other| {
                                other.window_id() != window
                                    && other.read(cx).ok().is_some_and(|view| {
                                        view.chat_running(&row.session).is_some()
                                    })
                            })
                    });
                }
                if let Some(history) = this
                    .traces
                    .page
                    .as_mut()
                    .and_then(|page| page.history.as_mut())
                {
                    history.results = Some(results);
                    history.task = None;
                    cx.notify();
                }
            });
        }));
    }

    fn leave_chat_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = &mut self.traces.page {
            page.history = None;
        }
        self.show_activity_panel(ActivityPanel::Traces, window, cx);
    }

    fn open_history_row(&mut self, row: Resumable, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_resume_chat() || self.chat_starting() {
            return;
        }
        self.show_activity_panel(ActivityPanel::Workspaces, window, cx);
        self.restore_chat(None, row, window, cx);
    }

    pub(super) fn render_chat_history(
        &self,
        look: &Look,
        history: &History,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &look.theme;
        let now = chrono::Utc::now();
        let available = self.can_resume_chat();
        let mut list = div()
            .id("history-rows")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&history.scroll)
            .flex()
            .flex_col()
            .gap_1();
        match &history.results {
            None => list = list.child(note(look, fl!("chat-resume-history-loading"))),
            Some(Err(error)) => {
                list = list.child(note(
                    look,
                    fl!("chat-resume-failed", error = error.to_string()),
                ))
            }
            Some(Ok(rows)) if rows.is_empty() => {
                let message = if history.input.read(cx).text().trim().is_empty() {
                    if history.closed {
                        fl!("chat-resume-recent-empty")
                    } else {
                        fl!("chat-resume-history-empty")
                    }
                } else {
                    fl!("chat-resume-no-match")
                };
                list = list.child(note(look, message));
            }
            Some(Ok(rows)) => {
                for (index, row) in rows.iter().take(LIMIT).enumerate() {
                    let picked = row.clone();
                    let title = row
                        .title
                        .as_deref()
                        .filter(|text| !text.trim().is_empty())
                        .map_or_else(|| fl!("chat-resume-untitled"), |text| safe_text(text, 120));
                    let mut details = vec![
                        row.agent.display_name().to_owned(),
                        safe_text(&row.cwd, 200),
                    ];
                    details.extend(row.branch.as_deref().map(|s| safe_text(s, 60)));
                    let label = if self.chat_running(&row.session).is_some() {
                        fl!("chat-resume-open")
                    } else {
                        fl!("chat-resume-history-resume")
                    };
                    list = list.child(
                        div()
                            .id(("history-row", index))
                            .debug_selector(move || format!("history-row-{index}"))
                            .flex_none()
                            .rounded(px(corners::CONTROL))
                            .bg(rgb(theme.surface))
                            .flex()
                            .items_center()
                            .gap_3()
                            .p_3()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .truncate()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(title),
                                    )
                                    .when_some(row.snippet.as_deref(), |col, s| {
                                        col.child(div().truncate().child(safe_text(s, 240)))
                                    })
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(look.small())
                                            .text_color(rgb(theme.subtext()))
                                            .child(details.join(" · ")),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(look.small())
                                    .text_color(rgb(theme.subtext()))
                                    .child(when(row.closed_at.or(row.updated_at), now)),
                            )
                            .when(available, |line| {
                                line.child(
                                    look.button(("history-open", index), label, false)
                                        .debug_selector(move || format!("history-open-{index}"))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.open_history_row(picked.clone(), window, cx)
                                        })),
                                )
                            }),
                    );
                }
                if rows.len() > LIMIT {
                    list = list.child(note(look, fl!("chat-resume-history-more", count = LIMIT)));
                }
            }
        }
        div()
            .id("chat-resume-history-page")
            .debug_selector(|| "chat-resume-history-page".into())
            .size_full()
            .bg(rgb(theme.background))
            .text_color(rgb(theme.foreground))
            .text_font(&look.ui)
            .text_size(px(look.ui.size))
            .flex()
            .flex_col()
            .gap_3()
            .p_5()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(look.ui.size + 7.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if history.closed {
                                fl!("chat-resume-recent")
                            } else {
                                fl!("commands-chat-history")
                            }),
                    )
                    .child(
                        look.button(
                            "history-filter",
                            if history.closed {
                                fl!("chat-resume-all")
                            } else {
                                fl!("chat-resume-recent")
                            },
                            false,
                        )
                        .debug_selector(|| "history-filter".into())
                        .on_click(cx.listener(|this, _, window, cx| {
                            if let Some(history) = this
                                .traces
                                .page
                                .as_mut()
                                .and_then(|page| page.history.as_mut())
                            {
                                history.closed = !history.closed;
                                window.focus(&history.input.read(cx).focus.clone(), cx);
                                this.search_chat_history(cx);
                            }
                        })),
                    )
                    .child(
                        look.button("history-back", fl!("traces-title"), false)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.leave_chat_history(window, cx)
                            })),
                    ),
            )
            .child(note(
                look,
                if available {
                    if history.closed {
                        fl!("chat-resume-recent-scope")
                    } else {
                        fl!("chat-resume-history-scope")
                    }
                } else {
                    fl!("chat-resume-history-local")
                },
            ))
            .child(history.input.clone())
            .child(list)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let Some(history) = this
                    .traces
                    .page
                    .as_ref()
                    .and_then(|page| page.history.as_ref())
                else {
                    return;
                };
                if event.keystroke.modifiers.modified() || history.input.read(cx).is_composing() {
                    return;
                }
                match event.keystroke.key.as_str() {
                    "escape" => this.leave_chat_history(window, cx),
                    "enter" => {
                        if let Some(Ok(rows)) = &history.results
                            && let Some(row) = rows.first()
                        {
                            this.open_history_row(row.clone(), window, cx);
                        }
                    }
                    _ => return,
                }
                cx.stop_propagation();
            }))
    }
}
