//! A component's Mermaid or Graphviz DOT diagram as an SVG, drawn by the same
//! Moonframe crate as the desktop chat and the phones (`sheprd-fleet-ffi`'s
//! `diagram`), so a shared page shows the diagram rather than its code.
//!
//! There is no text shaper here, so labels are measured with Moonframe's
//! average-width guess. The caps are the desktop's.
use moonframe_diagram::{
    Diagram, Measure, Options,
    export::{Colors, svg},
    layout::{self, Approx},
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

/// One diagram as an SVG document for each of the page's palettes, so
/// switching theme needs no second drawing.
#[derive(Debug, Serialize)]
pub struct Drawn {
    pub light: String,
    pub dark: String,
}

/// `source` in `language`, or nothing when it does not parse, has nothing to
/// draw, or is past the caps: the page shows its code.
pub fn draw(language: &str, source: &str) -> Option<Drawn> {
    if source.len() > MAX_SOURCE {
        return None;
    }
    let diagram = parse::fenced(language, source)?.ok().filter(within_caps)?;
    let laid = layout::layout(&diagram, &Approx, &Options::default(), None);
    // Edge labels sit on the background, so it is the page's own
    // (`--bg-canvas` in the viewer's `input.css`).
    let paint = |mut colors: Colors, background: &str| {
        colors.background = background.into();
        let mut measure = |text: &str, size: f32| Approx.width(text, size);
        svg(&diagram, &laid, &colors, "", &[], &mut measure)
    };
    Some(Drawn {
        light: paint(Colors::light(), "#ffffff"),
        dark: paint(Colors::dark(), "#101419"),
    })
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
