//! What one attached terminal shows, built from its backend's updates.

use sheprd_backend::{
    CursorState, Exit, FrameData, KeyReporting, PaneSurfacePatchRow, ScrollMetrics, SurfaceUpdate,
    TerminalNotification, WorkingDirectory,
};
use sheprd_client::{SurfaceImages, protocol::SurfaceGraphicsPlacement};
use std::{collections::BTreeMap, sync::Arc};

/// The pixels of the images a terminal places, shared with the painter and
/// told apart by identity: the worker publishes a new set when it changes.
#[derive(Clone, Debug, Default)]
pub(crate) struct Images(pub(crate) Arc<SurfaceImages>);

impl PartialEq for Images {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Images {}

/// The latest screen of one terminal. The worker applies updates to it and
/// the window takes a copy when it changed; `Arc` keeps that copy cheap and
/// lets the worker patch rows without disturbing a frame being painted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Screen {
    /// Bells rung since the window last took the screen.
    pub(crate) bells: u32,
    /// The latest OSC 52 clipboard write since the window last took the
    /// screen: bounded UTF-8 text the emulator decoded.
    pub(crate) clipboard: Option<String>,
    /// The latest working directory reported via OSC 7.
    pub(crate) cwd: Option<WorkingDirectory>,
    pub(crate) ended: Option<Exit>,
    /// Why the terminal could not be shown, for its tab to say.
    pub(crate) failure: Option<String>,
    pub(crate) frame: Option<Arc<FrameData>>,
    /// Where the terminal's images sit on its screen (kitty graphics).
    pub(crate) graphics: Arc<[SurfaceGraphicsPlacement]>,
    /// Where the view is in its history.
    pub(crate) history: ScrollMetrics,
    /// The pixels those placements name, kept by the worker.
    pub(crate) images: Images,
    /// The key events the program asked for beyond typed text.
    pub(crate) keys: KeyReporting,
    /// Whether the program reads the mouse, so presses go to it.
    pub(crate) mouse_reporting: bool,
    /// The latest OSC 9 / OSC 777 notification since the window last took it.
    pub(crate) notification: Option<TerminalNotification>,
    /// How often the text changed; history points hold for one revision.
    pub(crate) revision: u64,
    pub(crate) title: Option<String>,
    /// Whether each row's line goes on to the next, as the terminal
    /// wrapped it: what lets an address be read across rows.
    pub(crate) wraps: Arc<[bool]>,
}

/// Incremental updates queued by a worker between view polls. Storing whole
/// changed rows by row index keeps memory bounded to one viewport height and
/// lets the view patch its uniquely owned `FrameData` in place without cloning
/// the full cell array on every keystroke.
#[derive(Default)]
pub(crate) struct Pending {
    pub(crate) bells: u32,
    pub(crate) clipboard: Option<String>,
    pub(crate) cursor: Option<Option<CursorState>>,
    pub(crate) cwd: Option<WorkingDirectory>,
    pub(crate) ended: Option<Exit>,
    pub(crate) failure: Option<String>,
    pub(crate) full_frame: Option<FrameData>,
    pub(crate) graphics: Option<Arc<[SurfaceGraphicsPlacement]>>,
    pub(crate) images: Option<Images>,
    pub(crate) keys: Option<KeyReporting>,
    pub(crate) mouse_reporting: Option<bool>,
    pub(crate) notification: Option<TerminalNotification>,
    pub(crate) partial_rows: Vec<PaneSurfacePatchRow>,
    pub(crate) rows: BTreeMap<u16, PaneSurfacePatchRow>,
    pub(crate) scroll: Option<(ScrollMetrics, u64)>,
    pub(crate) title: Option<Option<String>>,
    pub(crate) wraps: Option<Arc<[bool]>>,
}

impl Pending {
    pub(crate) fn is_empty(&self) -> bool {
        self.bells == 0
            && self.clipboard.is_none()
            && self.cursor.is_none()
            && self.cwd.is_none()
            && self.ended.is_none()
            && self.failure.is_none()
            && self.full_frame.is_none()
            && self.graphics.is_none()
            && self.images.is_none()
            && self.keys.is_none()
            && self.mouse_reporting.is_none()
            && self.notification.is_none()
            && self.partial_rows.is_empty()
            && self.rows.is_empty()
            && self.scroll.is_none()
            && self.title.is_none()
            && self.wraps.is_none()
    }

    pub(crate) fn replaces_frame(&self) -> bool {
        self.full_frame.is_some()
    }

    pub(crate) fn touches_frame(&self) -> bool {
        self.full_frame.is_some()
            || !self.rows.is_empty()
            || !self.partial_rows.is_empty()
            || self.cursor.is_some()
    }

