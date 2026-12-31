#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use core::prelude::v1::test;
use std::slice::from_ref;

struct AlignedText {
    align: TextAlign,
    text: SharedString,
    layout: Option<TextLayout>,
}

const WRAPPED: &str = "naïve α café 中文 wrapped words final";

impl Render for AlignedText {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let text = StyledText::new(self.text.clone());
        self.layout = Some(text.layout().clone());
        div()
            .w(px(110.))
            .text_size(px(16.))
            .line_height(px(24.))
            .text_align(self.align)
            .child(text)
    }
}

#[gpui::test]
fn aligned_backgrounds_cover_the_actual_wrapped_unicode_rows(cx: &mut TestAppContext) {
    for align in [TextAlign::Center, TextAlign::Right] {
        let (view, cx) = cx.add_window_view(|_, _| AlignedText {
            align,
            text: WRAPPED.into(),
            layout: None,
        });
        cx.update(|window, cx| {
            crate::sidebar::layout_tests::full_draw(window, cx).clear(cx);
        });
        view.read_with(cx, |view, _| {
            let layout = view.layout.as_ref().expect("painted text");
            let all = background_rects(layout, align, from_ref(&(0..WRAPPED.len())), None);
            assert!(all.len() > 1, "the text must wrap in this test");
            for (_, rect) in &all {
                assert!(rect.size.width > px(0.));
                assert!(rect.size.width <= layout.bounds().size.width);
                let (actual, expected) = match align {
                    TextAlign::Center => (rect.center().x, layout.bounds().center().x),
                    _ => (rect.right(), layout.bounds().right()),
                };
                assert!((f32::from(actual - expected)).abs() < 0.01);
            }
            let partial = background_rects(layout, align, from_ref(&(0..WRAPPED.len() - 2)), None);
            assert_eq!(partial.len(), all.len());
            assert!(partial.last().unwrap().1.size.width < all.last().unwrap().1.size.width);
        });
    }
}

#[gpui::test]
fn chips_leave_out_the_spaces_a_row_wraps_at(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, _| AlignedText {
        align: TextAlign::Left,
        text: WRAPPED.into(),
        layout: None,
    });
    cx.update(|window, cx| {
        crate::sidebar::layout_tests::full_draw(window, cx).clear(cx);
    });
    view.read_with(cx, |view, _| {
        let layout = view.layout.as_ref().expect("painted text");
        let range = 0..WRAPPED.len();
        let range = from_ref(&range);
        let whole = background_rects(layout, TextAlign::Left, range, None);
        let chips = background_rects(layout, TextAlign::Left, range, Some(WRAPPED));
        assert!(whole.len() > 1, "the text must wrap in this test");
        assert_eq!(chips.len(), whole.len());
        assert!(chips[0].1.size.width < whole[0].1.size.width);
        // The last row ends at a word.
        assert_eq!(chips.last(), whole.last());
        // A space alone is no chip.
        let space = WRAPPED.find(' ').unwrap();
        let space = space..space + 1;
        let space = from_ref(&space);
        assert!(background_rects(layout, TextAlign::Left, space, Some(WRAPPED)).is_empty());
    });
}

/// Thousands of code spans in one paragraph, as an author can write, take
/// one walk, which gives each the place it has when asked for alone.
#[gpui::test]
fn many_backgrounds_are_placed_as_each_alone(cx: &mut TestAppContext) {
    for align in [TextAlign::Left, TextAlign::Center, TextAlign::Right] {
        let (view, cx) = cx.add_window_view(|_, _| AlignedText {
            align,
            text: WRAPPED.into(),
            layout: None,
        });
        cx.update(|window, cx| {
            crate::sidebar::layout_tests::full_draw(window, cx).clear(cx);
        });
        view.read_with(cx, |view, _| {
            let layout = view.layout.as_ref().expect("painted text");
            let words: Vec<_> = WRAPPED
                .split_inclusive(' ')
                .scan(0, |at, word| {
                    let from = *at;
                    *at += word.len();
                    Some(from..*at)
                })
                .collect();
            // Pairs of words too, some of which wrap over two rows.
            let pairs: Vec<_> = words
                .chunks(2)
                .map(|pair| pair[0].start..pair[pair.len() - 1].end)
                .collect();
            for ranges in [words, pairs] {
                for text in [None, Some(WRAPPED)] {
                    let together = background_rects(layout, align, &ranges, text);
                    let alone: Vec<_> = ranges
                        .iter()
                        .enumerate()
                        .flat_map(|(place, range)| {
                            background_rects(layout, align, from_ref(range), text)
                                .into_iter()
                                .map(move |(_, rect)| (place, rect))
                        })
                        .collect();
                    assert_eq!(together, alone, "{align:?}");
                }
            }
        });
    }
}

