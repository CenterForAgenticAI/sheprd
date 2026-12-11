//! Items going from one computer to another: a reader asks for what changed
//! after the last sequence it holds, over a connection the app already
//! authenticated. Items forwarded from further computers go along, so each
//! carries its own host and a version only that host raises; an older or
//! equal version changes nothing, which ends every cycle.
use base64::Engine as _;
use serde::{Deserialize, Serialize};

use crate::{Error, Item, Library, MAX_THUMB, Result, extract, model};

/// The most items in one page.
pub(crate) const MAX_PAGE: usize = 64;
/// Roughly where a page stops taking items.
pub(crate) const PAGE_BYTES: usize = 1024 * 1024;
/// The most bytes a page takes as JSON.
pub const MAX_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Page {
    /// The library asked; a rebuilt one has another id and starts over.
    pub replica: uuid::Uuid,
    /// The computer asked, so a reader knows where its copies are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<crate::Host>,
    /// The last sequence this page covers.
    pub through: i64,
    pub more: bool,
    #[serde(deserialize_with = "readable")]
    pub items: Vec<Sent>,
}

/// The items this build can read: one of a kind a newer Sheprd added is left
/// out, rather than stopping every item after it.
fn readable<'de, D: serde::Deserializer<'de>>(
    items: D,
) -> std::result::Result<Vec<Sent>, D::Error> {
    let items = Vec::<serde_json::Value>::deserialize(items)?;
    Ok(items
        .into_iter()
        .filter_map(|item| serde_json::from_value(item).ok())
        .collect())
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Sent {
    pub item: Item,
    /// A JPEG, as base64.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumb: Option<String>,
}

pub fn encode(page: &Page) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec(page)?)
}

/// Reads a page. An item outside this computer's bounds is left out; the page
/// is refused only when it is not one.
pub fn decode(bytes: &[u8]) -> Result<Page> {
    if bytes.len() > MAX_BYTES {
        return Err(Error::TooLarge { max: MAX_BYTES });
    }
    let mut page: Page = serde_json::from_slice(bytes)?;
    let host = page.host.as_ref().is_none_or(|host| {
        host.id.len() <= model::MAX_FIELD && host.label.len() <= model::MAX_FIELD
    });
    if !host || page.items.len() > MAX_PAGE {
        return Err(Error::InvalidItem);
    }
    page.items.retain(|sent| valid(&sent.item));
    Ok(page)
}

/// Asks `fetch` for pages from `route` until it has no more, at most
/// `rounds` times; whether more wait. `fetch` gets the replica and sequence
/// held so far.
pub fn pull<E: From<Error>>(
    library: &mut Library,
    route: &str,
    rounds: usize,
    mut fetch: impl FnMut(Option<uuid::Uuid>, i64) -> Result<Vec<u8>, E>,
) -> Result<bool, E> {
    for _ in 0..rounds {
        let (replica, after) = library.cursor(route)?;
        let page = decode(&fetch(replica, after)?)?;
        let more = page.more;
        library.import(route, page)?;
        if !more {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether an item from another computer is within this one's bounds, so
/// nothing it names can reach a path or open anything but a web address.
fn valid(item: &Item) -> bool {
    let short = |text: &Option<String>| {
        text.as_ref()
            .is_none_or(|text| text.len() <= model::MAX_FIELD)
    };
    let lines = [&item.title, &item.detail]
        .into_iter()
        .flatten()
        .all(|text| text.chars().count() <= model::MAX_TITLE);
    let name = item
        .name
        .as_ref()
        .is_none_or(|name| !name.contains(['/', '\\', '\0']));
    let url = item
        .url
        .as_ref()
        .is_none_or(|url| extract::web(url).is_some());
    let sha = item
        .sha
        .as_ref()
        .is_none_or(|sha| sha.len() == 64 && sha.bytes().all(|byte| byte.is_ascii_hexdigit()));
    lines
        && name
        && url
        && sha
        && short(&item.name)
        && short(&item.mime)
        && short(&item.path)
        && short(&item.source.pane)
        && short(&item.source.repository)
        && [
            &item.host.id,
            &item.host.label,
            &item.source.agent,
            &item.source.chat,
            &item.source.session,
        ]
        .into_iter()
        .all(|text| text.len() <= model::MAX_FIELD)
}

/// The thumbnail's bytes, when they are a bounded JPEG.
pub(crate) fn thumb(sent: &Sent) -> Option<Vec<u8>> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(sent.thumb.as_deref()?)
        .ok()?;
    (bytes.len() <= MAX_THUMB && bytes.starts_with(&[0xff, 0xd8, 0xff])).then_some(bytes)
}
