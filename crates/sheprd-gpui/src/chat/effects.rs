//! Message effects an agent asks for, as a phone's messages have: a bubble
//! effect plays on the Markdown between `:::slam` and `:::`, and a pane
//! effect, asked for by a `::confetti` line, fills the chat's own pane for a
//! few seconds and no more. Only an agent's reply plays one.
//!
//! An effect plays once, as its message arrives. A transcript the chat
//! loads, opens again, or receives again on reconnecting shows each message
//! as it ends, with a link that plays its effect again. With the system's
//! reduce motion on, every effect is drawn at rest, and invisible ink still
//! hides its text until the pointer is over it.

use super::{
    prepared::{Body, Part},
    rich::Fence,
};
use crate::i18n::fl;
use gpui::{Bounds, Pixels};
use sheprd_chat_protocol::{
    EntryId,
    directive::{self, Opening},
    next_step::next_line,
};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    rc::Rc,
    time::{Duration, Instant},
};

mod pose;
pub(crate) mod scene;

pub(crate) use pose::{Pose, Poses};

pub(crate) use sheprd_chat_protocol::directive::{Bubble, Screen};

/// Declares how each effect shows: the label its replay link shows, and how
/// long it plays. Its name and how a reply asks for it are
/// [`sheprd_chat_protocol::directive`]'s.
macro_rules! looks {
    ($kind:ident { $($variant:ident = $label:literal, $millis:literal;)+ }) => {
        impl Look for $kind {
            fn label(self) -> String {
                match self {
                    $($kind::$variant => fl!($label),)+
                }
            }

            fn length(self) -> Duration {
                match self {
                    $($kind::$variant => Duration::from_millis($millis),)+
                }
            }
        }
    };
}

/// How an effect shows in the chat.
pub(crate) trait Look: Copy {
    /// The label its replay link shows.
    fn label(self) -> String;
    /// How long the effect plays, before any slow motion.
    fn length(self) -> Duration;
}

looks! {
    Bubble {
        // keep-sorted start
        Gentle = "chat-effects-gentle", 2200;
        Ink = "chat-effects-ink", 4000;
        Loud = "chat-effects-loud", 1600;
        Slam = "chat-effects-slam", 900;
        // keep-sorted end
    }
}

looks! {
    Screen {
        // keep-sorted start
        Balloons = "chat-effects-balloons", 4200;
        Celebration = "chat-effects-celebration", 3400;
        Confetti = "chat-effects-confetti", 3400;
        Echo = "chat-effects-echo", 3800;
        Fireworks = "chat-effects-fireworks", 4000;
        Lasers = "chat-effects-lasers", 3600;
        Love = "chat-effects-love", 3000;
        Spotlight = "chat-effects-spotlight", 3300;
        Wizz = "chat-effects-wizz", 1200;
        Zap = "chat-effects-zap", 4600;
        // keep-sorted end
    }
}

/// The Markdown a bubble that `opening` begins wraps, taken from `lines`
/// up to its end. A bubble still streaming reaches the end of the message,
/// and a `:::` inside a code fence is the code's, not its end.
pub(super) fn bubble_text<'a>(
    opening: Opening<'a>,
    lines: &mut impl Iterator<Item = &'a str>,
) -> String {
    let mut inner = String::new();
    if !opening.text.is_empty() {
        inner.push_str(opening.text);
        inner.push('\n');
    }
    if opening.closed {
        return inner;
    }
    // Text beside the effect's name may open a code fence itself.
    let mut code: Option<Fence<'_>> = Fence::open(opening.text);
    for line in lines {
        match &code {
            Some(fence) if fence.closes(line) => code = None,
            Some(_) => {}
            None => {
                if let Some(end) = directive::bubble_end(line) {
                    inner.push_str(end);
                    break;
                }
                if next_line(line).is_some() {
                    continue;
                }
                // A bubble draws no buttons: a button line reads as its link.
                if let Some(button) = sheprd_chat_protocol::action_button::button_line(line) {
                    inner.push_str(&button.markdown());
                    inner.push('\n');
                    continue;
                }
                code = Fence::open(line);
            }
        }
        inner.push_str(line);
    }
    inner
}

