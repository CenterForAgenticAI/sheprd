//! Link-preview cards: the image a share link shows where it is posted, such
//! as on X, Discord, or Messages. A card is drawn on the host from the share's
//! own projection, so it never shows what a guest could not see, and it is a
//! snapshot: the relay serves it as published, to anyone with the link.

mod svg;
mod text;

use crate::control::sharing::{CardImage, ShareCard};
use base64::{Engine, engine::general_purpose::STANDARD};
use resvg::{
    tiny_skia::Pixmap,
    usvg::{self, fontdb},
};
use sheprd_chat_protocol::{EntryKind, Status, ToolContent, ToolKind, ToolStatus, Transcript};
use std::sync::{Arc, OnceLock};

pub(crate) const WIDTH: u32 = 1200;
pub(crate) const HEIGHT: u32 = 630;
/// The most PNG bytes a card may take; relays refuse larger ones.
pub(crate) const MAX_PNG: usize = sheprd_relay::wire::MAX_CARD;

/// Families tried in order for the cards' text; the first one installed is
/// used, else whatever the system has.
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
const MONO: &[&str] = &[
    "SF Mono",
    "Menlo",
    "JetBrains Mono",
    "Cascadia Mono",
    "Consolas",
    "Noto Sans Mono",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "Courier New",
];

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error("this computer has no fonts to draw a card with")]
    NoFonts,
    #[error("could not draw the card: {0}")]
    Draw(String),
    #[error("the card is larger than a relay holds")]
    TooLarge,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Role {
    User,
    Agent,
    Tool,
}

/// One shared entry, as plain as a card needs it.
#[derive(Debug)]
struct Item {
    role: Role,
    title: String,
    body: String,
    failed: bool,
}

/// What a card shows of a share's projection.
#[derive(Debug)]
struct Data {
    agent: String,
    live: bool,
    messages: usize,
    edits: usize,
    commands: usize,
    failed: usize,
    /// The first shared prompt, plain.
    prompt: Option<String>,
    items: Vec<Item>,
    /// When the link stops working, for the card's readers anywhere: UTC.
    until: Option<String>,
}

/// `ms` since the Unix epoch as a card says it, such as "Thu 4 Dec,
/// 09:47 UTC".
fn until(ms: u64) -> Option<String> {
    let seconds = i64::try_from(ms / 1000).ok()?;
    let at = time::OffsetDateTime::from_unix_timestamp(seconds).ok()?;
    let weekday = &at.weekday().to_string()[..3];
    let month = &at.month().to_string()[..3];
    Some(format!(
        "{weekday} {} {month}, {:02}:{:02} UTC",
        at.day(),
        at.hour(),
        at.minute()
    ))
}

impl Data {
    fn of(projected: &Transcript, expires_ms: Option<u64>) -> Self {
        let mut data = Self {
            agent: match projected.agent.trim() {
                "" => "Agent".to_owned(),
                agent => text::plain(agent),
            },
            live: !matches!(
                projected.status,
                Status::Exited { .. } | Status::Failed { .. }
            ),
            messages: 0,
            edits: 0,
            commands: 0,
            failed: 0,
            prompt: None,
            items: Vec::new(),
            until: expires_ms.and_then(until),
        };
        for entry in &projected.entries {
            let item = match &entry.kind {
                EntryKind::User { text: body, .. } => {
                    let body = text::plain(body);
                    if data.prompt.is_none() && !body.is_empty() {
                        data.prompt = Some(body.clone());
                    }
                    Item {
                        role: Role::User,
                        title: String::new(),
                        body,
                        failed: false,
                    }
                }
                EntryKind::Agent { text: body } => Item {
                    role: Role::Agent,
                    title: String::new(),
                    body: text::plain(body),
                    failed: false,
                },
                EntryKind::Tool(tool) => {
                    match tool.kind {
                        ToolKind::Edit | ToolKind::Delete | ToolKind::Move => data.edits += 1,
                        ToolKind::Execute => data.commands += 1,
                        _ => {}
                    }
                    let failed = tool.status == ToolStatus::Failed;
                    data.failed += usize::from(failed);
                    let body = tool
                        .content
                        .iter()
                        .find_map(|content| match content {
                            ToolContent::Text { text } => {
                                text.lines().find(|line| !line.trim().is_empty())
                            }
                            _ => None,
                        })
                        .unwrap_or_default();
                    Item {
                        role: Role::Tool,
                        title: text::plain(&tool.title),
                        body: body.to_owned(),
                        failed,
                    }
                }
                _ => continue,
            };
            if item.role != Role::Tool {
                data.messages += 1;
            }
            if item.role == Role::Tool || !item.body.is_empty() {
                data.items.push(item);
            }
        }
        data
    }
}

