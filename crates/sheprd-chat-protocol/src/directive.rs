//! The directives of an agent's reply that a chat plays or shows rather than
//! prints (`docs/rich-chat.md`, Text size and effects), one line at a time:
//!
//! ```text
//! :::slam
//! Found it: the resize bug was a stale cell width.
//! :::
//!
//! ::confetti
//! ```
//!
//! This is the one definition of their names and of how a line reads, for
//! every Rust reader of a reply: the desktop chat, the terminal view, and a
//! push's text. The phone apps follow the same rule, and the cases in
//! `ios/SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures/chat_directives.json`
//! hold all of them to it. Like [`crate::next_step`], each reader skips code
//! fences itself; this is the rule for one line outside them.
//!
//! Agents do not always write a bubble as its own three lines, so two
//! slips still play: a second effect name picks the effect, as in
//! `:::slam loud`, and the text and its closing `:::` may share the
//! opening's line (`:::loud Rotate the key. :::`) or end the last line of
//! the text (`Rotate the key. :::`).

/// The most bubbles a message plays; later ones show their text without one.
pub const MAX_BUBBLES: usize = 8;

/// Declares a directive's names once: each variant and the name a reply
/// writes for it.
macro_rules! names {
    ($(#[$meta:meta])* $kind:ident { $($variant:ident = $name:literal,)+ }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $kind {
            $($variant,)+
        }

        impl $kind {
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            /// The name a reply writes.
            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)+
                }
            }

            /// The directive a reply's `name` is, exactly as written.
            pub fn named(name: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|kind| kind.name() == name)
            }
        }
    };
}

names! {
    /// An effect on the Markdown it wraps (`:::slam` … `:::`).
    Bubble {
        // keep-sorted start
        Gentle = "gentle",
        Ink = "ink",
        Loud = "loud",
        Slam = "slam",
        // keep-sorted end
    }
}

names! {
    /// An effect over the chat's whole pane (`::confetti`).
    Screen {
        // keep-sorted start
        Balloons = "balloons",
        Celebration = "celebration",
        Confetti = "confetti",
        Echo = "echo",
        Fireworks = "fireworks",
        Lasers = "lasers",
        Love = "love",
        Spotlight = "spotlight",
        Wizz = "wizz",
        Zap = "zap",
        // keep-sorted end
    }
}

names! {
    /// A persistent interaction block (`:::modal Title` … `:::`).
    Interaction {
        // keep-sorted start
        Countdown = "countdown",
        Diff = "diff",
        Drop = "drop",
        Modal = "modal",
        Oauth = "oauth",
        Otp = "otp",
        Progress = "progress",
        Runbook = "runbook",
        Secret = "secret",
        Spotlight = "spotlight",
        Urgent = "urgent",
        // keep-sorted end
    }
}

/// What one line of a reply, outside code, is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Directive<'a> {
    /// `::confetti`: a pane effect.
    Screen(Screen),
    /// `::cue yubikey`: a sound, by the name written, which a reader checks.
    Cue(&'a str),
    /// `:::slam`: a bubble's opening.
    Bubble(Opening<'a>),
    /// `:::modal Title`: an interaction block's opening, with its title.
    Interaction { kind: Interaction, title: &'a str },
    /// `:::`: the end of a block.
    Close,
}

/// A bubble's opening line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opening<'a> {
    pub effect: Bubble,
    /// Text written after the effect's name on the same line, trimmed.
    pub text: &'a str,
    /// Whether the line ends with the bubble's `:::` too, so no line after
    /// it belongs to the bubble.
    pub closed: bool,
}

/// What `line` is when it is a directive: indented by three spaces at most
/// and no tab, as a line indented further is code. `None` for prose, and
/// for a name no reader knows, which stays as written.
pub fn line(line: &str) -> Option<Directive<'_>> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 || trimmed.starts_with('\t') {
        return None;
    }
    let trimmed = trimmed.trim();
    if let Some(block) = trimmed.strip_prefix(":::") {
        if block.is_empty() {
            return Some(Directive::Close);
        }
        let (name, rest) = word(block);
        if let Some(kind) = Interaction::named(name) {
            return Some(Directive::Interaction { kind, title: rest });
        }
        let mut effect = Bubble::named(name)?;
        let mut text = rest;
        let (second, after) = word(text);
        if let Some(chosen) = Bubble::named(second) {
            effect = chosen;
            text = after;
        }
        let (text, closed) = match ends(text) {
            Some(before) => (before, true),
            None => (text, false),
        };
        return Some(Directive::Bubble(Opening {
            effect,
            text,
            closed,
        }));
    }
    let name = trimmed.strip_prefix("::")?;
    if let Some(effect) = Screen::named(name) {
        return Some(Directive::Screen(effect));
    }
    let cue = name.strip_prefix("cue")?;
    (cue.starts_with([' ', '\t']) && !cue.trim().is_empty()).then(|| Directive::Cue(cue.trim()))
}

/// Whether `line` is the bare `:::` that ends an interaction block.
pub fn closes(line: &str) -> bool {
    line.trim() == ":::"
}

/// Where a bubble ends on `line`, a line inside it: `Some("")` for a bare
/// `:::`, the text before it for a line that ends with ` :::`, and `None`
/// for a line the bubble goes on past.
pub fn bubble_end(line: &str) -> Option<&str> {
    if closes(line) {
        return Some("");
    }
    ends(line.trim_end())
}

/// `text` before a closing `:::` that ends it after a space, trimmed.
fn ends(text: &str) -> Option<&str> {
    if text == ":::" {
        return Some("");
    }
    let before = text.strip_suffix(":::")?;
    before.ends_with([' ', '\t']).then(|| before.trim_end())
}

/// `text`'s first word, and the rest of it trimmed.
fn word(text: &str) -> (&str, &str) {
    let text = text.trim_start();
    match text.split_once([' ', '\t']) {
        Some((first, rest)) => (first, rest.trim()),
        None => (text, ""),
    }
}
