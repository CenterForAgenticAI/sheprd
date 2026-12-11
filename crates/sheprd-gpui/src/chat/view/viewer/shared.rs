//! The pictures a chat's rail lists under Shared here, shown large over the
//! chat as its own pictures are. They come from the library rather than the
//! transcript, which may hold only a chat's latest part: each shows its
//! thumbnail at once, and its full size once read off the UI thread.

use super::{Frame, Show, Showing};
use crate::{
    SheprdWindow,
    chat::visual::Drawn,
    i18n::Localize as _,
    library::{self, Act, model::Loaded},
};
use gpui::*;
use sheprd_library::{Item, Kind};
use std::{collections::HashMap, path::Path, sync::Arc};
use uuid::Uuid;

/// Full-size pictures kept on each side of the one shown.
const KEPT: usize = 1;

/// The pictures browsed, in the rail's order: the newest first.
pub(super) struct Gallery {
    /// Full-size pictures read so far near the one shown, or why not.
    drawn: HashMap<Uuid, Result<Drawn, String>>,
    index: usize,
    /// Never empty.
    items: Vec<Item>,
    /// Reads the rest of the chat's pictures, past those the rail holds.
    list: Option<Task<()>>,
    /// Reads the picture shown; the next one replaces it.
    load: Option<Task<()>>,
    thumbs: HashMap<Uuid, Arc<Image>>,
}

/// Whether the viewer can draw `item`; a video or another format opens in
/// its own program.
fn drawable(item: &Item) -> bool {
    item.kind == Kind::Media
        && matches!(
            item.mime.as_deref(),
            Some("image/gif" | "image/jpeg" | "image/png" | "image/webp")
        )
}

impl Gallery {
    /// The pictures of `loaded`, at `id`; `None` when that is not one.
    fn new(loaded: &Loaded, id: Uuid) -> Option<Self> {
        let items: Vec<Item> = loaded
            .listing
            .items
            .iter()
            .filter(|item| drawable(item))
            .cloned()
            .collect();
        Some(Self {
            drawn: HashMap::new(),
            index: items.iter().position(|item| item.id == id)?,
            items,
            list: None,
            load: None,
            thumbs: loaded.thumbs.clone(),
        })
    }

    fn current(&self) -> &Item {
        &self.items[self.index]
    }

    pub(super) fn frame(&self) -> Frame<'_> {
        let item = self.current();
        let name = item
            .title
            .as_deref()
            .or_else(|| Path::new(item.name.as_deref()?).file_stem()?.to_str());
        let caption = match (name, item.detail.as_deref()) {
            (Some(name), Some(detail)) => Some(format!("{name}\n{detail}")),
            (name, detail) => name.or(detail).map(ToOwned::to_owned),
        };
        Frame {
            caption,
            next: self.index + 1 < self.items.len(),
            position: (self.items.len() > 1).then_some((self.index + 1, self.items.len())),
            previous: self.index > 0,
            show: match self.drawn.get(&item.id) {
                Some(Ok(drawn)) => Show::Ready(drawn),
                Some(Err(error)) => Show::Failed(error),
                None => Show::Loading(self.thumbs.get(&item.id)),
            },
        }
    }

    /// Moves to the next picture, or the one before. Whether there was one.
    pub(super) fn step(&mut self, forward: bool) -> bool {
        let target = if forward {
            Some(self.index + 1).filter(|index| *index < self.items.len())
        } else {
            self.index.checked_sub(1)
        };
        if let Some(target) = target {
            self.index = target;
        }
        target.is_some()
    }

    /// Takes the chat's whole list, staying on the picture shown.
    fn extend(&mut self, loaded: &Loaded) {
        if let Some(all) = Self::new(loaded, self.current().id) {
            self.index = all.index;
            self.items = all.items;
            self.thumbs.extend(all.thumbs);
        }
    }

    /// Lets go of the full-size pictures far from the one shown, and gives
    /// back their textures.
    fn trim(&mut self) -> Vec<Arc<RenderImage>> {
        let first = self.index.saturating_sub(KEPT);
        let last = (self.index + KEPT).min(self.items.len() - 1);
        let near: Vec<Uuid> = self.items[first..=last]
            .iter()
            .map(|item| item.id)
            .collect();
        self.drawn
            .extract_if(|id, _| !near.contains(id))
            .filter_map(|(_, drawn)| Some(drawn.ok()?.texture))
            .collect()
    }

    /// Every full-size texture, for a viewer going away.
    pub(super) fn into_textures(self) -> impl Iterator<Item = Arc<RenderImage>> {
        self.drawn
            .into_values()
            .filter_map(|drawn| Some(drawn.ok()?.texture))
    }

    /// The thumbnails, whose decoded copies the viewer may have made.
    pub(super) fn thumbs(&self) -> impl Iterator<Item = (Uuid, &Arc<Image>)> {
        self.thumbs.iter().map(|(id, image)| (*id, image))
    }
}