/// The SVG for `style`, or nothing for [`ShareCard::None`].
fn svg(projected: &Transcript, style: ShareCard, expires_ms: Option<u64>) -> Option<String> {
    let data = Data::of(projected, expires_ms);
    match style {
        ShareCard::None => None,
        ShareCard::Activity => Some(svg::activity(&data)),
        ShareCard::Transcript => Some(svg::transcript(&data)),
    }
}

/// The system's fonts, read once, with the generic families set to the
/// first preferred ones installed.
fn fonts() -> Result<Arc<fontdb::Database>, Error> {
    static FONTS: OnceLock<Option<Arc<fontdb::Database>>> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            let mut db = fontdb::Database::new();
            db.load_system_fonts();
            let first = db.faces().next()?.families.first()?.0.clone();
            // A family without a bold face would draw headlines regular.
            let installed = |names: &[&str]| {
                names
                    .iter()
                    .find(|name| {
                        let weights = db
                            .faces()
                            .filter(|face| face.families.iter().any(|(family, _)| family == *name))
                            .map(|face| face.weight.0);
                        let (mut regular, mut bold) = (false, false);
                        for weight in weights {
                            regular |= weight < 500;
                            bold |= weight >= 600;
                        }
                        regular && bold
                    })
                    .map(|name| (*name).to_owned())
            };
            let sans = installed(SANS).unwrap_or_else(|| first.clone());
            let mono = installed(MONO).unwrap_or_else(|| sans.clone());
            db.set_sans_serif_family(sans);
            db.set_monospace_family(mono);
            Some(Arc::new(db))
        })
        .clone()
        .ok_or(Error::NoFonts)
}

/// Whether this computer has fonts to draw cards with.
#[cfg(test)]
pub(crate) fn available() -> bool {
    fonts().is_ok()
}

/// The PNG for `style` drawn from `projected`, saying the link works until
/// `expires_ms`, or nothing for [`ShareCard::None`]. Blocking: reads fonts
/// once and rasterizes.
pub(crate) fn png(
    projected: &Transcript,
    style: ShareCard,
    expires_ms: Option<u64>,
) -> Result<Option<Vec<u8>>, Error> {
    let Some(svg) = svg(projected, style, expires_ms) else {
        return Ok(None);
    };
    let options = usvg::Options {
        fontdb: fonts()?,
        ..usvg::Options::default()
    };
    let tree =
        usvg::Tree::from_str(&svg, &options).map_err(|error| Error::Draw(error.to_string()))?;
    let mut pixmap = Pixmap::new(WIDTH, HEIGHT).ok_or_else(|| Error::Draw("no pixmap".into()))?;
    resvg::render(&tree, usvg::Transform::default(), &mut pixmap.as_mut());
    let png = pixmap
        .encode_png()
        .map_err(|error| Error::Draw(error.to_string()))?;
    if png.len() > MAX_PNG {
        return Err(Error::TooLarge);
    }
    Ok(Some(png))
}

/// The card `style` draws from `projected`, what a guest would see, for the
/// owner's preview; nothing when none was asked for or it cannot be drawn.
pub(crate) fn image(
    projected: &Transcript,
    style: ShareCard,
    expires_ms: Option<u64>,
) -> Option<CardImage> {
    match png(projected, style, expires_ms) {
        Ok(png) => png.map(|png| CardImage {
            png: STANDARD.encode(png),
            width: WIDTH,
            height: HEIGHT,
        }),
        Err(error) => {
            tracing::debug!(%error, "shared-session card not drawn");
            None
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
