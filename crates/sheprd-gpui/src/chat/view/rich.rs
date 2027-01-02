//! Native rich blocks. No HTML is executed and code-copy buttons only copy.
use crate::chat::code_block::scroll_sideways;
use crate::chat::{
    rich::{Block, Inline, Kind, Scale, Size, Style},
    visual::{Shown, VisualId, Visuals},
};
use crate::i18n::fl;
use crate::{SheprdWindow, fonts::StyledFont};
use gpui::{prelude::*, *};
use pulldown_cmark::{Alignment, HeadingLevel};
use std::ops::Range;

mod accents;
mod code;
mod inline;
pub(super) mod links;
mod rhythm;

use super::{
    copy,
    layout::{Voice, layout_for},
    selection::{Fragment, Scope, chips, selectable, styled_text},
};
use crate::chat::selection::Cell;
use accents::{Accents, code_ink, page_chip};
use inline::{Piece, Runs, rise, text_baseline};
use links::Links;

/// The prose's line height, in ems; inline formulas find its baseline with it.
const LINE_HEIGHT: f32 = 1.6;
/// Room inside a page's code chip, at each end: a narrow space that lines
/// do not break at, so what follows the code clears the chip.
const CHIP_PAD: &str = "\u{202f}";

struct RichContext<'a, 'b, 'c> {
    tail: Option<TextLayout>,
    /// The chat drawing the blocks, whose buttons' choices they follow.
    pane_id: &'a str,
    /// The message's accents; `None` keeps the ink of a colored fill.
    accents: Option<Accents>,
    visuals: &'a Visuals,
    links: Links,
    selection: &'a Scope<'a>,
    /// The text's size: the chat's, or a layout's for a quieter voice,
    /// scaled up within a heading.
    size: f32,
    /// The message's text size, which a heading does not scale.
    message: f32,
    /// How the message, or the page, is set.
    voice: Voice,
    cx: &'b mut Context<'c, SheprdWindow>,
}

impl SheprdWindow {
    pub(super) fn render_chat_rich(
        &self,
        routing: (&str, links::Mode),
        blocks: &[Block],
        visuals: &Visuals,
        selection: &Scope<'_>,
        voice: Voice,
        cx: &mut Context<Self>,
    ) -> Div {
        self.render_rich_with_tail(routing, blocks, visuals, selection, voice, cx)
            .0
    }

    pub(super) fn render_rich_with_tail(
        &self,
        routing: (&str, links::Mode),
        blocks: &[Block],
        visuals: &Visuals,
        selection: &Scope<'_>,
        voice: Voice,
        cx: &mut Context<Self>,
    ) -> (Div, Option<TextLayout>) {
        let (pane_id, mode) = routing;
        let mut links = Links::new(self, pane_id, cx);
        links.mode = mode;
        let look = self.chat_look();
        let layout = layout_for(self.config.chat.layout);
        let size = voice.size;
        let accents = if voice.page {
            Some(Accents::page(&self.theme))
        } else {
            layout
                .ground(voice.side, &look)
                .map(|ground| Accents::on(&self.theme, ground))
        };
        let mut context = RichContext {
            tail: None,
            pane_id,
            accents,
            visuals,
            links,
            selection,
            size,
            message: size,
            voice,
            cx,
        };
        // A reading width the user chose is followed as set; at the default,
        // prose keeps to a book's measure inside the wider column. A page's
        // own sheet sets how wide it reads.
        let measure = (!voice.page
            && self.config.chat.max_width == crate::config::chat::DEFAULT_MAX_WIDTH)
            .then_some(size * rhythm::MEASURE);
        let space_before = if voice.page {
            rhythm::page_space_before
        } else {
            rhythm::space_before
        };
        let body = div()
            .flex()
            .flex_col()
            .min_w_0()
            .when(voice.page || !layout.mono_prose(), |view| {
                view.text_font(&self.config.ui)
            })
            .text_size(px(size))
            .when_some(layout.prose(&look), |view, ink| view.text_color(rgb(ink)))
            .line_height(relative(LINE_HEIGHT))
            .children(blocks.iter().enumerate().map(|(index, block)| {
                context.tail = None;
                let element = match block {
                    Block::Paragraph {
                        kind,
                        indent,
                        content,
                    } => self
                        .rich_paragraph(*kind, *indent, content, index, &mut context)
                        .into_any_element(),
                    Block::Math { id, source } => {
                        let formula = self.rich_math(*id, source, visuals, None, voice, context.cx);
                        let formula = match selection.fragment(Cell::block(index)) {
                            Some(fragment) => fragment.atomic(formula, &self.theme, context.cx),
                            None => formula,
                        };
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(formula)
                            .child(self.rich_copy(copy::LATEX, source.clone(), context.cx))
                            .into_any_element()
                    }
                    Block::Code {
                        id,
                        language,
                        source,
                        ..
                    } => self
                        .rich_code(*id, language, source, index, &mut context)
                        .into_any_element(),
                    Block::Table { align, rows } => self
                        .rich_table(align, rows, index, &mut context)
                        .into_any_element(),
                };
                if !matches!(block, Block::Paragraph { .. }) {
                    context.tail = None;
                }
                let previous = index.checked_sub(1).and_then(|before| blocks.get(before));
                div()
                    .id(("rich-block", index))
                    .min_w_0()
                    .pt(px(size * space_before(previous, block)))
                    .when_some(
                        measure.filter(|_| rhythm::is_prose(block)),
                        |row, measure| row.max_w(px(measure)),
                    )
                    .child(element)
            }));
        (body, context.tail)
    }

