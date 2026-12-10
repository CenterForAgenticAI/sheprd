//! What one chat sent, for its side rail: the latest pictures, files, and
//! links, with a way to the Library narrowed to that chat.
use super::{Error, model, model::Loaded, service::Service};
use crate::{SheprdWindow, chat::chats::ChatPane};
use gpui::*;
use sheprd_control_protocol::ActivityPanel;
use sheprd_library::{Filter, Item, Kind};
use std::collections::HashMap;

/// Items read for a chat: enough for the rail's rows of each shape.
const READ: usize = 24;
/// Pictures and lines shown.
pub(crate) const PICTURES: usize = 6;
pub(crate) const LINES: usize = 4;

/// What the open chats sent, by thread.
#[derive(Default)]
pub(crate) struct Rail {
    by_thread: HashMap<String, Loaded>,
    load: Option<Task<()>>,
    seen: Option<(Vec<String>, i64)>,
}

/// The chat's thread, which its items name.
pub(crate) fn thread(chat: &ChatPane) -> Option<String> {
    let thread = chat.session.transcript().thread.as_ref()?;
    Some(thread.id.to_string())
}

impl SheprdWindow {
    /// What `chat` sent, once read; `None` when nothing.
    pub(crate) fn chat_library(&self, chat: &ChatPane) -> Option<&Loaded> {
        self.library
            .rail
            .by_thread
            .get(&thread(chat)?)
            .filter(|loaded| !loaded.listing.items.is_empty())
    }

    /// Reads what the open chats sent again when the library or the chats
    /// changed.
    pub(super) fn poll_library_rail(&mut self, cx: &mut Context<Self>) {
        if self.library.rail.load.is_some() {
            return;
        }
        let Some((path, sequence)) = cx
            .try_global::<Service>()
            .map(|service| (service.path().to_owned(), service.generation().0))
        else {
            return;
        };
        let mut threads: Vec<String> = self.chats.panes().filter_map(thread).collect();
        threads.sort();
        threads.dedup();
        let wanted = (threads, sequence);
        if self.library.rail.seen.as_ref() == Some(&wanted) {
            return;
        }
        let threads = wanted.0.clone();
        self.library.rail.seen = Some(wanted);
        let known: HashMap<_, _> = self
            .library
            .rail
            .by_thread
            .values()
            .flat_map(|loaded| loaded.thumbs.clone())
            .collect();
        let read = cx.background_executor().spawn(async move {
            threads
                .into_iter()
                .map(|thread| {
                    let filter = Filter {
                        session: Some(thread.clone()),
                        ..Filter::default()
                    };
                    Ok((thread, model::read(&path, &filter, READ, &known)?))
                })
                .collect::<Result<HashMap<_, _>, Error>>()
        });
        self.library.rail.load = Some(cx.spawn(async move |this, cx| {
            let loaded = read.await;
            let _ = this.update(cx, |this, cx| {
                this.library.rail.load = None;
                match loaded {
                    Ok(loaded) => this.library.rail.by_thread = loaded,
                    // Tried again when the library changes.
                    Err(error) => tracing::debug!(%error, "a chat's library was not read"),
                }
                cx.notify();
            });
        }));
    }

    /// The Library, showing only what `thread` sent.
    pub(crate) fn open_chat_library(
        &mut self,
        thread: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_activity_panel(ActivityPanel::Library, window, cx);
        self.ensure_library_page(cx);
        self.filter_library(cx, |filter| {
            *filter = Filter {
                session: Some(thread),
                ..Filter::default()
            };
        });
    }
}

/// The items drawn as pictures, and those drawn as lines.
pub(crate) fn split(items: &[Item]) -> (Vec<&Item>, Vec<&Item>) {
    let (pictures, lines): (Vec<&Item>, Vec<&Item>) =
        items.iter().partition(|item| item.kind == Kind::Media);
    (
        pictures.into_iter().take(PICTURES).collect(),
        lines.into_iter().take(LINES).collect(),
    )
}
