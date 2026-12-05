//! A full status bar's overflow. With `[status_bar] overflow = "shelf"`, the
//! least important items leave the bar first and wait behind a "+N" button,
//! whose shelf lists them grouped by what they are about.
//!
//! Which items leave is decided from the widths the last frame drew, so the
//! bar settles one frame after it changes size. An item that left needs a
//! little more room than it took before it comes back, so a bar right at the
//! edge does not flicker between the two.
// i18n: migrated

use crate::i18n::fl;
use gpui::{Bounds, Pixels, px};
use std::{cell::RefCell, rc::Rc};

/// An item the bar may move to the shelf. The model, the mode badges, the
/// version, and the two that shrink to fit by themselves, usage and the
/// connection message, always stay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    DeviceTags,
    Mods,
    Ports,
    SystemLoad,
    Gpu,
    Disk,
    Network,
    Hosts,
    Machines,
    KeepAwake,
    Theme,
    Shortcuts,
    ReportIssue,
}

const COUNT: usize = 13;

impl Item {
    /// Every item in the bar's own order, left to right.
    pub(crate) const BAR: [Self; COUNT] = [
        Self::DeviceTags,
        Self::Mods,
        Self::Ports,
        Self::SystemLoad,
        Self::Gpu,
        Self::Disk,
        Self::Network,
        Self::Hosts,
        Self::Machines,
        Self::KeepAwake,
        Self::Theme,
        Self::Shortcuts,
        Self::ReportIssue,
    ];

    /// Most important first: a full bar gives up the last ones first.
    const PRIORITY: [Self; COUNT] = [
        Self::SystemLoad,
        Self::DeviceTags,
        Self::Disk,
        Self::Mods,
        Self::KeepAwake,
        Self::Network,
        Self::Hosts,
        Self::Ports,
        Self::Gpu,
        Self::Machines,
        Self::Theme,
        Self::Shortcuts,
        Self::ReportIssue,
    ];

    /// Whether it comes before the connection message in the bar.
    pub(crate) fn leads(self) -> bool {
        self == Self::DeviceTags
    }

    pub(crate) fn lens(self) -> Lens {
        match self {
            Self::DeviceTags | Self::Mods | Self::Machines => Lens::Agents,
            Self::SystemLoad | Self::Gpu | Self::Disk | Self::KeepAwake => Lens::System,
            Self::Network | Self::Hosts | Self::Ports => Lens::Network,
            Self::Theme | Self::Shortcuts | Self::ReportIssue => Lens::Tools,
        }
    }

    fn bit(self) -> u16 {
        1 << self as u16
    }
}

/// What a group of items is about, which titles it on the shelf.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lens {
    Agents,
    System,
    Network,
    Tools,
}

impl Lens {
    pub(crate) const ALL: [Self; 4] = [Self::Agents, Self::System, Self::Network, Self::Tools];

    pub(crate) fn title(self) -> String {
        match self {
            Self::Agents => fl!("status-bar-lens-agents"),
            Self::System => fl!("status-bar-lens-system"),
            Self::Network => fl!("status-bar-lens-network"),
            Self::Tools => fl!("status-bar-lens-tools"),
        }
    }
}

/// A set of items.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Items(u16);

impl Items {
    pub(crate) fn contains(self, item: Item) -> bool {
        self.0 & item.bit() != 0
    }

    pub(crate) fn insert(&mut self, item: Item) {
        self.0 |= item.bit();
    }

    pub(crate) fn is_empty(self) -> bool {
        self.0 == 0
    }

    fn and(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }
}

impl FromIterator<Item> for Items {
    fn from_iter<I: IntoIterator<Item = Item>>(items: I) -> Self {
        let mut set = Self::default();
        for item in items {
            set.insert(item);
        }
        set
    }
}

/// What one child of the bar is, so its drawn width counts the right way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Slot {
    /// Out of the row, such as a probe: it takes no room.
    Absolute,
    /// Fills the bar, so its bounds are the bar's.
    Frame,
    /// Always stays, taking the width it drew.
    Fixed,
    /// Shrinks to fit by itself, such as usage or the connection message,
    /// but keeps at least this much.
    Elastic(Pixels),
    Item(Item),
    /// The "+N" button.
    Chip,
}

/// What the "+N" button takes before it has been drawn once.
const CHIP_GUESS: Pixels = px(48.);
/// The extra room an item that left needs before it comes back.
const RETURN_SLACK: Pixels = px(24.);

/// How the bar spaces its children.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Spacing {
    pub gap: Pixels,
    pub padding: Pixels,
}

