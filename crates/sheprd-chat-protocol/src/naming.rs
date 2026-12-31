//! Bounded prompts and names for isolated naming sessions.

use crate::{
    ATTACHED, EntryKind, MAX_ATTACHMENTS, Status, Transcript, TurnEnd, assist, file_markers,
};
use std::borrow::Cow;

/// The longest name kept, in characters; a tab or a phone's title bar
/// shows about this many.
pub const MAX_CHARS: usize = 40;

/// Completed agent round trips before the first automatic space-rename attempt.
pub const AUTO_RENAME_MIN_ROUND_TRIPS: usize = 1;

/// Maximum automatic space-rename attempts when earlier round trips did not yet
/// have enough context to pick a meaningful name.
pub const AUTO_RENAME_MAX_ROUND_TRIPS: usize = 3;

/// The prompt file name under `~/.config/sheprd/chat-prompts/` that overrides
/// [`SPACE_PROMPT`].
pub const SPACE_PROMPT_FILE: &str = "space-name.md";

/// Built-in prompt template for naming a space in the background. Users may
/// replace it with a copy in `~/.config/sheprd/chat-prompts/space-name.md`.
pub const SPACE_PROMPT: &str = include_str!("../prompts/space-name.md");

/// What an isolated agent is asked; the excerpt follows on its input.
/// The limits are spelled out because agents otherwise answer a sentence.
pub const TITLE_PROMPT: &str = "The input is the end of the work in a terminal tab: \
conversations between a person and a coding agent, or what a terminal showed. Reply with a \
short title for it, as a tab would show: 2 to 5 plain words, at most 40 characters, no \
quotes, punctuation, emoji, Markdown, or explanation.";

/// Whether `c` can change how the text around it shows: a control character,
/// a direction override, or a line separator.
pub fn unsafe_char(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200e}' | '\u{200f}' | '\u{061c}' | '\u{2028}' | '\u{2029}')
}

/// The answer without the quotes, emphasis, label, or final period agents
/// add anyway, cut on a word to [`MAX_CHARS`].
pub fn title_from(answer: &str) -> Option<String> {
    const WRAPPING: &[char] = &['"', '\'', '`', '*', '_', '#', '“', '”', '‘', '’', ' ', '.'];
    let answer: String = answer
        .chars()
        .filter(|c| c.is_whitespace() || !unsafe_char(*c))
        .collect();
    let mut title = answer.trim_matches(WRAPPING);
    for label in ["Title:", "title:", "Name:", "name:", "NAME:"] {
        if let Some(rest) = title.strip_prefix(label) {
            title = rest.trim_matches(WRAPPING);
        }
    }
    let mut words = title.split_whitespace();
    let mut kept: String = words.next()?.chars().take(MAX_CHARS).collect();
    for word in words {
        if kept.chars().count() + 1 + word.chars().count() > MAX_CHARS {
            break;
        }
        kept.push(' ');
        kept.push_str(word);
    }
    Some(kept)
}

/// Whether `name` is one Sheprd or Herdr made up for a worktree, such as
/// `green-meadow-a5eb` or `worktree-green-forest-0c5b`: two words and four
/// hex digits at its end.
pub fn generated_workspace(name: &str) -> bool {
    let name = name.rsplit('/').next().unwrap_or(name);
    let mut parts = name.rsplit('-');
    let suffix = parts.next().unwrap_or_default();
    let words = [parts.next(), parts.next()];
    suffix.len() == 4
        && suffix
            .chars()
            .all(|ch| ch.is_ascii_digit() || ('a'..='f').contains(&ch))
        && words.iter().all(|word| {
            word.is_some_and(|word| {
                !word.is_empty() && word.chars().all(|ch| ch.is_ascii_lowercase())
            })
        })
}

/// Whether `label` is the made-up name of the worktree at `folder`, whose
/// folder is called for that same branch. The shape alone proves nothing: a
/// person may type `release-notes-2026`.
pub fn made_up_for(label: &str, folder: &str) -> bool {
    let slug = label.replace('/', "-");
    generated_workspace(label)
        && folder
            .split(['/', '\\'])
            .any(|part| part.eq_ignore_ascii_case(&slug))
}

/// The useful part of a prompt or saved title. Only captions drop the
/// sender from an hc send message. The agent and transcript need that context.
/// A saved title may have been shortened before the closing tag.
pub fn caption(text: &str) -> Option<&str> {
    let text = crate::display::unwrap_paste(text)?;
    let Some(header) = text.trim().strip_prefix("<hc from=\"") else {
        return Some(text);
    };
    let Some((sender, rest)) = header.split_once('"') else {
        return (!header.ends_with('…')).then_some(text);
    };
    if sender.is_empty() || sender.contains(['<', '>', '\n', '\r']) {
        return Some(text);
    }
    // A coordinator can include instructions for replying to it.
    let rest = if let Some(reach) = rest.strip_prefix(" reach=\"") {
        let Some((_, rest)) = reach.split_once('"') else {
            return (!reach.ends_with('…')).then_some(text);
        };
        rest
    } else {
        rest
    };
    let Some(body) = rest.strip_prefix('>') else {
        return Some(text);
    };
    let body = body.strip_suffix("</hc>").unwrap_or(body).trim();
    (!body.is_empty() && body != "…").then_some(body)
}

/// The most of a prompt with files read for a name or excerpt, in bytes: far
/// more than either keeps.
const READ: usize = 64 * 1024;

