//! Concept 05 Command Deck visual widgets: quick-filter chip strip, high-signal
//! rows with `1`–`9` teleport keycaps and inline blocked-agent action buttons,
//! and the compact shortcut footer.

use super::{
    AgentFilter, Filter, Palette,
    deck::{self, DeckCounts, InlinePrompt, PrPill, QuickFilter},
};
use crate::{
    SheprdWindow,
    config::{Theme, corners, mix},
    direction::Logical,
    i18n::fl,
    sidebar::Indicators,
};
use gpui::{prelude::*, *};
use sheprd_client::protocol::AgentStatus;

/// Row height in the uniform list, giving room for the 28px agent tile,
/// 2-line high-signal metadata, and inline action buttons.
pub(super) fn row_height(ui: &crate::config::FontConfig) -> f32 {
    ui.line_height() * 2. + 24.
}

/// High-contrast foreground ink on a solid accent fill (`bg`).
pub(super) fn on_fill(bg: u32) -> u32 {
    let r = f32::from(((bg >> 16) & 255) as u8);
    let g = f32::from(((bg >> 8) & 255) as u8);
    let b = f32::from((bg & 255) as u8);
    let luma = 0.299 * r + 0.587 * g + 0.114 * b;
    if luma > 150. { 0x111116 } else { 0xffffff }
}

fn is_light(theme: &Theme) -> bool {
    let r = f32::from(((theme.surface >> 16) & 255) as u8);
    let g = f32::from(((theme.surface >> 8) & 255) as u8);
    let b = f32::from((theme.surface & 255) as u8);
    0.299 * r + 0.587 * g + 0.114 * b > 140.
}

fn chip_shell(theme: &Theme, active: bool, active_bg: u32, font_size: f32) -> Div {
    let border = mix(theme.surface, theme.muted, 32);
    div()
        .flex_none()
        .row()
        .items_center()
        .gap(px(5.))
        .px(px(10.))
        .py(px(3.))
        .rounded_full()
        .border_1()
        .text_size(px(font_size))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .map(|chip| {
            if active {
                chip.bg(rgb(active_bg))
                    .border_color(rgb(active_bg))
                    .text_color(rgb(on_fill(active_bg)))
            } else {
                chip.bg(rgb(theme.surface))
                    .border_color(rgb(border))
                    .text_color(rgb(theme.muted))
                    .hover(|s| s.bg(rgb(theme.active)).text_color(rgb(theme.foreground)))
            }
        })
}

fn dot(color: u32, size: f32) -> Div {
    div()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .bg(rgb(color))
}

impl SheprdWindow {
    fn palette_indicators(&self) -> Indicators {
        Indicators::new(
            self.settings.shared.as_ref(),
            self.config.status_icons,
            false,
            is_light(&self.theme),
            &self.theme,
        )
    }

    /// Quick-filter chip strip for the default `All` Command Deck view:
    /// `All`, `Needs You`, `Working`, plus active project/repo chips.
    pub(super) fn palette_deck_chips(
        &self,
        palette: &Palette,
        counts: DeckCounts,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let indicators = self.palette_indicators();
        let primary = theme.primary();
        let red = indicators.color(AgentStatus::Blocked);
        let working = indicators.color(AgentStatus::Working);
        let chip_font = (self.config.ui.size - 1.5).max(10.5);
        let strip_bg = mix(theme.surface, theme.background, 35);

        let all_label = if counts.agents > 0 {
            fl!("palette-deck-chip-all", count = counts.agents)
        } else {
            fl!("palette-deck-chip-all-empty")
        };
        let blocked_label = if counts.blocked > 0 {
            fl!("palette-deck-chip-needs-you-count", count = counts.blocked)
        } else {
            fl!("palette-deck-chip-needs-you")
        };
        let working_label = if counts.working > 0 {
            fl!("palette-deck-chip-working-count", count = counts.working)
        } else {
            fl!("palette-deck-chip-working")
        };

        let all_active = palette.quick_filter == QuickFilter::All;
        let blocked_active = palette.quick_filter == QuickFilter::NeedsYou;
        let working_active = palette.quick_filter == QuickFilter::Working;

        let refocus = |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            if let Some(palette) = &this.menu.palette {
                let focus = palette.search.read(cx).focus.clone();
                window.focus(&focus, cx);
            }
        };