/// The marks of `range` read the plain way, walking the text for each.
fn walked(layout: &TextLayout, range: &Range<usize>) -> Vec<Bounds<Pixels>> {
    let (bounds, height) = (layout.bounds(), layout.line_height());
    let mut marks = Vec::new();
    let (mut line_start, mut y) = (0, bounds.top());
    for line in layout.line_layouts() {
        let shaped = &line.unwrapped_layout;
        let mut start = 0;
        for end in line
            .wrap_boundaries
            .iter()
            .map(|at| shaped.runs[at.run_ix].glyphs[at.glyph_ix].index)
            .chain([line.len()])
        {
            let from = range.start.saturating_sub(line_start).max(start);
            let to = range.end.saturating_sub(line_start).min(end);
            if from < to {
                let x = |index| shaped.x_for_index(index);
                marks.push(Bounds::new(
                    point(bounds.left() + x(from) - x(start), y),
                    size(x(to) - x(from), height),
                ));
            }
            start = end;
            y += height;
        }
        line_start += line.len() + 1;
    }
    marks
}

/// A stranger's text can hold as many marks as the parser lets through.
#[gpui::test]
fn thousands_of_marks_lie_where_their_text_does(cx: &mut TestAppContext) {
    const MARKS: usize = 8_190;
    let mut text = String::new();
    let mut ranges = Vec::new();
    for index in 0..MARKS {
        let start = text.len();
        text.push_str(if index % 3 == 0 { "é中" } else { "code" });
        ranges.push(start..text.len());
        text.push(if index % 100 == 99 { '\n' } else { '.' });
    }
    let (view, cx) = cx.add_window_view(|_, _| AlignedText {
        align: TextAlign::Left,
        text: text.clone().into(),
        layout: None,
    });
    cx.update(|window, cx| {
        crate::sidebar::layout_tests::full_draw(window, cx).clear(cx);
    });
    view.read_with(cx, |view, _| {
        let layout = view.layout.as_ref().expect("painted text");
        let found = background_rects(layout, TextAlign::Left, &ranges, None);
        let expected: Vec<_> = ranges
            .iter()
            .enumerate()
            .step_by(97)
            .flat_map(|(place, range)| {
                walked(layout, range)
                    .into_iter()
                    .map(move |rect| (place, rect))
            })
            .collect();
        let sampled: Vec<_> = found
            .iter()
            .filter(|(place, _)| place % 97 == 0)
            .cloned()
            .collect();
        assert_eq!(sampled, expected);
        // None is lost on the way.
        let mut places: Vec<_> = found.iter().map(|(place, _)| *place).collect();
        places.dedup();
        assert!(places.into_iter().eq(0..MARKS));
    });
}