/// The words of a prompt as the transcript shows it: without the lines at the
/// end naming the `files` it carried, and without those files' markers
/// (`[shot.png]`) between the words. Empty for a prompt of files alone; only
/// the start of a long one. A prompt that carried none is `shown` itself.
///
/// The text and count can come from a peer, so only the names of as many files
/// as a prompt carries are looked for: numbering equal names is not linear.
pub fn without_files(shown: &str, files: usize) -> Cow<'_, str> {
    let typed = assist::typed(shown, files);
    if typed.len() == shown.len() {
        return Cow::Borrowed(shown);
    }
    let mut words = Cow::Borrowed(&typed[..typed.floor_char_boundary(READ)]);
    let names = shown[typed.len()..]
        .lines()
        .filter_map(|line| line.strip_prefix(ATTACHED))
        .take(MAX_ATTACHMENTS);
    for marker in file_markers(names) {
        if !words.contains(&marker) {
            continue;
        }
        let mut parts = words.split(marker.as_str());
        let mut kept = parts.next().unwrap_or_default().to_owned();
        for part in parts {
            // The space before the marker goes with it, unless words would touch.
            if !part.starts_with(char::is_alphanumeric) {
                kept.truncate(kept.trim_end_matches(' ').len());
            }
            kept.push_str(part);
        }
        words = Cow::Owned(kept);
    }
    words
}

/// `prompt` as a one-line title of at most `max` characters, stripping
/// control characters and cutting at a word boundary with an ellipsis when
/// it leaves most of the room used. `None` when `prompt` has no text. A prompt
/// that carried files goes through [`without_files`] first.
pub fn prompt_title(prompt: &str, max: usize) -> Option<String> {
    let text = caption(prompt)?;
    let line = text
        .split_whitespace()
        .map(|word| word.chars().filter(|c| !c.is_control()).collect::<String>())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (!line.is_empty()).then(|| shorten(&line, max))
}

/// `prompt` as a tab or space label, at most [`MAX_CHARS`] characters.
pub fn prompt_label(prompt: &str) -> Option<String> {
    prompt_title(prompt, MAX_CHARS)
}

/// `text` cut to `max` characters with an ellipsis, at the last space when
/// it leaves most of the room used.
pub fn shorten(text: &str, max: usize) -> String {
    const ELLIPSIS: char = '\u{2026}';
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let kept: String = text.chars().take(max.saturating_sub(1)).collect();
    let cut = match kept.rfind(' ') {
        Some(space) if kept[..space].chars().count() >= max / 2 => &kept[..space],
        _ => kept.as_str(),
    };
    let mut short = cut.trim_end().to_owned();
    short.push(ELLIPSIS);
    short
}

/// Outcome of asking a background agent to name a space.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SpaceName {
    /// A usable short name for the space.
    Name(String),
    /// The agent answered `NONE`, indicating the session does not have enough
    /// context yet to choose a meaningful name.
    NotEnoughContext,
    /// The answer was empty or held no usable words.
    Empty,
}

/// Parses a background agent's response to [`SPACE_PROMPT`]. A bare `NONE`
/// (case-insensitive, with any surrounding quotes, punctuation, or `Name:` /
/// `Title:` label stripped) returns [`SpaceName::NotEnoughContext`].
pub fn space_title_from(answer: &str) -> SpaceName {
    match title_from(answer) {
        None => SpaceName::Empty,
        Some(title) if title.eq_ignore_ascii_case("none") => SpaceName::NotEnoughContext,
        Some(title) => SpaceName::Name(title),
    }
}

/// Fills `{{ context }}` in `template` in a single pass so text inside
/// `context` is never expanded as a template. Unknown placeholders stay as
/// written. When `template` omits `{{ context }}` and `context` is non-empty,
/// `context` is appended after a blank line so the agent still reads it.
pub fn render_space_prompt(template: &str, context: &str) -> String {
    const OPEN: &str = "{{";
    const CLOSE: &str = "}}";
    let mut out = String::with_capacity(template.len() + context.len());
    let mut rest = template;
    let mut inserted = false;
    while let Some(start) = rest.find(OPEN) {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + OPEN.len()..];
        if let Some(end) = after_open.find(CLOSE)
            && after_open[..end].trim() == "context"
        {
            out.push_str(context);
            inserted = true;
            rest = &after_open[end + CLOSE.len()..];
            continue;
        }
        out.push_str(OPEN);
        rest = after_open;
    }
    out.push_str(rest);
    if !inserted && !context.is_empty() {
        let trimmed = out.trim_end();
        out.truncate(trimmed.len());
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(context);
    }
    out
}

/// How many completed user-to-agent round trips `transcript` holds.
///
/// An explicit [`EntryKind::Turn`] counts only when it ended with
/// [`TurnEnd::Done`], so cancelled or failed turns do not trigger renames.
/// Observed transcripts that omit turn summaries count each user prompt
/// followed by an agent reply once the next prompt arrives or the chat is idle.
pub fn completed_round_trips(transcript: &Transcript) -> usize {
    let mut count = 0;
    let mut saw_user = false;
    let mut saw_agent = false;
    for entry in &transcript.entries {
        match &entry.kind {
            EntryKind::User { .. } => {
                if saw_user && saw_agent {
                    count += 1;
                }
                saw_user = true;
                saw_agent = false;
            }
            EntryKind::Agent { .. } => {
                if saw_user {
                    saw_agent = true;
                }
            }
            EntryKind::Turn(summary) => {
                if saw_user && summary.end == TurnEnd::Done {
                    count += 1;
                }
                saw_user = false;
                saw_agent = false;
            }
            _ => {}
        }
    }
    if saw_user && saw_agent && transcript.status == Status::Idle && transcript.turn.is_none() {
        count += 1;
    }
    count
}
