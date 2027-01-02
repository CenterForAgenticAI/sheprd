//! The turns of a chat for a host's layout, which draws them as a ruler in
//! the chat's left gutter (Moonframe's revision timeline): one tick for the
//! conversation's first prompt plus each personal prompt after it, what was
//! typed on its card, and a click that scrolls the conversation back to that
//! prompt.
//!
//! Where the gutter is comes from layout, not from the pane's place: each
//! chat drawn while a host lays out the window records its entries' box and
//! the row at their top as it paints ([`SheprdWindow::chat_turns_probe`]),
//! and a sweep after every chat drops the ones not drawn this frame. Either
//! notifies the window when what it recorded changed, so the host follows a
//! resize, a scroll, or a chat going away in the next frame.

mod history;
mod ruler;
use crate::chat::chats::ChatPane;
use crate::{SheprdWindow, i18n::fl, notifications::safe_text};
use gpui::{Bounds, Context, IntoElement, Pixels, Point, Styled as _, canvas};
use serde_json::{Value, json};
use sheprd_chat_protocol::{Entry, EntryId, OutlineGap, OutlineTurn};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
};

/// The least gutter a host's ruler gets: the reading column narrows to
/// leave it, so the ruler always shows, its ticks smaller while the gutter is
/// this narrow.
pub(crate) const MIN_GUTTER: f32 = 32.;
/// The most characters of a prompt on the card.
const MAX_CHARS: usize = 240;
/// Kept under the 512 bytes the timeline takes in a label or summary.
const MAX_BYTES: usize = 480;
/// The most ticks the ruler takes: the first prompt's, then the newest, so
/// what a host is sent leaves room for the rest of the window.
const MAX_TURNS: usize = 1_000;
/// Points between ticks: a tight stack, as Moonframe's gallery draws the rail.
const SPACING: f32 = 14.;
/// The least points between ticks as a long chat packs them closer: any less
/// and a tick is too thin to point at.
const MIN_SPACING: f32 = 6.;
/// The most of the gutter's height the stack takes, however many ticks.
const MAX_SHARE: f32 = 0.6;
/// The room the timeline keeps above and below its ticks.
const MARGINS: f32 = 40.;
/// The least height the stack of ticks gets.
const MIN_HEIGHT: f32 = 96.;
/// Lines of prompt on the card under the pointer.
const CARD_LINES: u8 = 8;
/// The card's width, over the conversation where the gutter is narrower: wide
/// enough for [`MAX_CHARS`] of any script in [`CARD_LINES`].
const CARD_WIDTH: u16 = 320;
/// The height of the timeline's own box, at least: its card stays inside, and
/// takes 34 points and 17 for each line, with 4 kept free above and below.
const CARD_HEIGHT: f32 = 42. + 17. * CARD_LINES as f32;

/// Where each chat drawn last laid out its entries, by pane.
#[derive(Debug, Default)]
pub(crate) struct Spots {
    history: Option<Rc<history::History>>,
    /// Bumped by every frame of the window, so the sweep knows what this
    /// frame drew.
    frame: Cell<u64>,
    /// The window's own origin, which the host's `main` region starts at.
    origin: Rc<Cell<Point<Pixels>>>,
    spots: Rc<RefCell<BTreeMap<String, Spot>>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    /// The entries' box, in window coordinates.
    area: Bounds<Pixels>,
    frame: u64,
    /// The row at the entries' top.
    top: usize,
}

/// One prompt, as its tick and card show it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Turn {
    pub(crate) entry: EntryId,
    /// Its place among the entries, which the list's rows share; none while
    /// its entry is not loaded.
    pub(crate) index: Option<usize>,
    pub(crate) label: String,
    /// Its place among the person's prompts, from 1 (0 for a non-personal
    /// first prompt or a hidden-prompts marker).
    pub(crate) number: usize,
    /// Whether the person sent this prompt. Only the conversation's first
    /// prompt is kept when someone else or an automation sent it.
    pub(crate) personal: bool,
    /// Not a prompt but the marker for those between the first and the next
    /// shown.
    pub(crate) hidden: Option<Hidden>,
}

