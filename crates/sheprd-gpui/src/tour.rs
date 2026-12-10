//! The welcome tour: a deck of chapters that says what the app does, shown
//! once on a first run and replayable from the Help menu, the palette's Take
//! the Tour, and `sheprd ui tour`. A chapter whose feature lives in a part of
//! the window can point at it: Show me dims all but that part and says what
//! it holds, then the deck comes back at the next chapter.
//!
//! The tour only reads the window: it starts nothing, changes no setting, and
//! asks the daemon for nothing. Whether it was offered is the app's own state,
//! kept beside the other one-time offers, never on a daemon.
// i18n: migrated
use crate::{motion, state_file};
use gpui::{App, Bounds, FocusHandle, Global, Pixels, ScrollHandle, Task, point, px, size};
use serde::{Deserialize, Serialize};
pub(crate) use sheprd_control_protocol::TourChapter as Chapter;
use std::{cell::Cell, path::PathBuf, rc::Rc};

mod content;
#[cfg(feature = "integration-test")]
pub(crate) mod native;
mod render;

pub(crate) use content::Text;
pub(crate) use render::{probe, probe_union};

/// A part of the window a chapter can point at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Spot {
    /// The column of section icons at the window's leading edge.
    ActivityBar,
    /// The workspaces and their worktrees beside the activity bar.
    Sidebar,
    /// The tab row over the terminals, with its new tab and chat buttons.
    Tabs,
    /// The bar at the foot of the terminals.
    StatusBar,
}

impl Spot {
    /// The part of the window `chapter` points at, if any.
    pub(crate) fn of(chapter: Chapter) -> Option<Self> {
        match chapter {
            Chapter::Workspaces => Some(Self::Sidebar),
            Chapter::Chats => Some(Self::Tabs),
            Chapter::PullRequests => Some(Self::ActivityBar),
            Chapter::Machines => Some(Self::StatusBar),
            Chapter::Welcome | Chapter::Worktrees | Chapter::Phone | Chapter::MakeItYours => None,
        }
    }
}

/// What the tour shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    /// The deck, open at a chapter.
    Deck(Chapter),
    /// The chapter's part of the window, lit over a dimmed window.
    Spot(Chapter, Spot),
}

impl Stage {
    pub(crate) fn chapter(self) -> Chapter {
        match self {
            Self::Deck(chapter) | Self::Spot(chapter, _) => chapter,
        }
    }
}

/// The window's layout as it was last drawn, which the spotlight cuts its
/// lit area from. Each cell is written by a probe inside the element it
/// names, so the light follows the window as it is actually laid out.
#[derive(Clone, Debug, Default)]
pub(crate) struct Anchors {
    /// The row under the title bar: the left column, then the terminals.
    pub(crate) body: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The terminals' column, from the tab strip to the status bar.
    pub(crate) column: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Every tab strip this frame draws, joined: above or below the groups
    /// as Herdr places them, or none when the strips step aside.
    pub(crate) tabs: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Where the spotlight's bubble was last drawn, for placing it.
    pub(crate) bubble: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The strips the last whole frame drew, which this one reads.
    tabs_drawn: Option<Bounds<Pixels>>,
}

impl Anchors {
    /// Starts a frame: the strips the last one drew are kept to read, and
    /// this one's are measured afresh.
    pub(crate) fn start_frame(&mut self) {
        self.tabs_drawn = self.tabs.take();
    }

    pub(crate) fn tabs_drawn(&self) -> Option<Bounds<Pixels>> {
        self.tabs_drawn
    }
}

/// The parts of the window's chrome that are drawn, besides [`Anchors`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Chrome {
    pub(crate) body: Bounds<Pixels>,
    pub(crate) column: Bounds<Pixels>,
    /// Whether the activity bar leads the left column.
    pub(crate) activity_bar: bool,
    /// Where the tab strips were drawn, if any were.
    pub(crate) tabs: Option<Bounds<Pixels>>,
    /// The status bar's height, when it shows.
    pub(crate) status_bar: Option<f32>,
}