        div()
            .debug_selector(|| "palette-deck-chips".into())
            .flex_none()
            .px(px(14.))
            .py(px(7.))
            .bg(rgb(strip_bg))
            .border_b_1()
            .border_color(rgb(theme.active))
            .row()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .child(
                chip_shell(theme, all_active, primary, chip_font)
                    .id("palette-deck-chip-all")
                    .debug_selector(|| "palette-deck-chip-all".into())
                    .child(all_label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.set_palette_quick_filter(QuickFilter::All, cx);
                        refocus(this, window, cx);
                    })),
            )
            .child(
                chip_shell(theme, blocked_active, theme.palette[1], chip_font)
                    .id("palette-deck-chip-blocked")
                    .debug_selector(|| "palette-deck-chip-blocked".into())
                    .child(dot(
                        if blocked_active {
                            on_fill(theme.palette[1])
                        } else {
                            red
                        },
                        6.,
                    ))
                    .child(blocked_label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.set_palette_quick_filter(QuickFilter::NeedsYou, cx);
                        refocus(this, window, cx);
                    })),
            )
            .child(
                chip_shell(theme, working_active, primary, chip_font)
                    .id("palette-deck-chip-working")
                    .debug_selector(|| "palette-deck-chip-working".into())
                    .child(dot(
                        if working_active {
                            on_fill(primary)
                        } else {
                            working
                        },
                        6.,
                    ))
                    .child(working_label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.set_palette_quick_filter(QuickFilter::Working, cx);
                        refocus(this, window, cx);
                    })),
            )
            .children(
                palette
                    .project_chips
                    .iter()
                    .enumerate()
                    .map(|(index, chip)| {
                        let name = chip.name.clone();
                        let filter = QuickFilter::Project(name.to_string());
                        let active = palette.quick_filter == filter;
                        let color = deck::project_color(&name, theme);
                        chip_shell(theme, active, primary, chip_font)
                            .id(("palette-deck-chip-project", index))
                            .debug_selector(move || format!("palette-deck-chip-project-{index}"))
                            .max_w(px(180.))
                            .min_w_0()
                            .overflow_hidden()
                            .child(dot(if active { on_fill(primary) } else { color }, 6.))
                            .child(div().min_w_0().truncate().child(name))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.set_palette_quick_filter(filter.clone(), cx);
                                refocus(this, window, cx);
                            }))
                    }),
            )
    }

    /// Go To's status chips (preserving `palette-agent-filter-*` selectors)
    /// plus active project/repo chips for one-click narrowing.
    pub(super) fn palette_navigation_chips(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let primary = theme.primary();
        let chip_font = (self.config.ui.size - 1.5).max(10.5);
        let strip_bg = mix(theme.surface, theme.background, 35);

        div()
            .flex_none()
            .px(px(14.))
            .py(px(7.))
            .bg(rgb(strip_bg))
            .border_b_1()
            .border_color(rgb(theme.active))
            .row()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .children(AgentFilter::ALL.into_iter().map(|filter| {
                let active = filter == palette.agent_filter;
                chip_shell(theme, active, primary, chip_font)
                    .id(("palette-agent-filter", filter as usize))
                    .debug_selector(move || format!("palette-agent-filter-{}", filter.name()))
                    .child(filter.label())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.set_palette_agent_filter(filter, cx);
                        if let Some(palette) = &this.menu.palette {
                            let focus = palette.search.read(cx).focus.clone();
                            window.focus(&focus, cx);
                        }
                    }))
            }))
            .children(
                palette
                    .project_chips
                    .iter()
                    .enumerate()
                    .map(|(index, chip)| {
                        let name = chip.name.clone();
                        let filter = QuickFilter::Project(name.to_string());
                        let active = palette.quick_filter == filter;
                        let color = deck::project_color(&name, theme);
                        chip_shell(theme, active, primary, chip_font)
                            .id(("palette-nav-project", index))
                            .debug_selector(move || format!("palette-deck-chip-project-{index}"))
                            .max_w(px(180.))
                            .min_w_0()
                            .overflow_hidden()
                            .child(dot(if active { on_fill(primary) } else { color }, 6.))
                            .child(div().min_w_0().truncate().child(name))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.set_palette_quick_filter(filter.clone(), cx);
                                if let Some(palette) = &this.menu.palette {
                                    let focus = palette.search.read(cx).focus.clone();
                                    window.focus(&focus, cx);
                                }
                            }))
                    }),
            )
    }

    /// High-signal Command Deck row: `1`–`9` teleport keycap, agent icon +
    /// status mark tile, title + colored project + host, pending question or
    /// latest snippet, and inline action buttons / PR pill / elapsed time.
    pub(super) fn palette_deck_row(
        &self,
        palette: &Palette,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let hit = &palette.filtered[index];
        let entry = &palette.entries[hit.index];
        let theme = &self.theme;
        let light = is_light(theme);
        let indicators = self.palette_indicators();
        let depth = if palette.query.trim().is_empty() {
            hit.depth
        } else {
            0
        };
        let is_selected = index == palette.selected;
        let is_blocked = entry.status == Some(AgentStatus::Blocked);
        let red_raw = theme.palette[1];
        let red_ink = indicators.color(AgentStatus::Blocked);
        let card_bg = if is_blocked {
            if is_selected {
                mix(theme.active, red_raw, if light { 16 } else { 22 })
            } else {
                mix(theme.surface, red_raw, if light { 9 } else { 14 })
            }
        } else if is_selected {
            theme.active
        } else {
            theme.surface
        };
        let hover_bg = if is_blocked {
            mix(theme.active, red_raw, if light { 18 } else { 26 })
        } else {
            theme.active
        };
        let card_border = if is_blocked {
            mix(theme.surface, red_raw, if light { 30 } else { 38 })
        } else {
            card_bg
        };

        let ui_size = self.config.ui.size;
        let meta_size = (ui_size - 1.5).max(10.5);
        let matched = HighlightStyle {
            color: Some(rgb(theme.primary()).into()),
            font_weight: Some(FontWeight::BOLD),
            ..Default::default()
        };
        let styled = |text: &SharedString, ranges: &[std::ops::Range<usize>]| {
            StyledText::new(text.clone())
                .with_highlights(ranges.iter().map(|range| (range.clone(), matched)))
        };

        let show_workspace = entry.deck.workspace.as_ref().filter(|workspace| {
            !entry.label.contains(workspace.as_ref())
                && entry.deck.project.as_deref() != Some(workspace.as_ref())
        });
        let show_project = entry
            .deck
            .project
            .as_ref()
            .filter(|proj| proj.as_ref() != entry.label.as_ref());
        let subtitle: AnyElement = if !hit.highlights.detail.is_empty() {
            styled(&entry.detail, &hit.highlights.detail).into_any_element()
        } else if let Some(snippet) = &entry.deck.snippet {
            snippet.clone().into_any_element()
        } else {
            entry.detail.clone().into_any_element()
        };

        let keycap = (index < 9).then(|| {
            let key_bg = mix(theme.surface, theme.background, 40);
            let key_border = mix(theme.surface, theme.muted, 34);
            div()
                .debug_selector(move || format!("palette-keycap-{index}"))
                .flex_none()
                .size(px(20.))
                .rounded(px(5.))
                .border_1()
                .border_color(rgb(if is_selected {
                    theme.primary()
                } else {
                    key_border
                }))
                .bg(rgb(key_bg))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px((ui_size - 2.).max(10.)))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(if is_selected {
                    theme.foreground
                } else {
                    theme.muted
                }))
                .child(format!("{}", index + 1))
        });

        let agent_tile = entry.deck.agent_icon.map(|icon| {
            let status = entry.status.unwrap_or(AgentStatus::Unknown);
            let status_color = indicators.color(status);
            let tile_bg = mix(theme.surface, status_color, if light { 14 } else { 20 });
            let tile_border = mix(theme.surface, status_color, if light { 28 } else { 36 });
            div()
                .flex_none()
                .relative()
                .size(px(28.))
                .rounded(px(7.))
                .bg(rgb(tile_bg))
                .border_1()
                .border_color(rgb(tile_border))
                .flex()
                .items_center()
                .justify_center()
                .child(icon.element(16., theme.foreground))
                .child(
                    div()
                        .absolute()
                        .bottom(px(-2.))
                        .inset_e(px(-2.))
                        .size(px(9.))
                        .rounded_full()
                        .bg(rgb(status_color))
                        .border_1()
                        .border_color(rgb(card_bg)),
                )
        });

        let trailing =
            self.palette_row_trailing(entry, index, is_blocked, red_ink, meta_size, indicators, cx);

        let action = entry.action.clone();
        // Outer wrapper spans the full list width to preserve row-bounds invariants;
        // inner card carries the rounded Command Deck treatment.
        div()
            .id(index)
            .debug_selector(move || format!("palette-row-{index}"))
            .w_full()
            .h(px(row_height(&self.config.ui)))
            .px(px(8.))
            .py(px(2.))
            .child(
                div()
                    .size_full()
                    .overflow_hidden()
                    .ps(px(10. + 16. * depth as f32))
                    .pe(px(10.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(rgb(card_border))
                    .bg(rgb(card_bg))
                    .hover(move |s| s.bg(rgb(hover_bg)))
                    .row()
                    .items_center()
                    .gap(px(10.))
                    .cursor_pointer()
                    .when_some(keycap, |row, cap| row.child(cap))
                    .when_some(agent_tile, |row, tile| row.child(tile))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .child(
                                div()
                                    .row()
                                    .items_center()
                                    .gap(px(6.))
                                    .min_w_0()
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .flex_shrink(1.)
                                            .min_w_0()
                                            .truncate()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(styled(&entry.label, &hit.highlights.label)),
                                    )
                                    .when_some(show_workspace, |line, workspace| {
                                        line.child(
                                            div()
                                                .flex_shrink(2.)
                                                .min_w_0()
                                                .max_w(px(120.))
                                                .truncate()
                                                .text_size(px(meta_size))
                                                .text_color(rgb(theme.muted))
                                                .child(workspace.clone()),
                                        )
                                    })
                                    .when_some(show_project, |line, project| {
                                        line.child(
                                            div()
                                                .flex_shrink(2.)
                                                .min_w_0()
                                                .max_w(px(120.))
                                                .truncate()
                                                .text_size(px(meta_size))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(deck::project_color(
                                                    project, theme,
                                                )))
                                                .child(project.clone()),
                                        )
                                    })
                                    .when_some(entry.deck.host.as_ref(), |line, host| {
                                        line.child(
                                            div()
                                                .flex_shrink(2.)
                                                .min_w_0()
                                                .max_w(px(96.))
                                                .truncate()
                                                .text_size(px(meta_size))
                                                .text_color(rgb(theme.muted))
                                                .child(format!("· {host}")),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px((ui_size - 1.).max(10.5)))
                                    .text_color(rgb(theme.muted))
                                    .child(subtitle),
                            ),
                    )
                    .child(trailing),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.activate_palette(action.clone(), window, cx)
            }))
    }

    #[allow(clippy::too_many_arguments)]
    fn palette_row_trailing(
        &self,
        entry: &super::Entry,
        row_index: usize,
        is_blocked: bool,
        red_ink: u32,
        meta_size: f32,
        indicators: Indicators,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let container = div().flex_none().row().items_center().gap(px(6.));
        if is_blocked && let Some(prompt) = &entry.deck.inline_prompt {
            return self.render_inline_buttons(row_index, prompt, meta_size, cx);
        }
        if entry.deck.answered {
            let ready = theme.ink(theme.palette[2]);
            let bg = mix(theme.surface, theme.palette[2], 18);
            return container.child(
                div()
                    .debug_selector(move || format!("palette-answered-{row_index}"))
                    .px(px(8.))
                    .py(px(2.))
                    .rounded_full()
                    .bg(rgb(bg))
                    .text_size(px(meta_size))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(ready))
                    .child(fl!("palette-deck-answered")),
            );
        }
        if is_blocked {
            let bg = mix(theme.surface, theme.palette[1], 20);
            let border = mix(theme.surface, theme.palette[1], 45);
            return container.child(
                div()
                    .debug_selector(move || format!("palette-needs-you-{row_index}"))
                    .px(px(8.))
                    .py(px(2.))
                    .rounded_full()
                    .border_1()
                    .border_color(rgb(border))
                    .bg(rgb(bg))
                    .text_size(px(meta_size))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(red_ink))
                    .child(fl!("palette-deck-needs-you")),
            );
        }
        let now_ms = crate::chat::now_ms();
        let show_badge = !entry.badge.is_empty()
            && (entry.status.is_none() || (entry.deck.pr.is_none() && entry.deck.time.is_none()));
        container
            .when_some(entry.deck.pr.as_ref(), |row, pr| {
                row.child(render_pr_pill(pr, theme, meta_size))
            })
            .when_some(entry.deck.time, |row, time| {
                row.child(
                    div()
                        .flex_none()
                        .text_size(px(meta_size))
                        .text_color(rgb(theme.muted))
                        .child(time.format(now_ms)),
                )
            })
            .when(show_badge, |row| {
                let color = entry
                    .status
                    .map_or(theme.muted, |status| indicators.color(status));
                row.child(
                    div()
                        .flex_none()
                        .text_size(px(meta_size))
                        .text_color(rgb(color))
                        .child(entry.badge.clone()),
                )
            })
    }

    fn render_inline_buttons(
        &self,
        row_index: usize,
        prompt: &InlinePrompt,
        meta_size: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let red_fill = theme.palette[1];
        let red_hover = mix(red_fill, 0x000000, 12);
        let secondary_border = mix(theme.surface, theme.muted, 42);
        // Share a bounded width budget so two long single-choice answers
        // truncate cleanly and never overflow narrow windows (e.g. 360px).
        div()
            .flex_shrink(1.)
            .min_w_0()
            .max_w(relative(0.46))
            .row()
            .items_center()
            .gap(px(6.))
            .children(
                prompt
                    .options
                    .iter()
                    .enumerate()
                    .map(|(opt_index, option)| {
                        let pane_id = prompt.chat_pane_id.clone();
                        let target = prompt.target.clone();
                        let endpoint = prompt.endpoint.clone();
                        let permission_id = prompt.permission_id;
                        let command = option.command.clone();
                        let primary = option.primary;
                        div()
                            .id((
                                "palette-inline-action",
                                (row_index as u64) * 8 + opt_index as u64,
                            ))
                            .debug_selector(move || {
                                format!("palette-inline-action-{row_index}-{opt_index}")
                            })
                            .flex_shrink(1.)
                            .min_w_0()
                            .max_w(px(160.))
                            .overflow_hidden()
                            .px(px(9.))
                            .py(px(3.))
                            .rounded(px(corners::CONTROL))
                            .border_1()
                            .text_size(px(meta_size))
                            .font_weight(FontWeight::SEMIBOLD)
                            .cursor_pointer()
                            .map(|button| {
                                if primary {
                                    button
                                        .bg(rgb(red_fill))
                                        .border_color(rgb(red_fill))
                                        .text_color(rgb(on_fill(red_fill)))
                                        .hover(move |s| s.bg(rgb(red_hover)))
                                } else {
                                    button
                                        .bg(rgb(theme.surface))
                                        .border_color(rgb(secondary_border))
                                        .text_color(rgb(theme.foreground))
                                        .hover(|s| s.bg(rgb(theme.active)))
                                }
                            })
                            .child(div().min_w_0().truncate().child(option.label.clone()))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                this.answer_palette_inline(
                                    pane_id.clone(),
                                    target.clone(),
                                    endpoint.clone(),
                                    permission_id,
                                    command.clone(),
                                    cx,
                                );
                                if let Some(palette) = &this.menu.palette {
                                    let focus = palette.search.read(cx).focus.clone();
                                    window.focus(&focus, cx);
                                }
                            }))
                    }),
            )
    }

    /// Compact footer hint bar showing active Command Deck shortcuts.
    pub(super) fn palette_footer(&self, palette: &Palette, counts: DeckCounts) -> Div {
        let theme = &self.theme;
        let footer_bg = mix(theme.surface, theme.background, 35);
        let hint = if palette.busy() {
            fl!("palette-opening-project")
        } else if palette.filter == Filter::Navigation {
            fl!("palette-go-to-hints")
        } else if counts.has_inline_prompts {
            fl!("palette-deck-hints-blocked")
        } else {
            fl!("palette-hints")
        };
        div()
            .debug_selector(|| "palette-status".into())
            .flex_none()
            .px(px(16.))
            .py(px(9.))
            .bg(rgb(footer_bg))
            .border_t_1()
            .border_color(rgb(theme.active))
            .text_size(px((self.config.ui.size - 1.5).max(10.5)))
            .text_color(rgb(theme.muted))
            .child(div().truncate().child(hint))
    }
}

fn render_pr_pill(pr: &PrPill, theme: &Theme, font_size: f32) -> Div {
    let color = crate::pull_request::tone_color(pr.tone, theme);
    let bg = mix(theme.surface, color, 16);
    div()
        .flex_none()
        .row()
        .items_center()
        .gap(px(4.))
        .px(px(7.))
        .py(px(2.))
        .rounded_full()
        .bg(rgb(bg))
        .text_size(px(font_size))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(color))
        .child(if pr.ready { "✓" } else { "●" })
        .child(pr.label.clone())
}