/// The prompts a ruler leaves out after the first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Hidden {
    /// How many, when that is known.
    pub(crate) prompts: Option<usize>,
    /// Whether the oldest are deleted.
    pub(crate) deleted: bool,
}

/// What [`SheprdWindow::hosted_chat_turns`] is built from, cheap to compare
/// on every notification.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TurnsStamp {
    interactive: bool,
    area: Bounds<Pixels>,
    following: bool,
    origin: Point<Pixels>,
    outline: (u64, bool),
    briefs: Vec<EntryId>,
    pane: String,
    revision: (usize, Option<(EntryId, u64)>),
    seeking: Option<EntryId>,
    top: usize,
    width: u16,
}

/// `text` as a card shows it, within what the timeline takes, ending with an
/// ellipsis when some was left out.
fn line(text: &str) -> String {
    let mut line = safe_text(text, MAX_CHARS);
    let long = text.chars().nth(MAX_CHARS).is_some();
    if long || line.len() > MAX_BYTES {
        if long {
            line.pop();
        }
        line.truncate(line.floor_char_boundary(MAX_BYTES - '…'.len_utf8()));
        line.push('…');
    }
    line
}

pub(crate) fn chat_turns(chat: &ChatPane) -> (Vec<Turn>, usize) {
    let transcript = chat.session.transcript();
    let entries = &transcript.entries;
    let outline = chat.session.outline();
    let loaded = outline.loaded(transcript, entries);
    turns(
        chat.session.older_prompts().chain(&loaded),
        entries,
        outline.gap(entries),
        chat.session.prompts_known(),
    )
}

/// The ticks of the conversation's first prompt (once known) plus every
/// personal prompt after it, and how many personal prompts there are in all.
fn turns<'a>(
    prompts: impl Iterator<Item = &'a OutlineTurn>,
    entries: &[Entry],
    gap: Option<OutlineGap>,
    first_known: bool,
) -> (Vec<Turn>, usize) {
    let mut prompts = prompts.peekable();
    let Some(first) = prompts.next() else {
        return (Vec::new(), 0);
    };
    let gap = gap.filter(|gap| first.id == gap.after);
    let first_personal = first.is_personal();
    let keep_first = first_personal || first_known;
    let mut kept = Vec::new();
    if keep_first {
        kept.push(first);
    }
    kept.extend(prompts.filter(|turn| turn.is_personal()));
    let missing = gap.map_or(0, |gap| gap.unnamed + gap.deleted.unwrap_or(0));
    let skipped = kept.len().saturating_sub(MAX_TURNS);
    let row = |id: EntryId| entries.binary_search_by_key(&id, |entry| entry.id).ok();
    let prefix = usize::from(gap.is_none() || keep_first);
    let personal_offset = usize::from(!keep_first || first_personal);
    let mut turns: Vec<Turn> = kept
        .iter()
        .enumerate()
        .filter(|(at, _)| *at < prefix || *at >= prefix + skipped)
        .map(|(at, turn)| {
            let personal = first_personal || !keep_first || at > 0;
            Turn {
                entry: turn.id,
                index: row(turn.id),
                label: line(&turn.label),
                number: if keep_first && at == 0 {
                    usize::from(first_personal)
                } else {
                    at + personal_offset + missing
                },
                personal,
                hidden: None,
            }
        })
        .collect();
    if skipped > 0 || gap.is_some() {
        let (entry, index) = if skipped > 0 {
            // It goes to the newest left out, and is read from the oldest on.
            (kept[prefix + skipped - 1].id, row(kept[prefix].id))
        } else {
            // Nothing is left to read there once the first prompt is loaded.
            let first = first.id;
            (
                EntryId(first.0.saturating_add(1)),
                row(first).map(|_| usize::MAX),
            )
        };
        turns.insert(
            prefix,
            Turn {
                entry,
                index,
                label: String::new(),
                number: 0,
                personal: false,
                hidden: Some(Hidden {
                    prompts: gap
                        .is_none_or(|gap| gap.deleted.is_some())
                        .then_some(skipped + missing),
                    deleted: gap.is_some_and(|gap| gap.deleted != Some(0)),
                }),
            },
        );
    }
    let non_personal_head = usize::from(keep_first && !first_personal);
    (turns, kept.len() - non_personal_head + missing)
}