impl Chrome {
    /// Where `spot` is drawn, or `None` when it is hidden or too small to
    /// point at.
    pub(crate) fn area(&self, spot: Spot) -> Option<Bounds<Pixels>> {
        let (body, column) = (self.body, self.column);
        // The left column is the body beside the terminals, on whichever
        // side it leads.
        let leads_left = column.left() > body.left();
        let side = if leads_left {
            Bounds::from_corners(body.origin, point(column.left(), body.bottom()))
        } else {
            Bounds::from_corners(point(column.right(), body.top()), body.bottom_right())
        };
        let bar = px(crate::sidebar::BAR_WIDTH).min(side.size.width);
        let area = match spot {
            Spot::ActivityBar if self.activity_bar => {
                let x = if leads_left {
                    side.left()
                } else {
                    side.right() - bar
                };
                Bounds::new(point(x, side.top()), size(bar, side.size.height))
            }
            Spot::ActivityBar => return None,
            Spot::Sidebar => {
                let bar = if self.activity_bar { bar } else { px(0.) };
                let x = if leads_left {
                    side.left() + bar
                } else {
                    side.left()
                };
                Bounds::new(
                    point(x, side.top()),
                    size(side.size.width - bar, side.size.height),
                )
            }
            Spot::Tabs => self.tabs?,
            Spot::StatusBar => {
                let height = px(self.status_bar?);
                Bounds::new(
                    point(column.left(), column.bottom() - height),
                    size(column.size.width, height),
                )
            }
        };
        (area.size.width >= px(8.) && area.size.height >= px(8.)).then_some(area)
    }
}

/// The tour in one window.
pub(crate) struct Tour {
    stage: Option<Stage>,
    motion: motion::Toggle,
    pub(crate) focus: FocusHandle,
    pub(crate) anchors: Anchors,
    /// Where the chapter's words are scrolled to, back at the top for each
    /// chapter shown, so none opens partway down.
    pub(crate) page: ScrollHandle,
    /// Whether the last frame left the tour behind a menu or an agent's card.
    pub(crate) held: bool,
    /// What held the keyboard when the tour opened, which it gets back.
    pub(crate) return_focus: Option<FocusHandle>,
}

impl Tour {
    pub(crate) fn new(focus: FocusHandle) -> Self {
        Self {
            stage: None,
            motion: motion::Toggle::default(),
            focus,
            anchors: Anchors::default(),
            page: ScrollHandle::new(),
            held: false,
            return_focus: None,
        }
    }

    /// What it shows, including while it fades out.
    pub(crate) fn stage(&self) -> Option<Stage> {
        self.stage
    }

    /// Whether it is open, rather than closed or fading out.
    pub(crate) fn is_open(&self) -> bool {
        self.stage.is_some() && self.motion.is_open()
    }

    /// Opens the deck at `chapter`, or moves an open tour there.
    pub(crate) fn open(&mut self, chapter: Chapter) {
        self.show(chapter);
        self.motion.set(true, motion::now(), false);
    }

    /// Fades the tour out; it stays drawn until it has.
    pub(crate) fn close(&mut self) {
        self.motion.set(false, motion::now(), false);
    }

    /// Drops the tour at once without fading, when another surface already
    /// hides it and holds the window's focus.
    pub(crate) fn drop_hidden(&mut self) {
        self.stage = None;
        self.motion = motion::Toggle::default();
        self.return_focus = None;
    }

    /// How much of it shows, from 0 to 1, and drops a tour done fading.
    pub(crate) fn shown(&mut self) -> f32 {
        let shown = if cfg!(test) {
            if self.motion.is_open() { 1. } else { 0. }
        } else {
            self.motion.shown(motion::now())
        };
        if !self.motion.is_open() && shown <= 0. {
            self.stage = None;
        }
        shown
    }

