//! Native GPUI renderers for declarative [`RailComponent`] elements inside
//! agent-authored right-sidebar panels (and shared visual atoms like stat
//! strips and progress bars).

use super::{super::Hues, chat_rail_badge};
use crate::{
    SheprdWindow,
    chat::chats::ChatPane,
    config::{Theme, corners},
    fonts::StyledFont,
    notifications::safe_text,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{
    RailBadge, RailCell, RailComponent, RailKvRow, RailListItem, RailLogLine, RailMetric,
    RailProgress, RailStat, RailTone,
};

/// Maps a semantic [`RailTone`] to a theme-aware RGB color.
pub(super) fn tone_rgb(tone: RailTone, theme: &Theme) -> u32 {
    let hues = Hues::of(theme);
    match tone {
        RailTone::Normal => theme.foreground,
        RailTone::Muted => theme.muted,
        RailTone::Accent => hues.blue,
        RailTone::Success => hues.green,
        RailTone::Warning => hues.yellow,
        RailTone::Danger => hues.red,
        RailTone::Purple => hues.purple,
    }
}

/// Renders a compact tinted [`RailBadge`].
pub(super) fn render_rail_badge(badge: &RailBadge, theme: &Theme, size: Pixels) -> Div {
    let color = rgb(tone_rgb(badge.tone, theme));
    chat_rail_badge(safe_text(&badge.text, 64), color, size)
}

/// Renders a compact horizontal wrap of tinted counter pills (commits,
/// comments, CI, diff stats, etc.), shared by GitHub PR cards and agent panels.
pub(super) fn render_stat_strip(items: &[RailStat], theme: &Theme, size: Pixels) -> Div {
    div()
        .flex()
        .flex_wrap()
        .gap(px(4.))
        .children(items.iter().map(|stat| {
            let color = tone_rgb(stat.tone, theme);
            let tinted = !matches!(stat.tone, RailTone::Normal | RailTone::Muted);
            let bg = if tinted {
                rgb(color).opacity(0.12)
            } else {
                rgb(theme.surface)
            };
            let border = if tinted {
                rgb(color).opacity(0.32)
            } else {
                rgb(theme.active)
            };
            let text_color = if tinted {
                rgb(color)
            } else {
                rgb(theme.subtext())
            };
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(6.))
                .py(px(2.))
                .rounded(px(corners::SMALL))
                .border_1()
                .border_color(border)
                .bg(bg)
                .text_size(size)
                .text_color(text_color)
                .children(stat.icon.as_ref().map(|icon| safe_text(icon, 8)))
                .child(safe_text(&stat.label, 80))
        }))
}

