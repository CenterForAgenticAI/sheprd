#![allow(clippy::unwrap_used)]

use super::*;

fn node(palette: Palette, tone: Option<Tone>, fill: Option<&str>) -> [String; 3] {
    let colors = palette.colors("none");
    let NodeColors {
        fill,
        outline,
        text,
    } = palette.node(&colors, NodeKind::Box, tone, fill);
    [fill, outline, text].map(|paint| paint.color)
}

#[test]
fn hex_colors_read_short_and_long_and_nothing_else() {
    assert_eq!(Rgb::parse("#1af"), Rgb::parse("#11aaff"));
    assert_eq!(Rgb::parse("#11aaff"), Some(Rgb([0x11, 0xaa, 0xff])));
    assert_eq!(Rgb([0x01, 0x0a, 0xff]).hex(), "#010aff");
    for not_hex in ["", "#", "red", "11aaff", "#12", "#12345", "#gggggg", "#é1"] {
        assert_eq!(Rgb::parse(not_hex), None, "{not_hex}");
    }
}

#[test]
fn a_tone_tints_the_card_and_colors_the_outline() {
    assert_eq!(
        node(Palette::Light, Some(Tone::Danger), None),
        ["#fae1e1", "#dc2626", "#18181b"]
    );
    assert_eq!(
        node(Palette::Dark, Some(Tone::Danger), None),
        ["#3b282a", "#f87171", "#f4f4f5"]
    );
    let outlines = [
        Tone::Accent,
        Tone::Success,
        Tone::Warning,
        Tone::Danger,
        Tone::Muted,
    ]
    .map(|tone| node(Palette::Light, Some(tone), None)[1].clone());
    assert_eq!(
        outlines,
        ["#4f46e5", "#16a34a", "#d97706", "#dc2626", "#71717a"]
    );
}

#[test]
fn text_reads_on_a_nodes_own_fill_whatever_the_palette_and_tone() {
    for palette in [Palette::Light, Palette::Dark] {
        for (fill, ink) in [
            ("#fff", "#1f1f1f"),
            ("#fde68a", "#1f1f1f"),
            ("#000", "#f5f5f5"),
            ("#2e7d4f", "#f5f5f5"),
        ] {
            let [drawn, _, text] = node(palette, Some(Tone::Danger), Some(fill));
            assert_eq!((drawn.as_str(), text.as_str()), (fill, ink));
        }
    }
    // One that is no hex color is left to the palette.
    assert_eq!(
        node(Palette::Light, None, Some("url(#x)")),
        node(Palette::Light, None, None)
    );
}

#[test]
fn a_notes_outline_stands_off_its_paper_so_the_fold_shows() {
    for palette in [Palette::Light, Palette::Dark] {
        let note = palette.node(&palette.colors("none"), NodeKind::Note, None, None);
        assert_ne!(note.fill, note.outline, "{palette:?}");
    }
}