/// Whether the conversation's actual first prompt is known and was sent by
/// someone else or an automation rather than the person.
fn first_prompt_automated(chat: &ChatPane) -> bool {
    if !chat.session.prompts_known() {
        return false;
    }
    if let Some(first) = chat.session.older_prompts().next() {
        return !first.is_personal();
    }
    let transcript = chat.session.transcript();
    let Some(first) = transcript
        .entries
        .iter()
        .find(|entry| matches!(entry.kind, sheprd_chat_protocol::EntryKind::User { .. }))
    else {
        return false;
    };
    let turns = chat
        .session
        .outline()
        .loaded(transcript, std::slice::from_ref(first));
    turns.first().is_some_and(|turn| !turn.is_personal())
}

/// The marker's entry for the timeline: one with a `day`, so its tick is
/// longer than those around it.
pub(crate) fn marker(id: &str, hidden: Hidden) -> Value {
    json!({
        "id": id,
        "day": "…",
        "label": match hidden.prompts {
            Some(count) => fl!("chat-history-hidden", count = count),
            None => fl!("chat-history-hidden-some"),
        },
        "summary": hidden
            .deleted
            .then(|| fl!("chat-history-hidden-deleted")),
    })
}

/// The turn being read: the last while the list follows its end, else the
/// one whose prompt is at or above the top row.
pub(crate) fn reading(turns: &[Turn], top: usize, following: bool) -> Option<&Turn> {
    if following {
        return turns.last();
    }
    turns
        .iter()
        .rev()
        // One not loaded is above every row.
        .find(|turn| turn.index.is_none_or(|index| index <= top))
        .or_else(|| turns.first())
}

/// Where a ruler's ticks go in its gutter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Stack {
    /// Below the gutter's own top.
    top: f32,
    height: f32,
    /// Points between ticks.
    spacing: f32,
}

/// The stack of `count` ticks centered in a gutter `height` tall, never
/// shorter than [`MIN_HEIGHT`] nor taller than [`MAX_SHARE`] of the gutter:
/// more ticks sit closer together, down to [`MIN_SPACING`], and past that
/// the timeline scrolls.
pub(crate) fn stack(count: usize, height: f32) -> Stack {
    let most = (height * MAX_SHARE).floor().max(MIN_HEIGHT).min(height);
    centered_stack(count, height, most)
}

fn centered_stack(count: usize, height: f32, most: f32) -> Stack {
    // Quarter points are exact, so rounding never costs the last tick.
    let fitting = ((most - MARGINS) / count.max(1) as f32 * 4.).floor() / 4.;
    let spacing = fitting.clamp(MIN_SPACING, SPACING);
    let wanted = (count as f32 * spacing + MARGINS)
        .ceil()
        .max(MIN_HEIGHT)
        .min(most);
    Stack {
        top: (height - wanted) / 2.,
        height: wanted,
        spacing,
    }
}

/// The timeline's box around a stack: its top, its height, and the room it
/// keeps above and below the ticks, which stay where the stack puts them.
fn card_box(stack: Stack, available: f32) -> (f32, f32, f32) {
    let ticks = stack.height.floor();
    let height = ticks.max(CARD_HEIGHT.min(available.floor()));
    let inset = (height - ticks + MARGINS) / 2.;
    (stack.top - (height - ticks) / 2., height, inset)
}

/// Moonframe spreads the remaining ticks over the whole box after the
/// provider trims prompts. Recenter them inside the original box, which
/// already accounts for the gutter's maximum share.
#[cfg(feature = "moonframe")]
pub(crate) fn refit_timeline(turns: &mut serde_json::Map<String, Value>, count: usize) {
    let Some(top) = turns.get("top").and_then(Value::as_f64) else {
        return;
    };
    let Some(height) = turns.get("height").and_then(Value::as_f64) else {
        return;
    };
    let available = height as f32;
    let stack = centered_stack(count, available, available);
    let (offset, height, inset) = card_box(stack, available);
    turns.insert("top".into(), (top + f64::from(offset)).into());
    turns.insert("height".into(), height.into());
    turns.insert("inset".into(), inset.into());
    turns.insert("spacing".into(), stack.spacing.into());
}