/// Renders a determinate, multi-segment, or indeterminate progress bar.
pub(super) fn render_rail_progress(
    progress: &RailProgress,
    thin: bool,
    theme: &Theme,
    size: Pixels,
) -> Div {
    let height = if thin { px(4.) } else { px(5.) };
    let mut wrap = div().flex().flex_col().gap(px(4.));

    if !progress.segments.is_empty() {
        let total: u64 = progress.segments.iter().map(|seg| seg.value).sum();
        let denom = total.max(1) as f32;
        if let Some(label) = &progress.label {
            wrap = wrap.child(
                div()
                    .text_size(size)
                    .text_color(rgb(theme.subtext()))
                    .truncate()
                    .child(safe_text(label, 120)),
            );
        }
        let bar = div()
            .w_full()
            .h(height)
            .rounded_full()
            .bg(rgb(theme.active))
            .overflow_hidden()
            .flex()
            .gap(px(1.5))
            .children(progress.segments.iter().filter(|s| s.value > 0).map(|seg| {
                let share = (seg.value as f32 / denom).clamp(0., 1.);
                div()
                    .h_full()
                    .w(relative(share))
                    .rounded(px(2.))
                    .bg(rgb(tone_rgb(seg.tone, theme)))
            }));
        let legend = div()
            .flex()
            .flex_wrap()
            .gap_x(px(8.))
            .gap_y(px(2.))
            .text_size(size * 0.92)
            .text_color(rgb(theme.muted))
            .children(progress.segments.iter().map(|seg| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        div()
                            .size(px(6.))
                            .rounded_full()
                            .bg(rgb(tone_rgb(seg.tone, theme))),
                    )
                    .child(safe_text(&seg.label, 48))
            }));
        return wrap.child(bar).child(legend);
    }

    if progress.indeterminate {
        if let Some(label) = &progress.label {
            wrap = wrap.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .text_size(size)
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(theme.subtext()))
                            .child(safe_text(label, 120)),
                    )
                    .child(div().text_color(rgb(theme.muted)).child("running")),
            );
        }
        let fill = rgb(tone_rgb(
            if progress.tone == RailTone::Normal {
                RailTone::Accent
            } else {
                progress.tone
            },
            theme,
        ));
        return wrap.child(
            div()
                .w_full()
                .h(height)
                .rounded_full()
                .bg(rgb(theme.active))
                .overflow_hidden()
                .child(div().h_full().w(relative(0.42)).rounded_full().bg(fill)),
        );
    }

    let val = progress.value.unwrap_or(0);
    let max = progress.max.max(1);
    let ratio = (val as f32 / max as f32).clamp(0., 1.);
    if let Some(label) = &progress.label {
        let cap = progress
            .caption
            .clone()
            .unwrap_or_else(|| format!("{}%", (ratio * 100.).round() as u32));
        wrap = wrap.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.))
                .text_size(size)
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(rgb(theme.subtext()))
                        .child(safe_text(label, 120)),
                )
                .child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(theme.muted))
                        .child(safe_text(&cap, 32)),
                ),
        );
    }
    let fill = tone_rgb(
        if progress.tone == RailTone::Normal {
            RailTone::Accent
        } else {
            progress.tone
        },
        theme,
    );
    wrap.child(
        div()
            .w_full()
            .h(height)
            .rounded_full()
            .bg(rgb(theme.active))
            .child(
                div()
                    .h_full()
                    .w(relative(ratio))
                    .rounded_full()
                    .bg(rgb(fill)),
            ),
    )
}

impl SheprdWindow {
    /// Renders one [`RailComponent`] inside agent panel `panel_id`.
    pub(super) fn render_rail_component(
        &self,
        chat: &ChatPane,
        panel_id: &str,
        index: usize,
        component: &RailComponent,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        let small = self.chat_small_text();
        match component {
            RailComponent::Text {
                text,
                tone,
                bold,
                mono,
            } => {
                let mut el = div()
                    .min_w_0()
                    .text_size(small)
                    .text_color(rgb(tone_rgb(*tone, theme)));
                if *bold {
                    el = el.font_weight(FontWeight::SEMIBOLD);
                }
                if *mono {
                    el = el.text_font(&self.config.terminal);
                }
                el.child(safe_text(text, 800)).into_any_element()
            }
            RailComponent::Progress(progress) => {
                render_rail_progress(progress, false, theme, small).into_any_element()
            }
            RailComponent::Score {
                label,
                value,
                max,
                tone,
                hint,
                ..
            } => self
                .render_rail_score(label.as_deref(), *value, *max, *tone, hint.as_deref())
                .into_any_element(),
            RailComponent::StatStrip { items } => {
                render_stat_strip(items, theme, small).into_any_element()
            }
            RailComponent::Checklist { items, .. } => self
                .render_rail_checklist(chat, panel_id, index, items, cx)
                .into_any_element(),
            RailComponent::List { items, .. } => self
                .render_rail_list(chat, panel_id, index, items, cx)
                .into_any_element(),
            RailComponent::Grid { cols, items } => {
                self.render_rail_grid(*cols, items).into_any_element()
            }
            RailComponent::Metric(metric) => self.render_rail_metric(metric).into_any_element(),
            RailComponent::Kv { rows } => self
                .render_rail_kv(panel_id, index, rows, cx)
                .into_any_element(),
            RailComponent::Callout { tone, title, text } => self
                .render_rail_callout(*tone, title.as_deref(), text)
                .into_any_element(),
            RailComponent::Group {
                id,
                title,
                badge,
                open,
                items,
            } => self
                .render_rail_group(
                    chat,
                    panel_id,
                    id.as_deref().unwrap_or(title),
                    index,
                    title,
                    badge.as_ref(),
                    *open,
                    items,
                    cx,
                )
                .into_any_element(),
            RailComponent::Choice { id, options, value } => self
                .render_rail_choice(chat, panel_id, id, options, value.as_deref(), cx)
                .into_any_element(),
            RailComponent::Toggle { id, label, value } => self
                .render_rail_toggle(chat, panel_id, id, label, *value, cx)
                .into_any_element(),
            RailComponent::Actions { buttons } => self
                .render_rail_actions(chat, panel_id, index, buttons, cx)
                .into_any_element(),
            RailComponent::Table { columns, rows } => {
                self.render_rail_table(columns, rows).into_any_element()
            }
            RailComponent::Log { lines } => self.render_rail_log(lines).into_any_element(),
            RailComponent::Divider => super::chat_rail_divider(theme.active).into_any_element(),
        }
    }