    fn rich_paragraph(
        &self,
        kind: Kind,
        indent: usize,
        content: &[Inline],
        block: usize,
        context: &mut RichContext<'_, '_, '_>,
    ) -> Div {
        let row = div().min_w_0().pl(px(indent.min(6) as f32 * 20.));
        if kind == Kind::Rule {
            return row.h(px(1.)).bg(rgb(self.theme.active));
        }
        let page = context.voice.page;
        let scale = if page {
            rhythm::page_heading_scale
        } else {
            rhythm::heading_scale
        };
        let row = row
            .when_some(heading(kind), |row, level| {
                row.font_weight(FontWeight::SEMIBOLD)
                    .when_some(context.accents, |row, accents| {
                        row.text_color(rgb(accents.heading))
                    })
                    .text_size(px(context.size * scale(level)))
                    .line_height(relative(1.3))
                    .when(page && rhythm::ruled(level), |row| {
                        row.pb(px(context.size * 0.35))
                            .border_b_1()
                            .border_color(rgb(self.theme.active))
                    })
            })
            // A quote owns its fill and ink, so it reads in any message.
            .when(kind == Kind::Quote, |row| {
                row.px(px(12.))
                    .py(px(7.))
                    .rounded(px(4.))
                    .bg(rgb(self.theme.surface))
                    .text_color(rgb(self.theme.foreground))
                    .border_l_2()
                    .border_color(rgb(self.theme.ink(self.theme.palette[4])))
            });
        let marker = match kind {
            // Each depth of a page's lists has its own mark.
            Kind::Bullet if page && indent % 2 == 1 => Some("◦".to_owned()),
            Kind::Bullet => Some("•".to_owned()),
            Kind::Numbered(n) => Some(format!("{n}.")),
            _ => None,
        };
        // Formulas and sized words in a heading scale from the heading's size.
        let (prose, message) = (context.size, context.message);
        if let Some(level) = heading(kind) {
            context.size = prose * scale(level);
            // A formula's scale already holds a message's heading.
            context.message *= scale(level) / rhythm::heading_scale(level);
        }
        let inline = self.rich_inline(
            content,
            context.selection.fragment(Cell::block(block)),
            context,
        );
        (context.size, context.message) = (prose, message);
        if let Some(marker) = marker {
            row.flex()
                .gap(px(8.))
                .child(div().flex_none().child(marker))
                .child(inline.flex_1())
        } else {
            row.child(inline)
        }
    }