/// The effects a prepared message holds: its bubbles, in order, and its
/// pane effect.
fn found(body: &Body) -> (usize, Option<Screen>) {
    let Body::Message(parts) = body else {
        return (0, None);
    };
    parts
        .iter()
        .fold((0, None), |(bubbles, screen), part| match part {
            Part::Bubble(..) => (bubbles + 1, screen),
            Part::Screen(effect) => (bubbles, screen.or(Some(*effect))),
            _ => (bubbles, screen),
        })
}

/// What the message's text is, in brief, for effects that draw it: its
/// first paragraph's words.
fn gist(body: &Body) -> String {
    let Body::Message(parts) = body else {
        return String::new();
    };
    let text: String = parts
        .iter()
        .filter_map(|part| match part {
            Part::Rich(blocks) | Part::Bubble(_, blocks) => Some(blocks),
            _ => None,
        })
        .flat_map(|blocks| blocks.iter())
        .find_map(|block| match block {
            super::rich::Block::Paragraph { content, .. } => Some(
                content
                    .iter()
                    .filter_map(|part| match part {
                        super::rich::Inline::Text(text, _) => Some(text.as_str()),
                        _ => None,
                    })
                    .collect(),
            ),
            _ => None,
        })
        .unwrap_or_default();
    crate::notifications::safe_text(text.trim(), GIST)
}

/// Characters of a message an effect draws.
const GIST: usize = 48;

/// A pane effect playing.
#[derive(Clone, Debug)]
pub(crate) struct Playing {
    pub(crate) entry: EntryId,
    pub(crate) effect: Screen,
    pub(crate) since: Instant,
    /// The message's words, for the effects that draw them.
    pub(crate) text: String,
}

impl Playing {
    /// How far into the effect `now` is, in seconds, or `None` once it ended.
    pub(crate) fn elapsed(&self, now: Instant) -> Option<f32> {
        // `now` is the motion clock, which slow motion already slows.
        let elapsed = now.saturating_duration_since(self.since);
        (elapsed < self.effect.length()).then_some(elapsed.as_secs_f32())
    }
}

