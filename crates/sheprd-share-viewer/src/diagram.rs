//! A Mermaid or Graphviz DOT diagram as an SVG, drawn by the same Moonframe
//! crate as the desktop chat, so a shared page and the phones
//! (`sheprd-fleet-ffi`'s `diagram`) show the diagram rather than its code.
//!
//! There is no text shaper here, so labels are measured with Moonframe's
//! average-width guess. The caps are the desktop's.
mod palette;

pub use palette::Palette;

use moonframe_diagram::{
    Diagram, Measure, Options,
    export::{self, Line, Pen},
    layout::{self, Approx, Layout},
    parse,
};
use serde::Serialize;

/// Bytes of a diagram's source drawn, as on the desktop.
pub const MAX_SOURCE: usize = 16 * 1024;
/// Nodes and groups of a diagram drawn, as on the desktop.
const MAX_NODES: usize = 300;
/// Edges, messages, and notes of a diagram drawn, as on the desktop.
const MAX_LINES: usize = 600;
/// Items its layout may place, as on the desktop.
const MAX_COST: usize = 3_000;
/// How far under a line's middle its baseline sits, in font sizes.
const RISE: f32 = 0.35;

/// One diagram as an SVG document for each of the page's palettes, so
/// switching theme needs no second drawing.
#[derive(Debug, Serialize)]
pub struct Drawn {
    pub light: String,
    pub dark: String,
}

/// `source` in `language`, or nothing when [`Drawing::read`] refuses it: the
/// page shows its code.
pub fn draw(language: &str, source: &str) -> Option<Drawn> {
    let drawing = Drawing::read(language, source)?;
    // Edge labels sit on the background, so it is the page's own
    // (`--bg-canvas` in the viewer's `input.css`).
    Some(Drawn {
        light: drawing.svg(Palette::Light, "#ffffff"),
        dark: drawing.svg(Palette::Dark, "#101419"),
    })
}

/// A diagram within the caps, laid out and ready to draw in any palette.
#[derive(Debug)]
pub struct Drawing {
    diagram: Diagram,
    layout: Layout,
}

impl Drawing {
    /// `source` in `language`, or nothing when it is no diagram the parser
    /// reads, does not parse, has nothing to draw, or is past the caps.
    pub fn read(language: &str, source: &str) -> Option<Self> {
        if source.len() > MAX_SOURCE {
            return None;
        }
        let diagram = parse::fenced(language, source)?.ok().filter(within_caps)?;
        let layout = layout::layout(&diagram, &Approx, &Options::default(), None);
        Some(Self { diagram, layout })
    }

    /// As an SVG document on `background`, any SVG color.
    pub fn svg(&self, palette: Palette, background: &str) -> String {
        let colors = palette.colors(background);
        let node = |kind, tone, fill: Option<&str>| palette.node(&colors, kind, tone, fill);
        let drawn = export::svg(
            &self.diagram,
            &self.layout,
            &colors,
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
}

/// `drawn` without the widths its labels are stretched to: here they are
/// guesses, and would space the letters apart or squeeze them together. A
/// label cannot hold the attribute, as its quotes are escaped.
fn without_text_lengths(drawn: &str) -> String {
    let mut parts = drawn.split(" textLength=\"");
    let head = parts.next().unwrap_or_default();
    std::iter::once(head)
        .chain(parts.map(|part| part.split_once('"').map_or(part, |(_, rest)| rest)))
        .collect()
}

fn within_caps(diagram: &Diagram) -> bool {
    let nodes = diagram.nodes.len() + diagram.groups.len();
    let lines = diagram.edges.len() + diagram.messages.len() + diagram.notes.len();
    nodes + lines > 0
        && nodes <= MAX_NODES
        && lines <= MAX_LINES
        && layout::cost(diagram, None) <= MAX_COST
}

#[cfg(test)]
mod tests;