    /// Text words and formulas share one wrapping flow; an inline formula
    /// never becomes its own block. Words retain their whitespace and style.
    fn rich_inline(
        &self,
        content: &[Inline],
        fragment: Option<Fragment>,
        context: &mut RichContext<'_, '_, '_>,
    ) -> Div {
        let content = context.links.content(content);
        let page = context.voice.page;
        let button_fill = rgb(self.theme.primary()).opacity(0.14);
        let pad = if page { CHIP_PAD } else { "" };
        // Shape prose as a single run sequence: preserves kerning, wrapping,
        // links and inline-code fonts without allocating one element per word.
        if let Some(Prose { text, spans }) = prose_spans(&content, pad) {
            let highlights = spans.iter().flat_map(|(range, style)| {
                let mut highlight =
                    context
                        .links
                        .mode
                        .highlight(self.rich_style(style, context.accents, page));
                if page {
                    // Its chip is painted under the text, with round corners.
                    highlight.background_color = None;
                }
                // The font of the code is set on whole runs, so its pads,
                // in the prose's own, are runs apart.
                let code = code_within(range, style, pad);
                [range.start..code.start, code.clone(), code.end..range.end]
                    .into_iter()
                    .filter(|run| !run.is_empty())
                    .map(move |run| (run, highlight))
            });
            let fonts = spans
                .iter()
                .filter(|(_, style)| style.code)
                .map(|(range, style)| {
                    let code = code_within(range, style, pad);
                    (code, self.config.terminal.family.clone().into())
                });
            let text = styled_text(fragment.as_ref(), text, highlights, &self.theme)
                .with_font_family_overrides(fonts);
            let layout = text.layout().clone();
            if self.config.chat.layout == crate::config::ChatLayoutMode::IA {
                context.tail = Some(layout.clone());
            }
            let targets: Vec<_> = spans
                .iter()
                .filter_map(|(range, style)| {
                    style.link.as_ref().map(|url| (range.clone(), url.clone()))
                })
                .collect();
            // A flex row gives bare text its intrinsic width; a block gives
            // shaping the actual column width so long paragraphs wrap.
            let coded: Vec<_> = spans
                .iter()
                .filter(|(_, style)| page && style.code)
                .map(|(range, _)| range.clone())
                .collect();
            let buttons: Vec<_> = spans
                .iter()
                .filter(|(_, style)| style.screen.is_some())
                .map(|(range, _)| range.clone())
                .collect();
            let view = div()
                .debug_selector(|| "chat-prose".into())
                .w_full()
                .min_w_0()
                .when(!coded.is_empty(), |view| {
                    let fill = page_chip(&self.theme);
                    view.relative()
                        .child(chips(layout.clone(), coded, context.size, fill, 0.))
                })
                .when(!buttons.is_empty(), |view| {
                    view.relative().child(chips(
                        layout.clone(),
                        buttons,
                        context.size,
                        button_fill,
                        context.size * 0.14,
                    ))
                });
            let content = if targets.is_empty() {
                text.into_any_element()
            } else {
                let ranges = targets.iter().map(|(range, _)| range.clone()).collect();
                let links = context.links.clone();
                let guard = fragment.clone();
                InteractiveText::new("rich-prose", text)
                    .on_click(ranges, move |index, window, cx| {
                        if guard.as_ref().is_none_or(Fragment::allows_link)
                            && let Some((_, url)) = targets.get(index)
                        {
                            links.open(url, window, cx);
                        }
                    })
                    .into_any_element()
            };
            // The selection canvas precedes glyphs so aligned background
            // marks paint behind the text and retain normal text contrast.
            return selectable(fragment.as_ref(), view, layout, context.cx).child(content);
        }
        let mut runs = Runs::default();
        let mut offset = 0;
        let mut words = 0usize;
        for part in content.iter() {
            match part {
                Inline::Text(text, style) => {
                    for word in text.split_inclusive(char::is_whitespace) {
                        let index = words;
                        words += 1;
                        let mut item = div()
                            .flex_none()
                            .max_w_full()
                            .when(style.code, |item| {
                                item.text_font(&self.config.terminal)
                                    .bg(if page {
                                        page_chip(&self.theme)
                                    } else {
                                        rgb(self.theme.active)
                                    })
                                    .rounded(px(2.))
                            })
                            .when(style.screen.is_some(), |item| {
                                item.bg(button_fill).rounded(px(4.))
                            })
                            .when_some(style.size, |item, size| {
                                item.text_size(px(context.size * size.scale()))
                                    .line_height(relative(size.line_height()))
                            });
                        let selected = fragment
                            .as_ref()
                            .map(|fragment| fragment.range(offset..offset + word.len()));
                        offset += word.len();
                        let marks = [(
                            0..word.len(),
                            context.links.mode.highlight(self.rich_style(
                                style,
                                context.accents,
                                page,
                            )),
                        )];
                        let styled =
                            styled_text(selected.as_ref(), word.to_owned(), marks, &self.theme);
                        item = selectable(
                            selected.as_ref(),
                            item,
                            styled.layout().clone(),
                            context.cx,
                        );
                        item = if let Some(url) = &style.link {
                            let url = url.clone();
                            let links = context.links.clone();
                            let guard = selected.clone();
                            item.child(InteractiveText::new(("rich-link", index), styled).on_click(
                                std::iter::once(0..word.len()).collect(),
                                move |_, window, cx| {
                                    if guard.as_ref().is_none_or(Fragment::allows_link) {
                                        links.open(&url, window, cx);
                                    }
                                },
                            ))
                        } else {
                            item.child(styled)
                        };
                        let spaced = word.ends_with(char::is_whitespace);
                        runs.push(Piece::Word { spaced }, item.into_any_element());
                    }
                }
                Inline::Math {
                    id, source, scale, ..
                } => {
                    // The scale already holds the heading's and the span's.
                    let voice = Voice {
                        size: context.message * scale.factor(),
                        ..context.voice
                    };
                    let formula = self.rich_math(
                        *id,
                        source,
                        context.visuals,
                        Some(*scale),
                        voice,
                        context.cx,
                    );
                    let formula = match &fragment {
                        Some(fragment) => fragment.range(offset..offset + source.len()).atomic(
                            formula,
                            &self.theme,
                            context.cx,
                        ),
                        None => formula,
                    };
                    offset += source.len();
                    runs.push(Piece::Math, formula.into_any_element());
                }
                Inline::Break => {
                    offset += 1;
                    runs.push(Piece::Break, div().w_full().h(px(0.)).into_any_element());
                }
            }
        }
        div()
            .flex()
            .flex_wrap()
            .items_baseline()
            .min_w_0()
            .gap_y(px(2.))
            .children(runs.finish())
    }

