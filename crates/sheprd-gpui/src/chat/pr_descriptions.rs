//! Pull request descriptions, readable in the app without a wait. They are
//! read from GitHub in the background as pull requests change, kept on disk
//! in the app's private state, never in a checkout, and held in memory:
//! opening one reads memory alone, so it neither asks the network nor waits
//! for the disk. A description not here yet says so at once instead.

use super::visual::media_cache::MediaCache;
use crate::state_file;
use gpui::{App, Global};
use serde::{Deserialize, Serialize};
use sheprd_github::pull_request::Description;
use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::Instant,
};

mod fetch;
mod markdown;
mod page;
mod reading;

pub(in crate::chat) use markdown::Shot;
pub(in crate::chat) use page::{Cell, Page, Part, Picture};
pub(in crate::chat) use reading::here;

/// Descriptions kept, on disk and in memory; the longest unread go first.
const MAX_KEPT: usize = 128;
/// Bytes of the file read back. Real descriptions are a few KB each.
const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;
/// Disk the pictures may take.
const MAX_PICTURE_BYTES: u64 = 256 * 1024 * 1024;
/// Descriptions laid out in memory, with their textures.
const MAX_PAGES: usize = 6;
const FILE: &str = "pr-descriptions.json"; // i18n: data
const PICTURES: &str = "pr-media-v1"; // i18n: data

/// A picture of a description, kept in the private picture folder.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(in crate::chat) struct Saved {
    pub(super) height: u32,
    /// The hash its bytes are kept under.
    pub(super) media_id: String,
    pub(super) width: u32,
}

impl Saved {
    /// Its size, in points.
    pub(in crate::chat) fn size(&self) -> (f32, f32) {
        (self.width as f32, self.height as f32)
    }
}

/// A description as last read. Its text is untrusted.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Kept {
    #[serde(with = "shared")]
    pub(crate) body: Arc<str>,
    #[serde(default)]
    pictures: BTreeMap<String, Saved>,
    /// When it was read, in seconds since 1970.
    pub(crate) read_at: i64,
    pub(crate) updated_at: String,
    pub(crate) url: String,
    /// Its first words, for the rail.
    #[serde(skip)]
    pub(crate) lead: Option<String>,
}

/// Shares a body between the file, the store, and the page drawn from it.
mod shared {
    use serde::{Deserialize as _, Deserializer, Serializer};
    use std::sync::Arc;

    pub(super) fn serialize<S: Serializer>(text: &Arc<str>, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(text)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Arc<str>, D::Error> {
        String::deserialize(from).map(Into::into)
    }
}

#[derive(Default, Deserialize, Serialize)]
struct File {
    #[serde(default)]
    descriptions: Vec<Kept>,
}

/// When a description was last asked for, and how often that failed since
/// it last worked.
struct Attempt {
    at: Instant,
    failures: u32,
}

/// The app's descriptions, shared by its windows.
#[derive(Default)]
pub(crate) struct Descriptions {
    attempts: HashMap<String, Attempt>,
    /// Where pictures are kept; none in fixtures.
    cache: Option<MediaCache>,
    kept: HashMap<String, Kept>,
    pages: Vec<(String, Rc<Page>)>,
    /// Until when GitHub refuses each account. One's spent allowance does
    /// not stop another's reads.
    paused: HashMap<String, Instant>,
    /// Whether descriptions are read from GitHub: never in fixtures.
    reads: bool,
    reading_pictures: bool,
    reading_text: bool,
    /// Pictures that could not be read, and when to ask again: never for
    /// what asking again would not change.
    refused: HashMap<String, Option<Instant>>,
    swept: Option<Instant>,
    writer: Option<state_file::Writer<File>>,
}

impl Global for Descriptions {}

/// The address a pull request is kept under.
fn key(url: &str) -> String {
    url.trim_end_matches('/').to_ascii_lowercase()
}

impl Descriptions {
    /// Read before GPUI starts, as every store is. A missing or damaged
    /// file starts empty and fills again from GitHub.
    pub(crate) fn load() -> Self {
        crate::preferences::state_dir().map_or_else(Self::default, Self::at)
    }