/// The gutter left of a reading column at most `max_width` wide (0: no
/// limit), centered in entries `width` wide, which leaves a ruler at least
/// [`MIN_GUTTER`] on either side.
pub(crate) fn gutter(width: f32, max_width: u16) -> f32 {
    if max_width == 0 {
        return MIN_GUTTER;
    }
    ((width - f32::from(max_width)) / 2.).max(MIN_GUTTER)
}

impl Spots {
    /// A new frame of the window starts.
    pub(crate) fn next_frame(&self) {
        self.frame.set(self.frame.get().wrapping_add(1));
    }

    fn get(&self, pane: &str) -> Option<Spot> {
        self.spots.borrow().get(pane).copied()
    }

    /// The panes drawn last, in their order.
    pub(crate) fn panes(&self) -> Vec<String> {
        self.spots.borrow().keys().cloned().collect()
    }
}

impl SheprdWindow {
    /// Whether chats leave a gutter for the ruler: a host's layout draws it
    /// with Moonframe's tools on.
    pub(crate) fn chat_ruler(&self) -> bool {
        self.hosted && self.config.features.moonframe_tools
    }

    /// Records where `chat`'s entries are as they paint, for a host's layout.
    pub(super) fn chat_turns_probe(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        if !self.hosted {
            return None;
        }
        let spots = self.chat_turns.spots.clone();
        let frame = self.chat_turns.frame.get();
        let pane = chat.target.pane_id.clone();
        let list = chat.list.clone();
        let view = cx.entity().downgrade();
        Some(
            canvas(
                move |area, _, cx| {
                    let spot = Spot {
                        area,
                        frame,
                        top: list.logical_scroll_top().item_ix,
                    };
                    let old = spots.borrow_mut().insert(pane, spot);
                    let moved = old.is_none_or(|old| old.area != area || old.top != spot.top);
                    if moved {
                        let _ = view.update(cx, |_, cx| cx.notify());
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        )
    }

    /// After every chat: forgets those this frame did not draw, and records
    /// the window's origin.
    pub(crate) fn chat_turns_sweep(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let spots = self.chat_turns.spots.clone();
        let origin = self.chat_turns.origin.clone();
        let frame = self.chat_turns.frame.get();
        let view = cx.entity().downgrade();
        canvas(
            move |bounds, _, cx| {
                let before = spots.borrow().len();
                spots.borrow_mut().retain(|_, spot| spot.frame == frame);
                let moved = origin.replace(bounds.origin) != bounds.origin;
                if moved || spots.borrow().len() != before {
                    let _ = view.update(cx, |_, cx| cx.notify());
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    /// The chat whose turns a host shows: Herdr's focused pane when it is a
    /// chat on screen, else the first on screen.
    fn turns_pane(&self) -> Option<(String, Spot, &ChatPane)> {
        let focused = self
            .live
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.focused_pane_id.clone());
        let panes = self.chat_turns.panes();
        let pane = focused
            .filter(|pane| panes.contains(pane))
            .or_else(|| panes.into_iter().next())?;
        let spot = self.chat_turns.get(&pane)?;
        let chat = self.chats.pane(&pane).filter(|_| self.chats.shown(&pane))?;
        Some((pane, spot, chat))
    }

    /// Whether [`Self::hosted_chat_turns`] may have changed.
    pub(crate) fn hosted_chat_turns_stamp(&self) -> Option<TurnsStamp> {
        let (pane, spot, chat) = self.turns_pane()?;
        Some(TurnsStamp {
            interactive: self.has_turn_history(chat) || first_prompt_automated(chat),
            area: spot.area,
            following: chat.glide.following(),
            origin: self.chat_turns.origin.get(),
            outline: (
                chat.session.outline().revision(),
                chat.session.prompts_known(),
            ),
            pane,
            briefs: chat
                .session
                .transcript()
                .briefs
                .iter()
                .map(|brief| brief.entry)
                .collect(),
            revision: chat.revision(),
            seeking: chat.seeking(),
            top: spot.top,
            width: self.config.chat.max_width,
        })
    }

    /// The ruler for a host's layout: where it goes, in the `main` region's
    /// coordinates, and the turns. Null while chats leave no gutter for it,
    /// no chat shows, or no prompt has been sent yet.
    pub(crate) fn hosted_chat_turns(&self) -> Value {
        if !self.chat_ruler() {
            return Value::Null;
        }
        let Some((pane, spot, chat)) = self.turns_pane() else {
            return Value::Null;
        };
        let width = gutter(f32::from(spot.area.size.width), self.config.chat.max_width);
        let (turns, total) = chat_turns(chat);
        if turns.is_empty() {
            return Value::Null;
        }
        let selected = chat
            .seeking()
            .or_else(|| reading(&turns, spot.top, chat.glide.following()).map(|turn| turn.entry));
        // Not until the total is the conversation's own.
        let hidden = turns.iter().find_map(|turn| turn.hidden);
        let counted = hidden.is_none_or(|hidden| hidden.prompts.is_some());
        let numbered = total > 1 && counted && chat.session.prompts_known();
        let interactive =
            self.has_turn_history(chat) || turns.first().is_some_and(|turn| !turn.personal);
        let origin = self.chat_turns.origin.get();
        let available = f32::from(spot.area.size.height);
        let stack = stack(turns.len(), available);
        let (top, height, inset) = card_box(stack, available);
        let entries: Vec<Value> = turns
            .iter()
            .map(|turn| {
                if let Some(hidden) = turn.hidden {
                    return marker(&turn.entry.0.to_string(), hidden);
                }
                // The card draws one line of label and several of summary,
                // so the prompt goes in the summary to be read whole. It takes
                // no empty text: a prompt with no words gets a mark.
                let prompt = if turn.label.is_empty() {
                    "…"
                } else {
                    turn.label.as_str()
                };
                json!({
                    "id": turn.entry.0.to_string(),
                    "label": if !turn.personal {
                        fl!("chat-first-prompt-automated")
                    } else if numbered {
                        format!("{}/{total}", turn.number)
                    } else {
                        fl!("chat-you")
                    },
                    "summary": prompt,
                })
            })
            .collect();
        json!({
            "pane": pane,
            "interactive": interactive,
            "left": f32::from(spot.area.origin.x - origin.x),
            "top": (f32::from(spot.area.origin.y - origin.y) + top).floor(),
            "width": width.floor(),
            "height": height,
            "inset": inset,
            "lines": CARD_LINES,
            "card_width": CARD_WIDTH,
            "spacing": stack.spacing,
            "selected": selected.map(|entry| entry.0.to_string()),
            "total": counted.then_some(total),
            "deleted": hidden.is_some_and(|hidden| hidden.deleted),
            "entries": entries,
        })
    }

    /// Scrolls `pane`'s conversation to the prompt `entry`, if it still has
    /// it, paging back to it first when it is not loaded.
    pub(crate) fn go_to_chat_turn(&mut self, pane: &str, entry: u64, cx: &mut Context<Self>) {
        let Some(chat) = self.chats.pane(pane) else {
            return;
        };
        let (turns, _) = chat_turns(chat);
        // The marker of deleted prompts goes to the first one after them.
        let entry = turns
            .iter()
            .position(|turn| turn.hidden.is_some() && turn.entry == EntryId(entry))
            .filter(|_| {
                !chat.session.outline().contains(EntryId(entry))
                    && chat.session.transcript().entry(EntryId(entry)).is_none()
            })
            .and_then(|marker| turns.get(marker + 1))
            .map_or(EntryId(entry), |next| next.entry);
        let index = chat
            .session
            .transcript()
            .entries
            .iter()
            .position(|candidate| candidate.id == entry);
        if let Some(index) = index {
            if let Some(chat) = self.chats.pane_mut(pane) {
                chat.reveal(index);
            }
            self.go_to_chat_prompt(pane, index, cx);
        } else if let Some(chat) = self.chats.pane_mut(pane)
            && chat.seek(entry)
        {
            self.redraw_terminal(cx);
            cx.notify();
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