    fn render_rail_score(
        &self,
        label: Option<&str>,
        value: u8,
        max: u8,
        tone: RailTone,
        hint: Option<&str>,
    ) -> Div {
        let theme = &self.theme;
        let small = self.chat_small_text();
        let max = max.max(1);
        let effective_tone = if tone == RailTone::Normal {
            if value >= max {
                RailTone::Success
            } else if value * 2 >= max {
                RailTone::Warning
            } else {
                RailTone::Danger
            }
        } else {
            tone
        };
        let fill = rgb(tone_rgb(effective_tone, theme));
        let mut wrap = div().flex().flex_col().gap(px(4.));
        if label.is_some() || hint.is_some() {
            wrap = wrap.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .text_size(small)
                    .children(label.map(|l| {
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(theme.subtext()))
                            .child(safe_text(l, 120))
                    }))
                    .children(hint.map(|h| {
                        div()
                            .flex_none()
                            .text_size(small * 0.92)
                            .text_color(rgb(theme.muted))
                            .child(safe_text(h, 80))
                    })),
            );
        }
        let pips = div()
            .flex()
            .w_full()
            .gap(px(3.))
            .h(px(6.))
            .children((1..=max).map(|i| {
                div().flex_1().h_full().rounded(px(3.)).bg(if i <= value {
                    fill
                } else {
                    rgb(theme.active)
                })
            }));
        wrap.child(pips)
    }

    fn render_rail_list(
        &self,
        chat: &ChatPane,
        panel_id: &str,
        comp_idx: usize,
        items: &[RailListItem],
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let small = self.chat_small_text();
        let active_bg = theme.active;
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .children(items.iter().enumerate().map(|(i, item)| {
                let dot_color = rgb(tone_rgb(item.dot, theme));
                let mut title = div().min_w_0().truncate().text_size(small);
                if item.mono {
                    title = title.text_font(&self.config.terminal);
                }
                title = title.child(safe_text(&item.title, 160));
                let mut main = div().flex_1().min_w_0().flex().flex_col().child(title);
                if let Some(sub) = &item.subtitle {
                    main = main.child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(small * 0.9)
                            .text_color(rgb(theme.muted))
                            .child(safe_text(sub, 200)),
                    );
                }
                let row_id = format!("rail-list-{panel_id}-{comp_idx}-{i}");
                let mut row = div()
                    .id(SharedString::from(row_id.clone()))
                    .debug_selector(move || row_id.clone())
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .mx(px(-4.))
                    .px(px(4.))
                    .py(px(3.))
                    .rounded(px(corners::SMALL))
                    .child(div().flex_none().size(px(7.)).rounded_full().bg(dot_color))
                    .child(main)
                    .children(item.spark.map(|pct| {
                        let share = (f32::from(pct.min(100)) / 100.).clamp(0., 1.);
                        div()
                            .flex_none()
                            .w(px(40.))
                            .h(px(4.))
                            .rounded_full()
                            .bg(rgb(theme.active))
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(share))
                                    .rounded_full()
                                    .bg(dot_color),
                            )
                    }))
                    .children(item.value.as_ref().map(|v| {
                        div()
                            .flex_none()
                            .text_font(&self.config.terminal)
                            .text_size(small * 0.92)
                            .text_color(rgb(theme.subtext()))
                            .child(safe_text(v, 48))
                    }))
                    .children(
                        item.badge
                            .as_ref()
                            .map(|b| render_rail_badge(b, theme, small * 0.92)),
                    );
                if let Some(action) = item.action.clone() {
                    let pane = chat.target.pane_id.clone();
                    row = row
                        .cursor_pointer()
                        .hover(move |r| r.bg(rgb(active_bg)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            this.run_rail_action(&pane, &action, window, cx);
                        }));
                }
                row
            }))
    }

    fn render_rail_grid(&self, cols: u8, items: &[RailMetric]) -> Div {
        let cols = usize::from(cols.clamp(2, 3));
        let mut container = div().flex().flex_col().gap(px(5.));
        for chunk in items.chunks(cols) {
            let mut row = div().flex().gap(px(5.)).w_full();
            for metric in chunk {
                row = row.child(self.render_rail_metric(metric).flex_1().min_w_0());
            }
            container = container.child(row);
        }
        container
    }

    fn render_rail_metric(&self, metric: &RailMetric) -> Div {
        let theme = &self.theme;
        let small = self.chat_small_text();
        let val_color = rgb(tone_rgb(metric.tone, theme));
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(px(7.))
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.surface))
            .child(
                div()
                    .text_size(small * 0.9)
                    .text_color(rgb(theme.muted))
                    .truncate()
                    .child(safe_text(&metric.label, 80)),
            )
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .justify_between()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(small * 1.25)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(val_color)
                            .truncate()
                            .child(safe_text(&metric.value, 48)),
                    )
                    .children(metric.delta.as_ref().map(|delta| {
                        chat_rail_badge(safe_text(delta, 24), val_color, small * 0.88)
                    })),
            )
    }

    fn render_rail_kv(
        &self,
        panel_id: &str,
        comp_idx: usize,
        rows: &[RailKvRow],
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let small = self.chat_small_text();
        let hues = Hues::of(theme);
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(7.))
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.surface))
            .children(rows.iter().enumerate().map(|(i, row)| {
                let mut val = div().min_w_0().truncate().text_size(small);
                if row.mono {
                    val = val.text_font(&self.config.terminal);
                }
                let val_el: AnyElement =
                    if let Some(url) = row.url.as_deref().filter(|u| u.starts_with("https://")) {
                        let url_clone = url.to_owned();
                        div()
                            .id(SharedString::from(format!(
                                "rail-kv-url-{panel_id}-{comp_idx}-{i}"
                            )))
                            .min_w_0()
                            .truncate()
                            .text_size(small)
                            .text_color(rgb(hues.blue))
                            .cursor_pointer()
                            .child(format!("{} ↗", safe_text(&row.value, 120)))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(move |_: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                if url_clone.starts_with("https://") {
                                    cx.open_url(&url_clone);
                                }
                            })
                            .into_any_element()
                    } else {
                        val.child(safe_text(&row.value, 160)).into_any_element()
                    };
                let copy_btn = row.copy.then(|| {
                    let copy_text = row.value.clone();
                    let hover_bg = theme.active;
                    div()
                        .id(SharedString::from(format!(
                            "rail-kv-cp-{panel_id}-{comp_idx}-{i}"
                        )))
                        .flex_none()
                        .px(px(4.))
                        .rounded(px(corners::SMALL))
                        .cursor_pointer()
                        .text_size(small * 0.9)
                        .text_color(rgb(theme.muted))
                        .hover(move |b| b.bg(rgb(hover_bg)))
                        .child("⧉")
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            crate::window::clipboard::write::write_item(
                                ClipboardItem::new_string(copy_text.clone()),
                                cx,
                            );
                            this.show_flash(
                                crate::window::Flash::success(crate::i18n::fl!("chat-rail-copied")),
                                cx,
                            );
                        }))
                });
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_none()
                            .text_size(small)
                            .text_color(rgb(theme.muted))
                            .child(safe_text(&row.key, 80)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .min_w_0()
                            .gap(px(4.))
                            .child(val_el)
                            .children(
                                row.badge
                                    .as_ref()
                                    .map(|b| render_rail_badge(b, theme, small * 0.9)),
                            )
                            .children(copy_btn),
                    )
            }))
    }

    fn render_rail_callout(&self, tone: RailTone, title: Option<&str>, text: &str) -> Div {
        let theme = &self.theme;
        let small = self.chat_small_text();
        let color = rgb(tone_rgb(
            if tone == RailTone::Normal {
                RailTone::Accent
            } else {
                tone
            },
            theme,
        ));
        let glyph = match tone {
            RailTone::Warning => "▲",
            RailTone::Danger => "✕",
            RailTone::Success => "✓",
            _ => "ⓘ",
        };
        div()
            .flex()
            .items_start()
            .gap(px(7.))
            .p(px(8.))
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(color.opacity(0.32))
            .bg(color.opacity(0.10))
            .child(
                div()
                    .flex_none()
                    .text_size(small)
                    .text_color(color)
                    .child(glyph),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(title.map(|t| {
                        div()
                            .text_size(small)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(safe_text(t, 120))
                    }))
                    .child(
                        div()
                            .text_size(small * 0.95)
                            .text_color(rgb(theme.subtext()))
                            .child(safe_text(text, 400)),
                    ),
            )
    }

    fn render_rail_table(&self, columns: &[String], rows: &[Vec<RailCell>]) -> Div {
        let theme = &self.theme;
        let small = self.chat_small_text();
        let header = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .pb(px(4.))
            .border_b_1()
            .border_color(rgb(theme.active))
            .children(columns.iter().enumerate().map(|(i, col)| {
                let mut cell = div()
                    .min_w_0()
                    .truncate()
                    .text_size(small * 0.88)
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(theme.muted));
                if i == 0 {
                    cell = cell.flex_1();
                } else {
                    cell = cell.flex_none().min_w(px(44.));
                }
                cell.child(safe_text(col, 48))
            }));
        let body = div().flex().flex_col().children(rows.iter().map(|row| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .py(px(3.))
                .border_b_1()
                .border_color(rgb(theme.active).opacity(0.5))
                .children(row.iter().enumerate().map(|(i, cell)| {
                    let inner: AnyElement = match cell {
                        RailCell::Text(t) => div()
                            .min_w_0()
                            .truncate()
                            .text_size(small * 0.94)
                            .when(i > 0, |d| d.text_font(&self.config.terminal))
                            .child(safe_text(t, 80))
                            .into_any_element(),
                        RailCell::Badge(b) => {
                            render_rail_badge(b, theme, small * 0.88).into_any_element()
                        }
                    };
                    if i == 0 {
                        div().flex_1().min_w_0().child(inner)
                    } else {
                        div().flex_none().min_w(px(44.)).child(inner)
                    }
                }))
        }));
        div().flex().flex_col().child(header).child(body)
    }

    fn render_rail_log(&self, lines: &[RailLogLine]) -> Div {
        let theme = &self.theme;
        let small = self.chat_small_text();
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(px(7.))
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.background))
            .text_font(&self.config.terminal)
            .text_size(small * 0.9)
            .children(lines.iter().map(|line| {
                let color = if line.tone == RailTone::Normal {
                    theme.subtext()
                } else {
                    tone_rgb(line.tone, theme)
                };
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(color))
                    .child(safe_text(&line.text, 240))
            }))
    }
}