    fn at(dir: PathBuf) -> Self {
        let path = dir.join(FILE);
        let file = state_file::read(&path, MAX_FILE_BYTES)
            .and_then(|bytes| {
                bytes.map_or_else(
                    || Ok(File::default()),
                    |bytes| Ok(serde_json::from_slice(&bytes)?),
                )
            })
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "Cannot restore pull request descriptions");
                File::default()
            });
        let writer = state_file::Writer::start("pr-descriptions", path)
            .map_err(|error| tracing::warn!(%error, "Cannot start the descriptions worker"))
            .ok();
        let kept = file
            .descriptions
            .into_iter()
            .filter(|kept| super::rail_pulls::parts(&kept.url).is_some())
            .take(MAX_KEPT)
            .map(|mut kept| {
                kept.lead = markdown::lead(&kept.body);
                (key(&kept.url), kept)
            })
            .collect();
        Self {
            cache: Some(MediaCache::new(dir.join(PICTURES), MAX_PICTURE_BYTES)),
            kept,
            reads: true,
            writer,
            ..Self::default()
        }
    }

    pub(crate) fn install(self, cx: &mut App) {
        cx.set_global(self);
        cx.on_app_quit(|cx| {
            let writer = cx.global_mut::<Self>().writer.take();
            cx.background_executor().spawn(async move {
                if let Some(writer) = writer {
                    writer.finish();
                }
            })
        })
        .detach();
    }

    /// Runs `f` against the app's descriptions, creating an unsaved set for
    /// fixtures that never installed them.
    fn update<R>(cx: &mut App, f: impl FnOnce(&mut Self) -> R) -> R {
        if !cx.has_global::<Self>() {
            cx.set_global(Self::default());
        }
        f(cx.global_mut::<Self>())
    }

    /// The description of the pull request at `url`, when it was read.
    pub(crate) fn kept<'a>(url: &str, cx: &'a App) -> Option<&'a Kept> {
        cx.try_global::<Self>()?.kept.get(&key(url))
    }

    /// The description laid out, from memory: prepared ahead for the chats
    /// on screen, else parsed now. `None` when it was never read.
    pub(in crate::chat) fn page(url: &str, cx: &mut App) -> Option<Rc<Page>> {
        let (page, gone) = Self::update(cx, |this| this.lay_out(url))?;
        for texture in gone {
            cx.defer(move |cx| cx.drop_image(texture, None));
        }
        Some(page)
    }

    /// The page already laid out, for a frame to draw.
    pub(in crate::chat) fn laid_out(url: &str, cx: &App) -> Option<Rc<Page>> {
        let key = key(url);
        let this = cx.try_global::<Self>()?;
        this.pages
            .iter()
            .find(|(at, _)| *at == key)
            .map(|(_, page)| page.clone())
    }

    /// The current page of `url`, and the textures of what made way for it.
    fn lay_out(&mut self, url: &str) -> Option<(Rc<Page>, Vec<Arc<gpui::RenderImage>>)> {
        let key = key(url);
        let kept = self.kept.get(&key)?;
        let at = self.pages.iter().position(|(at, _)| *at == key);
        let old = at.map(|at| self.pages.remove(at).1);
        let mut gone = Vec::new();
        let page = match old {
            Some(page) if page.body == kept.body => page,
            // The pictures it still shows move over, so nothing blinks.
            old => {
                let page = Page::new(kept, old.as_deref(), &mut gone);
                for (src, _) in self.refused.iter().filter(|(_, again)| again.is_none()) {
                    page.found(src, None);
                }
                Rc::new(page)
            }
        };
        self.pages.push((key, page.clone()));
        while self.pages.len() > MAX_PAGES {
            gone.extend(self.pages.remove(0).1.release());
        }
        Some((page, gone))
    }

    /// Whether `url` should be read now. `updated_at` is when its status
    /// says it last changed, empty when only another device reported it.
    /// `stretch` is how much slower its account's allowance lets reads go.
    fn due(&self, url: &str, updated_at: &str, stretch: f32, now: Instant) -> bool {
        let key = key(url);
        let known = self.kept.get(&key);
        // Both are GitHub's UTC times, which order as text does.
        if known.is_some_and(|kept| updated_at <= kept.updated_at.as_str()) {
            return false;
        }
        let Some(attempt) = self.attempts.get(&key) else {
            return true;
        };
        let wait = match attempt.failures {
            // Comments and pushes count as changes too: a busy pull
            // request is not read again for each.
            0 => reading::AGAIN.mul_f32(stretch),
            failures => reading::RETRY * 2_u32.pow(failures.min(5) - 1),
        };
        now.saturating_duration_since(attempt.at) >= wait
    }

    /// Takes what a read of `url` found, or that it failed.
    fn take(&mut self, url: &str, found: Option<Description>, now: Instant) -> bool {
        let key = key(url);
        let attempt = self.attempts.entry(key.clone()).or_insert(Attempt {
            at: now,
            failures: 0,
        });
        attempt.at = now;
        let Some(found) = found else {
            attempt.failures = attempt.failures.saturating_add(1);
            return false;
        };
        attempt.failures = 0;
        let read_at = crate::automations::unix_now();
        let old = self.kept.remove(&key);
        let changed = old.as_ref().is_none_or(|old| *old.body != *found.body);
        let mut kept = match old {
            Some(old) if !changed => old,
            old => {
                let sources = markdown::sources(&found.body);
                let mut pictures = old.map(|old| old.pictures).unwrap_or_default();
                pictures.retain(|src, _| sources.contains(src));
                Kept {
                    lead: markdown::lead(&found.body),
                    body: found.body.into(),
                    pictures,
                    read_at,
                    updated_at: String::new(),
                    url: url.to_owned(),
                }
            }
        };
        kept.read_at = read_at;
        kept.updated_at = found.updated_at;
        self.kept.insert(key.clone(), kept);
        while self.kept.len() > MAX_KEPT {
            let oldest = self
                .kept
                .iter()
                .filter(|(at, _)| **at != key)
                .min_by_key(|(_, kept)| kept.read_at)
                .map(|(at, _)| at.clone());
            let Some(oldest) = oldest else { break };
            self.kept.remove(&oldest);
        }
        self.save();
        changed
    }

    fn save(&self) {
        if let Some(writer) = &self.writer {
            writer.save(File {
                descriptions: self.kept.values().cloned().collect(),
            });
        }
    }

    /// Keeps `body` as the description of `url`, as a read would.
    #[cfg(any(test, feature = "mockup"))]
    pub(crate) fn seed(url: &str, body: &str, cx: &mut App) {
        Self::update(cx, |this| {
            this.take(
                url,
                Some(Description {
                    body: body.into(),
                    updated_at: "2026-12-29T10:00:00Z".into(),
                }),
                Instant::now(),
            )
        });
    }
}

#[cfg(feature = "mockup")]
impl Descriptions {
    /// Keeps `bytes` as the picture at `src` of the description of `url`.
    pub(crate) fn seed_picture(url: &str, src: &str, bytes: &[u8], cx: &mut App) {
        Self::update(cx, |this| {
            let dir = crate::preferences::state_dir()?;
            let cache = this
                .cache
                .get_or_insert_with(|| MediaCache::new(dir.join(PICTURES), MAX_PICTURE_BYTES));
            let saved = fetch::keep(bytes, cache).ok()?;
            this.take_picture(url, src, Ok(saved), Instant::now());
            Some(())
        });
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
