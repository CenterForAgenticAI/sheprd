//! A description laid out once and drawn from memory: its Markdown parsed,
//! its code colored, and its pictures decoded, all but the parsing off the
//! UI thread.

use super::{Kept, Saved, Shot, fetch, markdown};
use crate::chat::{
    rich::{self, Block, Inline, Markdown, Style},
    visual::{Drawn, VisualId, Visuals},
};
use gpui::RenderImage;
use std::{
    cell::{self, RefCell},
    collections::HashMap,
    sync::Arc,
};

/// Bytes of textures one description may hold; pictures past it are links.
const MAX_TEXTURE_BYTES: usize = 64 * 1024 * 1024;

/// One cell of a grid: its words over its pictures.
pub(in crate::chat) struct Cell {
    pub(in crate::chat) shots: Vec<Shot>,
    pub(in crate::chat) words: Vec<Block>,
}

pub(in crate::chat) enum Part {
    /// Pictures side by side, under their column titles when they have any.
    Grid {
        head: Vec<String>,
        rows: Vec<Vec<Cell>>,
    },
    Rich(Vec<Block>),
}

/// What there is to draw for a picture now.
#[derive(Clone)]
pub(in crate::chat) enum Picture {
    /// Never drawn: another host's, one that could not be read, or one past
    /// what a description may hold.
    Link,
    Ready(Drawn),
    /// On its way, with its size once known, so nothing moves when it comes.
    Waiting(Option<Saved>),
}

pub(in crate::chat) struct Page {
    pub(in crate::chat) body: Arc<str>,
    /// Whether its pictures are being decoded.
    pub(super) decoding: cell::Cell<bool>,
    pub(in crate::chat) parts: Vec<Part>,
    pictures: RefCell<HashMap<String, Picture>>,
    texture_bytes: cell::Cell<usize>,
    pub(in crate::chat) visuals: RefCell<Visuals>,
}

impl Page {
    /// Lays out `kept`. The pictures of `old`, its earlier version, move
    /// over; the textures no longer drawn go to `gone`.
    pub(super) fn new(kept: &Kept, old: Option<&Self>, gone: &mut Vec<Arc<RenderImage>>) -> Self {
        let mut visuals = Visuals::default();
        let repo = sheprd_chat_protocol::PullRequest::parse(&kept.url)
            .map(|pull| pull.repo)
            .unwrap_or_default();
        let parts = markdown::split(&kept.body)
            .into_iter()
            .map(|piece| match piece {
                markdown::Piece::Grid { head, rows } => {
                    let mut cell = |cell: markdown::Cell| Cell {
                        shots: cell.shots,
                        words: if cell.text.is_empty() {
                            Vec::new()
                        } else {
                            prose(&cell.text, &repo, &mut visuals)
                        },
                    };
                    let rows = rows
                        .into_iter()
                        .map(|row| row.into_iter().map(&mut cell).collect())
                        .collect();
                    Part::Grid { head, rows }
                }
                markdown::Piece::Prose(text) => Part::Rich(prose(&text, &repo, &mut visuals)),
            })
            .collect::<Vec<_>>();
        let mut before = old.map(|old| old.pictures.take()).unwrap_or_default();
        let mut texture_bytes = 0;
        let mut pictures = HashMap::new();
        for part in &parts {
            let Part::Grid { rows, .. } = part else {
                continue;
            };
            for shot in rows.iter().flatten().flat_map(|cell| &cell.shots) {
                if pictures.contains_key(&shot.src) {
                    continue;
                }
                let picture = match before.remove(&shot.src) {
                    Some(Picture::Ready(drawn)) => {
                        texture_bytes += bytes(&drawn);
                        Picture::Ready(drawn)
                    }
                    _ => match kept.pictures.get(&shot.src) {
                        Some(saved) => Picture::Waiting(Some(saved.clone())),
                        None if fetch::ask(&shot.src, &repo).is_some() => Picture::Waiting(None),
                        None => Picture::Link,
                    },
                };
                pictures.insert(shot.src.clone(), picture);
            }
        }
        gone.extend(before.into_values().filter_map(texture));
        if let Some(old) = old {
            let mut visuals = old.visuals.borrow_mut();
            visuals.clear();
            gone.extend(visuals.take_released());
        }
        Self {
            body: kept.body.clone(),
            decoding: cell::Cell::new(false),
            parts,
            pictures: RefCell::new(pictures),
            texture_bytes: cell::Cell::new(texture_bytes),
            visuals: RefCell::new(visuals),
        }
    }

    pub(in crate::chat) fn picture(&self, shot: &Shot) -> Picture {
        self.pictures
            .borrow()
            .get(&shot.src)
            .cloned()
            .unwrap_or(Picture::Link)
    }

    /// The pictures on this computer still to decode.
    pub(super) fn undecoded(&self) -> Vec<(String, Saved)> {
        self.pictures
            .borrow()
            .iter()
            .filter_map(|(src, picture)| match picture {
                Picture::Waiting(Some(saved)) => Some((src.clone(), saved.clone())),
                _ => None,
            })
            .collect()
    }