    pub(crate) fn moving(&self) -> bool {
        self.motion.moving(motion::now())
    }

    /// The chapter after the one shown; past the last, the tour ends.
    pub(crate) fn next(&mut self) {
        let Some(stage) = self.stage.filter(|_| self.motion.is_open()) else {
            return;
        };
        match Chapter::ALL.get(stage.chapter().index() + 1) {
            Some(next) => self.show(*next),
            None => self.close(),
        }
    }

    /// The chapter before the one shown, from the deck or its spotlight.
    pub(crate) fn back(&mut self) {
        let Some(stage) = self.stage.filter(|_| self.motion.is_open()) else {
            return;
        };
        let index = stage.chapter().index();
        let chapter = match stage {
            Stage::Spot(..) => stage.chapter(),
            Stage::Deck(_) => Chapter::ALL[index.saturating_sub(1)],
        };
        self.show(chapter);
    }

    /// Lights the shown chapter's part of the window, when it points at one.
    pub(crate) fn show_me(&mut self) {
        if let Some(Stage::Deck(chapter)) = self.stage.filter(|_| self.motion.is_open())
            && let Some(spot) = Spot::of(chapter)
        {
            self.stage = Some(Stage::Spot(chapter, spot));
            // Each spot's words differ: its bubble is measured afresh.
            self.anchors.bubble.set(None);
        }
    }

    /// Shows the deck at `chapter`, its words scrolled to the top.
    fn show(&mut self, chapter: Chapter) {
        self.stage = Some(Stage::Deck(chapter));
        self.page.set_offset(gpui::Point::default());
    }

    /// Picks a chapter from the deck's list.
    pub(crate) fn go_to(&mut self, chapter: Chapter) {
        if self.is_open() {
            self.show(chapter);
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Saved {
    offered: bool,
}

/// Whether this run should offer the tour on its own: once to everyone who
/// has not seen it, a new install or someone updating from a version
/// without it. Seeing it any way spends the offer.
#[derive(Debug, Default)]
pub(crate) struct Offer {
    ask: bool,
    path: Option<PathBuf>,
}

impl Global for Offer {}

impl Offer {
    /// Called before starting GPUI, as it reads the disk.
    pub(crate) fn load() -> Self {
        crate::preferences::state_dir().map_or_else(Self::default, |dir| Self::at(&dir))
    }

    /// The offer kept in the state directory `dir`: still to be made until
    /// `tour.json` records it was. A file that cannot be read counts as
    /// made, so a broken one never brings the tour back on every launch.
    fn at(dir: &std::path::Path) -> Self {
        let path = dir.join("tour.json");
        let offered = match state_file::read(&path, 4096) {
            Ok(bytes) => bytes.is_some(),
            Err(error) => {
                tracing::warn!(%error, "Cannot read whether the tour was offered");
                true
            }
        };
        Self {
            ask: !offered,
            path: Some(path),
        }
    }

    /// An install that has not been offered the tour, saving at `path`.
    #[cfg(test)]
    pub(crate) fn unasked(path: Option<PathBuf>) -> Self {
        Self { ask: true, path }
    }

    /// Whether the offer is still to be made.
    pub(crate) fn pending(&self) -> bool {
        self.ask
    }

    pub(crate) fn install(self, cx: &mut App) {
        cx.set_global(self);
    }

    /// Whether a window should offer the tour now. Claims the offer, so only
    /// one window shows it, and saves that it was made, off the UI thread.
    pub(crate) fn take(cx: &mut App) -> Option<Task<()>> {
        if !cx.try_global::<Self>().is_some_and(|offer| offer.ask) {
            return None;
        }
        let offer = cx.global_mut::<Self>();
        offer.ask = false;
        let path = offer.path.clone();
        Some(cx.background_executor().spawn(async move {
            if let Some(path) = path
                && let Err(error) = state_file::write(&path, &Saved { offered: true })
            {
                tracing::warn!(%error, "Cannot save that the tour was offered");
            }
        }))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
