//! A chat's Mermaid or Graphviz DOT fence as an SVG, drawn by the same
//! Moonframe crate as the desktop chat (`sheprd-gpui`'s `chat::diagram`),
//! so a phone shows the diagram the desktop shows rather than its code.
//!
//! The phone has no text shaper here, so labels are measured with
//! Moonframe's average-width guess; the page that shows the SVG draws them
//! in the system font. The caps are the desktop's: a fence past them stays
//! code on every screen.

use crate::{Error, Result};
use serde_json::{Value, json};
use sheprd_share_viewer::diagram::{Drawing, MAX_SOURCE, Palette};

/// `source`, a fence of `language`, as `{"svg", "width", "height"}`, in the
/// dark or light palette on a clear background, so it sits on the card the
/// app draws behind it. [`Error::Diagram`] when [`Drawing::read`] refuses
/// it: the app shows code.
pub(crate) fn render(language: &str, source: &str, dark: bool) -> Result<Value> {
    if source.len() > MAX_SOURCE {
        return Err(Error::Bounds);
    }
    let drawn = Drawing::read(language, source)
        .ok_or(Error::Diagram)?
        .svg(Palette::of(dark), "none");
    let (width, height) = size(&drawn).ok_or(Error::Diagram)?;
    Ok(json!({ "svg": drawn, "width": width, "height": height }))
}

/// The width and height the export wrote on its root element, so the app
/// sizes the picture before it draws.
fn size(drawn: &str) -> Option<(f32, f32)> {
    let root = &drawn[..drawn.find('>')?];
    let attribute = |name: &str| -> Option<f32> {
        let start = root.find(&format!(" {name}=\""))? + name.len() + 3;
        let rest = &root[start..];
        rest[..rest.find('"')?].parse().ok()
    };
    Some((attribute("width")?, attribute("height")?)).filter(|(w, h)| *w > 0.0 && *h > 0.0)
}