/// What the last frame measured, and which items it sent to the shelf.
#[derive(Debug, Default)]
struct Fit {
    widths: [Option<Pixels>; COUNT],
    chip: Option<Pixels>,
    hidden: Items,
    open: bool,
}

impl Fit {
    /// Records a frame's widths and chooses again; true when the choice
    /// changed and the bar has to be drawn again.
    fn measure(
        &mut self,
        slots: &[Slot],
        bounds: &[Bounds<Pixels>],
        present: Items,
        spacing: Spacing,
    ) -> bool {
        let mut frame = None;
        let mut fixed = px(0.);
        let mut fixed_count = 0usize;
        for (slot, bounds) in slots.iter().zip(bounds) {
            let width = bounds.size.width;
            match slot {
                Slot::Absolute => {}
                Slot::Frame => frame = Some(width),
                Slot::Fixed => {
                    fixed += width;
                    fixed_count += 1;
                }
                Slot::Elastic(least) => {
                    fixed += *least;
                    fixed_count += 1;
                }
                Slot::Item(item) => self.widths[*item as usize] = Some(width),
                Slot::Chip => self.chip = Some(width),
            }
        }
        let Some(frame) = frame else {
            return false;
        };
        let room = frame - spacing.padding * 2. - fixed - spacing.gap * fixed_count as f32;
        let widths: Vec<(Item, Pixels)> = Item::PRIORITY
            .into_iter()
            .filter(|item| present.contains(*item))
            .map(|item| (item, self.widths[item as usize].unwrap_or_default()))
            .collect();
        let hidden = choose(
            &widths,
            room,
            self.chip.unwrap_or(CHIP_GUESS),
            spacing.gap,
            self.hidden.and(present),
        );
        if hidden == self.hidden {
            return false;
        }
        self.hidden = hidden;
        if hidden.is_empty() {
            self.open = false;
        }
        true
    }
}

/// Which items leave a bar with `room` for them: none while all fit, else
/// the least important, keeping the most important ones that fit beside the
/// "+N" button. `widths` is in priority order; items in `before` had left
/// and need [`RETURN_SLACK`] more to come back.
fn choose(
    widths: &[(Item, Pixels)],
    room: Pixels,
    chip: Pixels,
    gap: Pixels,
    before: Items,
) -> Items {
    let cost = |item: Item, width: Pixels| {
        width
            + gap
            + if before.contains(item) {
                RETURN_SLACK
            } else {
                px(0.)
            }
    };
    let all = widths
        .iter()
        .fold(px(0.), |sum, &(item, width)| sum + cost(item, width));
    if all <= room {
        return Items::default();
    }
    let room = room - chip - gap;
    let mut used = px(0.);
    let mut hidden = Items::default();
    for &(item, width) in widths {
        let need = cost(item, width);
        if hidden.is_empty() && used + need <= room {
            used += need;
        } else {
            hidden.insert(item);
        }
    }
    hidden
}

/// The window's overflow state: what the bar last measured, and whether the
/// shelf is open. Shared with the bar's measuring callback.
#[derive(Debug, Default)]
pub(crate) struct Overflow(Rc<RefCell<Fit>>);

impl Overflow {
    /// The items the bar sent to the shelf, of those `present`.
    pub(crate) fn hidden(&self, present: Items) -> Items {
        self.0.borrow().hidden.and(present)
    }

    pub(crate) fn is_open(&self) -> bool {
        self.0.borrow().open
    }

    pub(crate) fn set_open(&self, open: bool) {
        self.0.borrow_mut().open = open;
    }

    /// A callback for the hidden row that lays out the shelved `items`
    /// while the shelf is closed, so their widths stay current when a
    /// setting or their content changes and they can come back.
    pub(crate) fn prober(
        &self,
        items: Vec<Item>,
    ) -> impl Fn(Vec<Bounds<Pixels>>, &mut gpui::Window, &mut gpui::App) + 'static {
        let fit = self.0.clone();
        move |bounds, _, _| {
            let mut fit = fit.borrow_mut();
            for (item, bounds) in items.iter().zip(bounds) {
                fit.widths[*item as usize] = Some(bounds.size.width);
            }
        }
    }

    /// A callback for the bar's children: records their widths and, when
    /// the choice of items changes, draws the window again.
    pub(crate) fn measurer(
        &self,
        slots: Vec<Slot>,
        present: Items,
        spacing: Spacing,
    ) -> impl Fn(Vec<Bounds<Pixels>>, &mut gpui::Window, &mut gpui::App) + 'static {
        let fit = self.0.clone();
        move |bounds, window, _| {
            let changed = fit.borrow_mut().measure(&slots, &bounds, present, spacing);
            if changed {
                window.request_animation_frame();
            }
        }
    }
}

#[cfg(test)]
mod tests;
