//! The colors Moonframe's SVG export asks for, which its GPUI view would
//! take from the theme.

use moonframe_diagram::{
    export::{Colors, NodeColors, Paint},
    model::{NodeKind, Tone, is_hex_color},
};

/// How much of a node's tone its card is tinted with, as on the desktop.
const TINT: f32 = 0.14;
/// The lightness past which a node's own fill gets dark text.
const LIGHT_FILL: f32 = 0.6;

/// The two looks a diagram is drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Palette {
    Light,
    Dark,
}

impl Palette {
    /// `Dark` when `dark`, as a client's theme says it.
    pub const fn of(dark: bool) -> Self {
        if dark { Self::Dark } else { Self::Light }
    }

    pub(super) fn colors(self, background: &str) -> Colors {
        let colors = match self {
            Self::Light => Colors::light(),
            Self::Dark => Colors::dark(),
        };
        Colors {
            background: background.to_owned(),
            ..colors
        }
    }

    /// A note's paper. Its outline is a tenth darker, as on the desktop, so
    /// the folded corner shows.
    fn note(self) -> NodeColors {
        match self {
            Self::Light => solid("#fde68a", "#fcdb58", "#422006"),
            Self::Dark => solid("#6b5a17", "#41370e", "#fef3c7"),
        }
    }

    /// A node's colors among this palette's `colors`; its own `fill` wins.
    pub(super) fn node(
        self,
        colors: &Colors,
        kind: NodeKind,
        tone: Option<Tone>,
        fill: Option<&str>,
    ) -> NodeColors {
        if let Some((fill, rgb)) = fill.and_then(|fill| Some((fill, Rgb::parse(fill)?))) {
            return solid(fill, &colors.outline, rgb.ink());
        }
        match (kind, tone) {
            (NodeKind::Text, _) => solid("none", "none", &colors.text),
            (NodeKind::Note, None) => self.note(),
            (_, Some(tone)) => {
                let tone = toned(colors, tone);
                // Opaque, so a group under the node does not show through.
                solid(&tinted(&colors.card, tone), tone, &colors.text)
            }
            (_, None) => solid(&colors.card, &colors.outline, &colors.text),
        }
    }
}

fn solid(fill: &str, outline: &str, text: &str) -> NodeColors {
    NodeColors {
        fill: Paint::solid(fill),
        outline: Paint::solid(outline),
        text: Paint::solid(text),
    }
}

fn toned(colors: &Colors, tone: Tone) -> &str {
    match tone {
        Tone::Accent => &colors.accent,
        Tone::Success => &colors.success,
        Tone::Warning => &colors.warning,
        Tone::Danger => &colors.danger,
        Tone::Muted => &colors.quiet,
    }
}

/// `card` with a little of `tone` laid on it; `card` alone when either is not
/// a hex color.
fn tinted(card: &str, tone: &str) -> String {
    match (Rgb::parse(card), Rgb::parse(tone)) {
        (Some(card), Some(tone)) => card.mixed(tone, TINT).hex(),
        _ => card.to_owned(),
    }
}

/// A color's red, green and blue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rgb([u8; 3]);

impl Rgb {
    /// A `#rgb` or `#rrggbb` color.
    fn parse(hex: &str) -> Option<Self> {
        if !is_hex_color(hex) {
            return None;
        }
        let digits = hex.strip_prefix('#')?;
        let value = u32::from_str_radix(digits, 16).ok()?;
        let [_, r, g, b] = match digits.len() {
            // Each digit stands for itself twice.
            3 => {
                (((value & 0xf00) << 8 | (value & 0x0f0) << 4 | value & 0x00f) * 0x11).to_be_bytes()
            }
            _ => value.to_be_bytes(),
        };
        Some(Self([r, g, b]))
    }

    fn hex(self) -> String {
        let Self([r, g, b]) = self;
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    /// With `by`, 0 to 1, of `over` laid on it.
    fn mixed(self, over: Self, by: f32) -> Self {
        let channel = |i: usize| {
            let (base, over) = (f32::from(self.0[i]), f32::from(over.0[i]));
            (base + (over - base) * by).round() as u8
        };
        Self(std::array::from_fn(channel))
    }

    /// Text that reads on it in either palette: dark on a light fill, light
    /// on a dark one, by its HSL lightness.
    fn ink(self) -> &'static str {
        let Self([r, g, b]) = self;
        let ends = u16::from(r.max(g).max(b)) + u16::from(r.min(g).min(b));
        if f32::from(ends) / 510.0 > LIGHT_FILL {
            "#1f1f1f"
        } else {
            "#f5f5f5"
        }
    }
}

#[cfg(test)]
mod tests;