    /// A formula shown at `size`, the text it sits in, so a quieter message
    /// keeps its formulas in proportion. An inline formula is drawn at its
    /// scale of the chat's text, a display formula at the chat's text size.
    /// Its source, shown until the drawing is ready or when it fails, matches.
    fn rich_math(
        &self,
        id: VisualId,
        source: &str,
        visuals: &Visuals,
        inline: Option<Scale>,
        Voice { size, page, .. }: Voice,
        cx: &App,
    ) -> Div {
        let layout = layout_for(self.config.chat.layout);
        // Math textures use the theme's ink. Keep that surface behind them
        // when a layout supplies a different message fill, without re-rasterizing.
        let backdrop = (!page)
            .then(|| layout.backdrop(&self.chat_look()))
            .flatten();
        let ground =
            |view: Div| view.when_some(backdrop, |view, fill| view.bg(rgb(fill)).rounded(px(2.)));
        let shown = visuals.shown(id);
        let Shown::Ready(drawn) = shown else {
            let source =
                crate::notifications::safe_text(source, super::super::rich::MAX_MATH_BYTES);
            let fallback = div()
                .max_w_full()
                .text_font(&self.config.terminal)
                .text_size(px(size))
                .text_color(rgb(self.theme.subtext()))
                .child(if inline.is_some() {
                    format!("${source}$")
                } else {
                    format!("$${source}$$")
                });
            return ground(if inline.is_none() && matches!(shown, Shown::Failed(_)) {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px((self.chat_text_size() - 2.).max(10.)))
                            .text_color(rgb(self.theme.subtext()))
                            .child(fl!("chat-math-unavailable")),
                    )
                    .child(fallback)
            } else {
                fallback
            });
        };
        // The texture is drawn for the chat's text size at its scale.
        let drawn_at = self.chat_text_size() * inline.unwrap_or(Scale::ONE).factor();
        let scale = size / drawn_at;
        let (width, height) = (drawn.width * scale, drawn.height * scale);
        ground(if inline.is_some() {
            // The prose font's own metrics place its baseline in the line.
            let font = if !page && layout.mono_prose() {
                &self.config.terminal
            } else {
                &self.config.ui
            };
            let line = size * LINE_HEIGHT;
            let text = cx.text_system();
            let id = text.resolve_font(&font.font());
            let prose = text_baseline(
                line,
                f32::from(text.ascent(id, px(size))),
                f32::from(text.descent(id, px(size))),
            );
            let baseline = drawn.baseline.unwrap_or(drawn.height) * scale;
            // Room for the 1px border `Fragment::atomic` draws around a
            // selectable formula, so the picture still starts at its padding.
            let border = 1.;
            let rise = rise(line, prose, baseline, height, border);
            div()
                .debug_selector(|| "chat-math-inline".into())
                .flex_none()
                .relative()
                // As in KaTeX's HTML, the formula advances by its own width
                // and its padding overlaps the neighboring spaces.
                .mx(px(-super::super::rich::MATH_PADDING * scale - border))
                .max_w_full()
                .w(px(width + 2. * border))
                .h(px(rise.height))
                .mb(px(rise.margin_bottom))
                // Like KaTeX's HTML, no fit to the column: a percentage
                // width on this absolute picture shrank short formulas.
                .child(
                    img(drawn.texture.clone())
                        .absolute()
                        .top(px(rise.top))
                        .left(px(0.))
                        .w(px(width))
                        .h(px(height)),
                )
        } else {
            div()
                .debug_selector(|| "chat-math-display".into())
                .min_w_0()
                .max_w_full()
                .py(px(8.))
                .child(
                    img(drawn.texture.clone())
                        .w(px(width))
                        .h(px(height))
                        .max_w_full()
                        .object_fit(ObjectFit::Contain),
                )
        })
    }

    fn rich_table(
        &self,
        align: &[Alignment],
        rows: &[Vec<Vec<Inline>>],
        block: usize,
        context: &mut RichContext<'_, '_, '_>,
    ) -> Stateful<Div> {
        let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
        let widths: Vec<_> = (0..columns)
            .map(|column| {
                let length = rows
                    .iter()
                    .filter_map(|row| row.get(column))
                    .map(|cell| {
                        cell.iter()
                            .map(|inline| match inline {
                                Inline::Text(text, _) => text.chars().count(),
                                Inline::Math { source, .. } => source.chars().count(),
                                Inline::Break => 0,
                            })
                            .sum::<usize>()
                    })
                    .max()
                    .unwrap_or(0);
                (length as f32 * self.chat_text_size() * 0.5 + 24.).clamp(100., 260.)
            })
            .collect();
        let width: f32 = widths.iter().sum();
        div()
            .id("table-scroll")
            .debug_selector(|| "chat-rich-table".into())
            .min_w_0()
            .map(scroll_sideways)
            .rounded(px(5.))
            .border_1()
            .border_color(rgb(self.theme.active))
            .bg(rgb(self.theme.background))
            .text_color(rgb(self.theme.foreground))
            .children(rows.iter().enumerate().map(|(row_index, row)| {
                div()
                    .flex()
                    .w_full()
                    .min_w(px(width))
                    .when(row_index == 0, |row| {
                        row.bg(rgb(self.theme.surface))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(row_index > 0, |row| {
                        row.border_t_1().border_color(rgb(self.theme.active))
                    })
                    .children(row.iter().enumerate().map(|(column, content)| {
                        let selection = context
                            .selection
                            .fragment(Cell {
                                block,
                                row: row_index,
                                column,
                            })
                            .map(|fragment| match align.get(column) {
                                Some(Alignment::Center | Alignment::Right) => fragment.aligned(),
                                _ => fragment,
                            });
                        div()
                            .id(("cell", row_index * columns + column))
                            .debug_selector(move || format!("chat-table-cell-{row_index}-{column}"))
                            .flex_grow(1.)
                            .flex_shrink_0()
                            .flex_basis(px(widths[column]))
                            .min_w(px(widths[column]))
                            .px(px(10.))
                            .py(px(7.))
                            .when(column > 0, |cell| {
                                cell.border_l_1().border_color(rgb(self.theme.active))
                            })
                            .child(
                                self.rich_inline(content, selection, context)
                                    .when(align.get(column) == Some(&Alignment::Center), |cell| {
                                        cell.justify_center().text_align(TextAlign::Center)
                                    })
                                    .when(align.get(column) == Some(&Alignment::Right), |cell| {
                                        cell.justify_end().text_align(TextAlign::Right)
                                    }),
                            )
                    }))
            }))
    }

    fn rich_style(&self, style: &Style, accents: Option<Accents>, page: bool) -> HighlightStyle {
        let chip = if page {
            page_chip(&self.theme)
        } else {
            rgb(self.theme.active)
        };
        HighlightStyle {
            font_weight: if style.size.is_some_and(Size::heavy) {
                Some(FontWeight::BOLD)
            } else {
                (style.bold || style.screen.is_some()).then_some(FontWeight::SEMIBOLD)
            },
            font_style: style.italic.then_some(FontStyle::Italic),
            color: if style.code && page {
                accents
                    .filter(|_| style.link.is_some())
                    .map(|accents| accents.link)
            } else if style.code {
                Some(code_ink(&self.theme))
            } else if style.link.is_some() {
                accents.map(|accents| accents.link)
            } else if style.bold || style.italic {
                accents.map(|accents| accents.emphasis)
            } else {
                None
            }
            .map(|color| rgb(color).into()),
            underline: style
                .link
                .as_ref()
                .filter(|_| style.screen.is_none())
                .map(|_| UnderlineStyle {
                    thickness: px(1.),
                    ..Default::default()
                }),
            strikethrough: style.strike.then_some(StrikethroughStyle {
                thickness: px(1.),
                ..Default::default()
            }),
            background_color: style.code.then(|| chip.into()),
            ..Default::default()
        }
    }
}

fn heading(kind: Kind) -> Option<HeadingLevel> {
    match kind {
        Kind::Heading(level) => Some(level),
        _ => None,
    }
}

/// Byte ranges are shared by style, font and link handling, including Unicode.
/// Mixed formulas use the inline-atom layout; normal text stays one element.
struct Prose<'a> {
    text: String,
    spans: Vec<(Range<usize>, &'a Style)>,
}

/// The words of a span at `range`, without the `pad` a code span has.
fn code_within(range: &Range<usize>, style: &Style, pad: &str) -> Range<usize> {
    let pad = if style.code { pad.len() } else { 0 };
    range.start + pad..range.end - pad
}

/// `pad` goes at each end of a code span, within its range.
fn prose_spans<'a>(content: &'a [Inline], pad: &str) -> Option<Prose<'a>> {
    // One shaped run has one text size, so sized spans lay out by word too.
    if content.iter().any(|part| {
        matches!(
            part,
            Inline::Math { .. } | Inline::Text(_, Style { size: Some(_), .. })
        )
    }) {
        return None;
    }
    let mut text = String::new();
    let mut spans = Vec::new();
    for part in content {
        match part {
            Inline::Text(value, style) => {
                let start = text.len();
                let pad = if style.code && !value.is_empty() {
                    pad
                } else {
                    ""
                };
                text.extend([pad, value, pad]);
                if start != text.len() {
                    spans.push((start..text.len(), style));
                }
            }
            Inline::Break => text.push('\n'),
            Inline::Math { .. } => return None,
        }
    }
    Some(Prose { text, spans })
}

#[cfg(test)]
mod tests;
