//! What Moonframe's SVG export asks of whoever draws, answered without its
//! GPUI view: a node's colors, and how wide a label is.

use moonframe_diagram::{
    Diagram, Measure,
    export::{self, Colors, Line, NodeColors, Paint, Pen},
    layout::{Approx, Layout},
    model::{NodeKind, Tone, is_hex_color},
};

/// How much of a node's tone its card is tinted with, as on the desktop.
const TINT: f32 = 0.14;
/// How far under a line's middle its baseline sits, in font sizes.
const RISE: f32 = 0.35;

/// `diagram` laid out as `layout`, as an SVG in `colors`. A `dark` palette
/// draws dark notes.
pub fn svg(diagram: &Diagram, layout: &Layout, colors: &Colors, dark: bool) -> String {
    let node = |kind, tone, fill: Option<&str>| node_colors(kind, tone, fill, colors, dark);
    let drawn = export::svg(
        diagram,
        layout,
        colors,
        &[],
        &mut Pen {
            font: "",
            node: &node,
            measure: &mut |text, size, _| Line {
                width: Approx.width(text, size),
                rise: size * RISE,
            },
        },
    );
    without_text_lengths(&drawn)
}

/// `drawn` without the widths its labels are stretched to: here they are
/// guesses, and would space the letters apart or squeeze them together. A
/// label cannot hold the attribute, as its quotes are escaped.
fn without_text_lengths(drawn: &str) -> String {
    let mut parts = drawn.split(" textLength=\"");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        out.push_str(part.split_once('"').map_or(part, |(_, rest)| rest));
    }
    out
}

fn node_colors(
    kind: NodeKind,
    tone: Option<Tone>,
    fill: Option<&str>,
    colors: &Colors,
    dark: bool,
) -> NodeColors {
    let paint = |fill: &str, outline: &str, text: &str| NodeColors {
        fill: Paint::solid(fill),
        outline: Paint::solid(outline),
        text: Paint::solid(text),
    };
    if let Some(fill) = fill.filter(|fill| is_hex_color(fill)) {
        // Dark text on a light fill, light on a dark one, in either palette.
        let text = if lightness(fill) > 0.6 {
            "#1f1f1f"
        } else {
            "#f5f5f5"
        };
        return paint(fill, &colors.outline, text);
    }
    match (kind, tone) {
        (NodeKind::Text, _) => paint("none", "none", &colors.text),
        (NodeKind::Note, None) if dark => paint("#6b5a17", "#6b5a17", "#fef3c7"),
        (NodeKind::Note, None) => paint("#fde68a", "#fde68a", "#422006"),
        (_, Some(tone)) => {
            let tone = match tone {
                Tone::Accent => &colors.accent,
                Tone::Success => &colors.success,
                Tone::Warning => &colors.warning,
                Tone::Danger => &colors.danger,
                Tone::Muted => &colors.quiet,
            };
            // Opaque, so a group under the node does not show through.
            paint(&mix(&colors.card, tone, TINT), tone, &colors.text)
        }
        (_, None) => paint(&colors.card, &colors.outline, &colors.text),
    }
}

/// A `#rgb` or `#rrggbb` color's red, green and blue, 0 to 1.
fn rgb(hex: &str) -> Option<[f32; 3]> {
    if !is_hex_color(hex) {
        return None;
    }
    let digits = hex.strip_prefix('#')?;
    let value = u32::from_str_radix(digits, 16).ok()?;
    let channels = if digits.len() == 3 {
        [value >> 8, value >> 4, value].map(|v| (v & 0xf) * 17)
    } else {
        [value >> 16, value >> 8, value].map(|v| v & 0xff)
    };
    Some(channels.map(|v| v as f32 / 255.0))
}

/// The HSL lightness of a hex color, 0 to 1.
fn lightness(hex: &str) -> f32 {
    let [r, g, b] = rgb(hex).unwrap_or_default();
    (r.max(g).max(b) + r.min(g).min(b)) / 2.0
}

/// `base` with `by` of `over` laid on it; `base` alone when either is not a
/// hex color.
fn mix(base: &str, over: &str, by: f32) -> String {
    let (Some(a), Some(b)) = (rgb(base), rgb(over)) else {
        return base.to_owned();
    };
    let byte = |a: f32, b: f32| ((a + (b - a) * by).clamp(0.0, 1.0) * 255.0).round() as u8;
    let ([ar, ag, ab], [br, bg, bb]) = (a, b);
    format!(
        "#{:02x}{:02x}{:02x}",
        byte(ar, br),
        byte(ag, bg),
        byte(ab, bb)
    )
}