#[test]
fn aligned_backgrounds_retain_inline_code_and_selection_colors() {
    let mut transcript = sheprd_chat_protocol::Transcript::new("test");
    transcript.entries.push(sheprd_chat_protocol::Entry {
        id: EntryId(1),
        kind: sheprd_chat_protocol::EntryKind::Agent {
            text: "code text".into(),
        },
    });
    let mut prepared = crate::chat::prepared::Prepared::default();
    prepared.update(&transcript, &[(EntryId(1), 1)]);
    let document = prepared.text();
    let key = document
        .key(EntryId(1), Region::Body(0), Cell::default())
        .unwrap();
    let mut selection = Selection::default();
    selection.press(document, Caret { key, offset: 5 }, 1, false);
    selection.drag(document, Caret { key, offset: 9 });
    let geometry = Geometry::default();
    let scope = Scope::new(
        "test",
        EntryId(1),
        Region::Body(0),
        document,
        &selection,
        &geometry,
    );
    let fragment = scope.fragment(Cell::default()).unwrap().aligned();
    let theme = Theme::default();
    let _text = fragment.styled(
        "code text",
        [(
            0..4,
            HighlightStyle {
                background_color: Some(rgb(theme.active).into()),
                ..Default::default()
            },
        )],
        &theme,
    );
    let backgrounds = fragment.backgrounds.as_ref().unwrap().borrow();
    assert_eq!(
        backgrounds
            .iter()
            .map(|mark| mark.range.clone())
            .collect::<Vec<_>>(),
        vec![0..4, 5..9]
    );
    assert_eq!(backgrounds[0].color, Hsla::from(rgb(theme.active)));
    assert_eq!(backgrounds[1].color, Hsla::from(rgb(theme.primary_wash())));
}

#[test]
fn selecting_even_one_byte_blocks_link_activation_until_the_next_plain_click() {
    let mut transcript = sheprd_chat_protocol::Transcript::new("test");
    transcript.entries.push(sheprd_chat_protocol::Entry {
        id: EntryId(1),
        kind: sheprd_chat_protocol::EntryKind::Agent {
            text: "[label](https://example.org)".into(),
        },
    });
    let mut prepared = crate::chat::prepared::Prepared::default();
    prepared.update(&transcript, &[(EntryId(1), 1)]);
    let geometry = Geometry::default();
    let selection = Selection::default();
    let scope = Scope::new(
        "test",
        EntryId(1),
        Region::Body(0),
        prepared.text(),
        &selection,
        &geometry,
    );
    let Some(fragment) = scope.fragment(Cell::default()) else {
        panic!("link text missing")
    };
    let caret = Caret {
        key: fragment.key,
        offset: 0,
    };
    let origin = point(px(10.), px(10.));
    geometry.press(caret, origin, 1, false);
    geometry.moved(origin + point(px(2.), px(0.)));
    assert!(
        fragment.allows_link(),
        "two pixels alone are below the drag threshold"
    );
    geometry.dragged(Caret { offset: 1, ..caret });
    geometry.release();
    assert!(
        !fragment.allows_link(),
        "a selected character must never open the link"
    );
    geometry.press(caret, origin, 2, false);
    assert!(!fragment.allows_link(), "word selection must not navigate");
    geometry.press(caret, origin, 3, false);
    assert!(
        !fragment.allows_link(),
        "paragraph selection must not navigate"
    );
    geometry.press(caret, origin, 1, true);
    assert!(
        !fragment.allows_link(),
        "extending selection must not navigate"
    );
    geometry.press(caret, origin, 1, false);
    assert!(
        fragment.allows_link(),
        "a fresh plain click still opens a link"
    );
    geometry.clear();
    assert!(
        !fragment.allows_link(),
        "replaced geometry cannot activate a stale link"
    );
}

#[test]
fn selection_splits_styles_without_losing_emphasis_or_link_decoration() {
    let theme = Theme::default();
    let bold = HighlightStyle {
        font_weight: Some(FontWeight::BOLD),
        ..Default::default()
    };
    let underline = HighlightStyle {
        underline: Some(UnderlineStyle::default()),
        ..Default::default()
    };
    let marks = highlights(
        "éabcdef",
        vec![(0..4, bold), (4..8, underline)],
        Some(2..6),
        &theme,
    );
    assert_eq!(
        marks
            .iter()
            .map(|(range, _)| range.clone())
            .collect::<Vec<_>>(),
        vec![0..2, 2..4, 4..6, 6..8]
    );
    assert_eq!(marks[1].1.font_weight, bold.font_weight);
    assert_eq!(marks[2].1.underline, underline.underline);
    assert!(marks[0].1.background_color.is_none());
    assert!(marks[1].1.background_color.is_some());
    assert!(marks[2].1.background_color.is_some());
    assert!(marks[3].1.background_color.is_none());
}