    /// Notes that the picture at `src` came, or never will.
    pub(super) fn found(&self, src: &str, saved: Option<Saved>) {
        if let Some(picture) = self.pictures.borrow_mut().get_mut(src)
            && matches!(picture, Picture::Waiting(None))
        {
            *picture = saved.map_or(Picture::Link, |saved| Picture::Waiting(Some(saved)));
        }
    }

    /// The disk let the picture at `src` go: it waits to be read again.
    pub(super) fn lost(&self, src: &str) {
        if let Some(picture) = self.pictures.borrow_mut().get_mut(src)
            && matches!(picture, Picture::Waiting(_))
        {
            *picture = Picture::Waiting(None);
        }
    }

    /// Takes a decoded picture; the texture of one not wanted comes back.
    pub(super) fn decoded(&self, src: &str, drawn: Option<Drawn>) -> Option<Arc<RenderImage>> {
        let mut pictures = self.pictures.borrow_mut();
        let picture = pictures
            .get_mut(src)
            .filter(|picture| matches!(picture, Picture::Waiting(_)));
        let (Some(picture), Some(drawn)) = (picture, drawn.clone()) else {
            if let Some(picture) = pictures.get_mut(src)
                && drawn.is_none()
            {
                *picture = Picture::Link;
            }
            return drawn.map(|drawn| drawn.texture);
        };
        let total = self.texture_bytes.get().saturating_add(bytes(&drawn));
        if total > MAX_TEXTURE_BYTES {
            *picture = Picture::Link;
            return Some(drawn.texture);
        }
        self.texture_bytes.set(total);
        *picture = Picture::Ready(drawn);
        None
    }

    /// Every texture it holds, as it goes away.
    pub(super) fn release(&self) -> Vec<Arc<RenderImage>> {
        let mut visuals = self.visuals.borrow_mut();
        visuals.clear();
        let mut gone = visuals.take_released();
        gone.extend(self.pictures.take().into_values().filter_map(texture));
        gone
    }
}

fn bytes(drawn: &Drawn) -> usize {
    drawn
        .texture
        .as_bytes(0)
        .map_or(0, |bytes| bytes.len() * drawn.texture.frame_count())
}

fn texture(picture: Picture) -> Option<Arc<RenderImage>> {
    match picture {
        Picture::Ready(drawn) => Some(drawn.texture),
        Picture::Link | Picture::Waiting(_) => None,
    }
}

/// `text` parsed as the chat's messages are, with its line breaks kept, as
/// GitHub keeps them, and `#123` leading to that pull request or issue.
fn prose(text: &str, repo: &str, visuals: &mut Visuals) -> Vec<Block> {
    let Some(mut blocks) = rich::parse_with(text, Markdown::Lines, visuals) else {
        // Too much for the rich layout: shown as written.
        return vec![Block::Code {
            id: VisualId::of(("pr-source", text)),
            language: String::new(),
            source: text.into(),
            highlight: false,
        }];
    };
    for block in &mut blocks {
        match block {
            Block::Paragraph { content, .. } => link_numbers(content, repo),
            Block::Table { rows, .. } => {
                for cell in rows.iter_mut().flatten() {
                    link_numbers(cell, repo);
                }
            }
            Block::Code { .. } | Block::Math { .. } => {}
        }
    }
    blocks
}

fn link_numbers(content: &mut Vec<Inline>, repo: &str) {
    let numbered = |part: &Inline| {
        matches!(part, Inline::Text(text, style)
            if style.link.is_none() && !style.code && text.contains('#'))
    };
    if !content.iter().any(numbered) {
        return;
    }
    let mut linked = Vec::with_capacity(content.len() + 2);
    for part in std::mem::take(content) {
        match part {
            Inline::Text(text, style) if style.link.is_none() && !style.code => {
                split_numbers(&text, &style, repo, &mut linked);
            }
            part => linked.push(part),
        }
    }
    *content = linked;
}

/// `text` with each `#123` that stands alone made a link. GitHub leads a
/// pull request's address to the issue when the number is one's.
fn split_numbers(text: &str, style: &Style, repo: &str, to: &mut Vec<Inline>) {
    let mut plain = 0;
    let mut from = 0;
    while let Some(found) = text[from..].find('#') {
        let at = from + found;
        let digits = text[at + 1..]
            .bytes()
            .take_while(u8::is_ascii_digit)
            .count();
        let end = at + 1 + digits;
        let alone = !text[..at].ends_with(|c: char| c.is_alphanumeric() || "/_-&".contains(c))
            && !text[end..].starts_with(|c: char| c.is_alphanumeric() || c == '_');
        from = end;
        if !(1..=9).contains(&digits) || !alone {
            continue;
        }
        if plain < at {
            to.push(Inline::Text(text[plain..at].to_owned(), style.clone()));
        }
        let number = &text[at..end];
        let style = Style {
            link: Some(format!("https://github.com/{repo}/pull/{}", &number[1..])),
            ..style.clone()
        };
        to.push(Inline::Text(number.to_owned(), style));
        plain = end;
    }
    if plain < text.len() {
        to.push(Inline::Text(text[plain..].to_owned(), style.clone()));
    }
}

#[cfg(test)]
mod tests;
