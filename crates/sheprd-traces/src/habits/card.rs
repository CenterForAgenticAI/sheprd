//! The image a person posts about their use, in one of several designs:
//! landscape cards X shows whole in a timeline, and portrait ones for
//! phone stories. One renderer draws them for the desktop, the command
//! line, and the phones (which fetch them from their computer), so every
//! platform shares the same cards. They hold only totals and the days'
//! prompt counts, never a project, model, or prompt.

mod grid;
mod receipt;
mod story;
mod svg;

use super::Summary;
use resvg::{
    tiny_skia::Pixmap,
    usvg::{self, fontdb},
};
use std::sync::{Arc, OnceLock};

/// The landscape cards' size, the shape X shows whole in a timeline.
pub const WIDTH: u32 = 1200;
pub const HEIGHT: u32 = 675;

/// How a card looks. The first is the default.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub enum Design {
    /// Leverage, six tiles, and a bar per day.
    #[default]
    Classic,
    /// A till receipt itemizing the span, with a barcode of its days.
    Receipt,
    /// A portrait story: the persona and leverage, large.
    Story,
    /// A square per day, like a contribution graph.
    Grid,
}

impl Design {
    pub const ALL: [Self; 4] = [Self::Classic, Self::Receipt, Self::Story, Self::Grid];

    /// Its name in URLs and on the command line.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Receipt => "receipt",
            Self::Story => "story",
            Self::Grid => "grid",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|design| design.as_str() == text)
    }

    /// Width and height in pixels.
    pub fn size(self) -> (u32, u32) {
        match self {
            Self::Classic | Self::Grid => (WIDTH, HEIGHT),
            Self::Receipt => (1080, 1350),
            Self::Story => (1080, 1920),
        }
    }
}

/// Monospaced families the receipt tries in order.
const MONO: &[&str] = &[
    "SF Mono",
    "Menlo",
    "JetBrains Mono",
    "Cascadia Mono",
    "Consolas",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "Noto Sans Mono",
    "Courier New",
];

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
            let pick = |names: &[&str]| {
                names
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
                    .map(|name| (*name).to_owned())
            };
            let sans = pick(SANS).unwrap_or(first);
            let mono = pick(MONO).unwrap_or_else(|| sans.clone());
            db.set_sans_serif_family(sans);
            db.set_monospace_family(mono);
            Some(Arc::new(db))
        })
        .clone()
        .ok_or(Error::NoFonts)
}

/// The card as SVG, for tests and tools that draw it themselves.
pub fn svg(summary: &Summary, design: Design) -> String {
    match design {
        Design::Classic => svg::draw(summary),
        Design::Receipt => receipt::draw(summary),
        Design::Story => story::draw(summary),
        Design::Grid => grid::draw(summary),
    }
}

/// The card as PNG. Blocking: reads the system's fonts once, then draws.
pub fn png(summary: &Summary, design: Design) -> Result<Vec<u8>, Error> {
    let options = usvg::Options {
        fontdb: fonts()?,
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_str(&svg(summary, design), &options)
        .map_err(|error| Error::Draw(error.to_string()))?;
    let (width, height) = design.size();
    let mut pixmap = Pixmap::new(width, height).ok_or_else(|| Error::Draw("no pixmap".into()))?;
    resvg::render(&tree, usvg::Transform::default(), &mut pixmap.as_mut());
    pixmap
        .encode_png()
        .map_err(|error| Error::Draw(error.to_string()))
}