impl SheprdWindow {
    /// Opens an item of the rail's Shared here section: a picture over the
    /// chat in `pane_id`, with the chat's others to either side, and
    /// anything else where it opens from the Library.
    pub(in crate::chat) fn open_chat_shared(
        &mut self,
        pane_id: &str,
        item: &Item,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let found = self.chats.pane(pane_id).and_then(|chat| {
            let loaded = self.chat_library(chat)?;
            let rest = loaded.listing.more.then(|| library::thread(chat)).flatten();
            Some((Gallery::new(loaded, item.id)?, rest))
        });
        let Some((gallery, rest)) = found else {
            self.act_on_library_item(item, Act::Open, window, cx);
            return;
        };
        self.show_chat_viewer(pane_id, Showing::Shared(Box::new(gallery)), window, cx);
        self.load_shared_picture(pane_id, cx);
        let Some(read) = rest.and_then(|thread| self.read_chat_pictures(thread, cx)) else {
            return;
        };
        let pane = pane_id.to_owned();
        let list = cx.spawn(async move |this, cx| {
            let loaded = read.await;
            let _ = this.update(cx, |this, cx| {
                let Some(gallery) = this.chat_gallery(&pane) else {
                    return;
                };
                match loaded {
                    Ok(loaded) => gallery.extend(&loaded),
                    // The rail's own pictures can still be browsed.
                    Err(error) => tracing::debug!(%error, "a chat's pictures were not read"),
                }
                this.redraw_terminal(cx);
                cx.notify();
            });
        });
        // Held by the gallery, so it ends with it.
        if let Some(gallery) = self.chat_gallery(pane_id) {
            gallery.list = Some(list);
        }
    }

    fn chat_gallery(&mut self, pane_id: &str) -> Option<&mut Gallery> {
        match &mut self.chats.pane_mut(pane_id)?.viewer.as_mut()?.showing {
            Showing::Shared(gallery) => Some(gallery),
            Showing::Chat(_) => None,
        }
    }

    /// Reads the library picture now shown over `pane_id`, unless it is
    /// here. It may have to come from the machine it was made on.
    pub(super) fn load_shared_picture(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        let Some(gallery) = self.chat_gallery(pane_id) else {
            return;
        };
        // What was being read for a picture stepped past is not needed.
        gallery.load = None;
        let item = gallery.current().clone();
        let known = gallery.drawn.contains_key(&item.id);
        let gone = gallery.trim();
        if let Some(pane) = self.chats.pane_mut(pane_id) {
            pane.prepared.visuals.release(gone);
        }
        if known {
            return;
        }
        let Some(read) = self.read_library_picture(&item, cx) else {
            return;
        };
        let pane = pane_id.to_owned();
        let load = cx.spawn(async move |this, cx| {
            let drawn = read.await.map_err(|error| match error {
                library::Error::Picture(error) => error.localize(),
                error => error.to_string(),
            });
            let _ = this.update(cx, |this, cx| {
                if let Some(gallery) = this.chat_gallery(&pane) {
                    gallery.drawn.insert(item.id, drawn);
                    this.redraw_terminal(cx);
                    cx.notify();
                }
            });
        });
        if let Some(gallery) = self.chat_gallery(pane_id) {
            gallery.load = Some(load);
        }
    }

    /// Opens the library picture shown in its own program, as for one the
    /// viewer could not draw.
    pub(super) fn open_shared_outside(
        &mut self,
        pane_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(item) = self.chat_gallery(pane_id).map(|it| it.current().clone()) {
            self.act_on_library_item(&item, Act::Open, window, cx);
        }
    }
}