/// The effects of one chat: which messages' effects were met, and which
/// play now.
#[derive(Debug, Default)]
pub(crate) struct Effects {
    disabled: bool,
    /// The revision of each entry last looked at, so a live update looks
    /// only at the entries it changed, wherever they are.
    revisions: HashMap<EntryId, u64>,
    /// Bubbles met in each message, so only a new one plays.
    bubbles: HashMap<EntryId, usize>,
    /// Messages whose pane effect was met.
    screens: HashMap<EntryId, Screen>,
    /// When each bubble last began to play, by message and its order there.
    started: HashMap<(EntryId, usize), Instant>,
    playing: Option<Playing>,
    /// Where the message a spotlight looks for was last drawn, in the
    /// window, while one plays.
    pub(crate) target: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl Effects {
    /// Stop active effects immediately. Keep the seen ledger so enabling effects
    /// again only plays directives that arrive from then on.
    pub(crate) fn set_enabled(&mut self, enabled: bool) -> bool {
        let disabled = !enabled;
        if self.disabled == disabled {
            return false;
        }
        self.disabled = disabled;
        self.started.clear();
        self.playing = None;
        self.target.set(None);
        true
    }

    /// Records effects on historical entries loaded from disk without playing
    /// them or disturbing any effect playing on live messages.
    pub(crate) fn note_history(
        &mut self,
        bodies: impl Fn(EntryId) -> Option<Rc<Body>>,
        keys: &[(EntryId, u64)],
    ) {
        for (entry, revision) in keys {
            if self.revisions.insert(*entry, *revision) == Some(*revision) {
                continue;
            }
            let Some(body) = bodies(*entry) else {
                continue;
            };
            let (bubbles, screen) = found(&body);
            if bubbles > 0 {
                self.bubbles
                    .entry(*entry)
                    .and_modify(|met| *met = (*met).max(bubbles))
                    .or_insert(bubbles);
            }
            if let Some(screen) = screen {
                self.screens.entry(*entry).or_insert(screen);
            }
        }
    }

    /// Meets the effects of the transcript's messages. `history` is a whole
    /// transcript loaded at once, whose effects are only noted; otherwise
    /// the effects new in the entries it changed play. With reduce motion on, the view
    /// draws each at rest.
    pub(crate) fn sync(
        &mut self,
        bodies: impl Fn(EntryId) -> Option<Rc<Body>>,
        keys: &[(EntryId, u64)],
        history: bool,
        now: Instant,
    ) {
        if history {
            self.revisions.clear();
            self.bubbles.clear();
            self.screens.clear();
            self.started.clear();
            self.playing = None;
        }
        let play = !history && !self.disabled;
        for (entry, revision) in keys {
            if self.revisions.insert(*entry, *revision) == Some(*revision) {
                continue;
            }
            let Some(body) = bodies(*entry) else {
                continue;
            };
            // The words an effect draws stream in after its directive.
            if let Some(playing) = self.playing.as_mut()
                && playing.entry == *entry
            {
                playing.text = gist(&body);
            }
            let (bubbles, screen) = found(&body);
            let met = self.bubbles.get(entry).copied().unwrap_or(0);
            if bubbles > met {
                self.bubbles.insert(*entry, bubbles);
                if play {
                    for order in met..bubbles {
                        self.started.insert((*entry, order), now);
                    }
                }
            }
            if let Some(effect) = screen
                && !self.screens.contains_key(entry)
            {
                self.screens.insert(*entry, effect);
                // One at a time: another arriving while one plays is dropped.
                if play && !self.is_playing(now) {
                    self.target.set(None);
                    self.playing = Some(Playing {
                        entry: *entry,
                        effect,
                        since: now,
                        text: gist(&body),
                    });
                }
            }
        }
        self.started
            .retain(|_, since| now.saturating_duration_since(*since) < LONGEST);
        // Every key was noted above, so more noted than shown means the
        // program dropped some: forget them, or a long chat grows forever.
        if self.revisions.len() > keys.len() {
            let live: HashSet<EntryId> = keys.iter().map(|(id, _)| *id).collect();
            self.revisions.retain(|id, _| live.contains(id));
            self.bubbles.retain(|id, _| live.contains(id));
            self.screens.retain(|id, _| live.contains(id));
            self.started.retain(|(id, _), _| live.contains(id));
            if self
                .playing
                .as_ref()
                .is_some_and(|playing| !live.contains(&playing.entry))
            {
                self.playing = None;
                self.target.set(None);
            }
        }
    }

    /// How many messages anything is remembered of.
    #[cfg(test)]
    pub(crate) fn remembered(&self) -> usize {
        let mut ids: HashSet<EntryId> = self.revisions.keys().copied().collect();
        ids.extend(self.bubbles.keys());
        ids.extend(self.screens.keys());
        ids.extend(self.started.keys().map(|(id, _)| *id));
        ids.len()
    }

    /// Plays a message's bubble again, as its replay link asks.
    pub(crate) fn replay_bubble(&mut self, entry: EntryId, order: usize, now: Instant) {
        if !self.disabled {
            self.started.insert((entry, order), now);
        }
    }

    /// Plays a message's pane effect again, in place of one playing.
    pub(crate) fn replay_screen(&mut self, entry: EntryId, body: &Body, now: Instant) {
        if !self.disabled
            && let (_, Some(effect)) = found(body)
        {
            self.target.set(None);
            self.playing = Some(Playing {
                entry,
                effect,
                since: now,
                text: gist(body),
            });
        }
    }

    /// When the message's `order`th bubble began to play, if it may still.
    pub(crate) fn bubble_since(&self, entry: EntryId, order: usize) -> Option<Instant> {
        self.started.get(&(entry, order)).copied()
    }

    /// The pane effect playing at `now`.
    pub(crate) fn playing(&self, now: Instant) -> Option<&Playing> {
        self.playing
            .as_ref()
            .filter(|playing| playing.elapsed(now).is_some())
    }

    fn is_playing(&self, now: Instant) -> bool {
        self.playing(now).is_some()
    }
}

/// Longer than any bubble plays, even slowed, after which its start is
/// forgotten.
const LONGEST: Duration = Duration::from_secs(60);

#[cfg(test)]
mod tests;