    pub(crate) fn apply(&mut self, update: SurfaceUpdate) {
        match update {
            SurfaceUpdate::Bell => self.bells = self.bells.saturating_add(1),
            SurfaceUpdate::Clipboard(text) => self.clipboard = Some(text),
            SurfaceUpdate::Ended(exit) => self.ended = Some(exit),
            SurfaceUpdate::Frame(frame) => {
                self.full_frame = Some(frame);
                self.rows.clear();
                self.partial_rows.clear();
                self.cursor = None;
            }
            SurfaceUpdate::Graphics(scene) => self.graphics = Some(scene.placements.into()),
            SurfaceUpdate::KeyReporting(keys) => self.keys = Some(keys),
            SurfaceUpdate::MouseReporting(reporting) => self.mouse_reporting = Some(reporting),
            SurfaceUpdate::Cwd(path) => self.cwd = Some(path),
            SurfaceUpdate::Notification(note) => self.notification = Some(note),
            // OSC 9;4 / 133 / 7501 / 7577 are produced by `sheprd-terminal`
            // and handled by owning backends (e.g. tmux/rex).
            SurfaceUpdate::ProgramStatus(_)
            | SurfaceUpdate::Progress(_)
            | SurfaceUpdate::Prompt(_)
            | SurfaceUpdate::Resume(_) => {}
            SurfaceUpdate::Rows { cursor, rows } => {
                if let Some(frame) = self.full_frame.as_mut() {
                    patch_rows(frame, rows);
                    frame.cursor = cursor;
                    return;
                }
                for row in rows {
                    if row.x == 0 && self.partial_rows.is_empty() {
                        self.rows.insert(row.y, row);
                    } else {
                        self.partial_rows.push(row);
                    }
                }
                self.cursor = Some(cursor);
            }
            SurfaceUpdate::Scroll { metrics, revision } => {
                self.scroll = Some((metrics, revision));
            }
            SurfaceUpdate::Title(title) => {
                self.title = Some(Some(title).filter(|title| !title.is_empty()));
            }
            SurfaceUpdate::Wraps(wraps) => self.wraps = Some(wraps.into()),
        }
    }
}

fn patch_rows(frame: &mut FrameData, rows: impl IntoIterator<Item = PaneSurfacePatchRow>) {
    let width = usize::from(frame.width);
    for row in rows {
        if row.y >= frame.height {
            continue;
        }
        let start = usize::from(row.y) * width + usize::from(row.x);
        let room = width.saturating_sub(usize::from(row.x));
        for (slot, cell) in frame.cells[start..]
            .iter_mut()
            .zip(row.cells.into_iter().take(room))
        {
            *slot = cell;
        }
    }
}

impl Screen {
    /// The frame's columns and rows, once one is shown.
    pub(crate) fn grid(&self) -> Option<(u16, u16)> {
        self.frame.as_ref().map(|frame| (frame.width, frame.height))
    }

    /// Applies `pending` in place, returning the one-shot bells and clipboard
    /// write it carried so they are delivered once.
    pub(crate) fn apply_pending(&mut self, pending: Pending) -> (u32, Option<String>) {
        if let Some(cwd) = pending.cwd {
            self.cwd = Some(cwd);
        }
        if let Some(ended) = pending.ended {
            self.ended = Some(ended);
        }
        if let Some(failure) = pending.failure {
            self.failure = Some(failure);
        }
        if let Some(frame) = pending.full_frame {
            self.frame = Some(Arc::new(frame));
        } else if (!pending.rows.is_empty()
            || !pending.partial_rows.is_empty()
            || pending.cursor.is_some())
            && let Some(frame) = self.frame.as_mut()
        {
            let frame = Arc::make_mut(frame);
            patch_rows(frame, pending.rows.into_values());
            patch_rows(frame, pending.partial_rows);
            if let Some(cursor) = pending.cursor {
                frame.cursor = cursor;
            }
        }
        if let Some(graphics) = pending.graphics {
            self.graphics = graphics;
        }
        if let Some(images) = pending.images {
            self.images = images;
        }
        if let Some(keys) = pending.keys {
            self.keys = keys;
        }
        if let Some(reporting) = pending.mouse_reporting {
            self.mouse_reporting = reporting;
        }
        if let Some(note) = pending.notification {
            self.notification = Some(note);
        }
        if let Some((metrics, revision)) = pending.scroll {
            self.history = metrics;
            self.revision = revision;
        }
        if let Some(title) = pending.title {
            self.title = title;
        }
        if let Some(wraps) = pending.wraps {
            self.wraps = wraps;
        }
        (pending.bells, pending.clipboard)
    }

    #[cfg(test)]
    pub(crate) fn take(&mut self) -> Self {
        let bells = std::mem::take(&mut self.bells);
        let clipboard = self.clipboard.take();
        Self {
            bells,
            clipboard,
            ..self.clone()
        }
    }

    #[cfg(test)]
    pub(crate) fn apply(&mut self, update: SurfaceUpdate) {
        let mut pending = Pending::default();
        pending.apply(update);
        let (bells, clipboard) = self.apply_pending(pending);
        self.bells = self.bells.saturating_add(bells);
        if clipboard.is_some() {
            self.clipboard = clipboard;
        }
    }
}
