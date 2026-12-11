//! The image a person posts about their use: 1200 × 675, the shape X shows
//! whole in a timeline. One renderer draws it for the desktop, the command
//! line, and the phones (which fetch it from their computer), so every
//! platform shares the same card. It holds only totals and the days'
//! prompt counts, never a project, model, or prompt.

mod svg;

use super::Summary;
use resvg::{
    tiny_skia::Pixmap,
    usvg::{self, fontdb},
};
use std::sync::{Arc, OnceLock};

pub const WIDTH: u32 = 1200;
pub const HEIGHT: u32 = 675;

/// Families tried in order; the first installed with a bold face is used.
const SANS: &[&str] = &[
    "Inter",
    "SF Pro Display",
    "SF Pro",
    "Helvetica Neue",
    "Segoe UI",
    "Roboto",
    "Noto Sans",
    "DejaVu Sans",
    "Liberation Sans",
    "Arial",
];

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("this computer has no fonts to draw the card with")]
    NoFonts,
    #[error("could not draw the card: {0}")]
    Draw(String),
}

fn fonts() -> Result<Arc<fontdb::Database>, Error> {
    static FONTS: OnceLock<Option<Arc<fontdb::Database>>> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            let mut db = fontdb::Database::new();
            db.load_system_fonts();
            let first = db.faces().next()?.families.first()?.0.clone();
            let sans = SANS
                .iter()
                .find(|name| {
                    let (mut regular, mut bold) = (false, false);
                    for face in db
                        .faces()
                        .filter(|face| face.families.iter().any(|(family, _)| family == **name))
                    {
                        regular |= face.weight.0 < 500;
                        bold |= face.weight.0 >= 600;
                    }
                    regular && bold
                })
                .map_or(first, |name| (*name).to_owned());
            db.set_sans_serif_family(sans);
            Some(Arc::new(db))
        })
        .clone()
        .ok_or(Error::NoFonts)
}

/// The card as SVG, for tests and tools that draw it themselves.
pub fn svg(summary: &Summary) -> String {
    svg::draw(summary)
}

/// The card as PNG. Blocking: reads the system's fonts once, then draws.
pub fn png(summary: &Summary) -> Result<Vec<u8>, Error> {
    let options = usvg::Options {
        fontdb: fonts()?,
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_str(&svg(summary), &options)
        .map_err(|error| Error::Draw(error.to_string()))?;
    let mut pixmap = Pixmap::new(WIDTH, HEIGHT).ok_or_else(|| Error::Draw("no pixmap".into()))?;
    resvg::render(&tree, usvg::Transform::default(), &mut pixmap.as_mut());
    pixmap
        .encode_png()
        .map_err(|error| Error::Draw(error.to_string()))
}
