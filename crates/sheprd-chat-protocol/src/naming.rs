//! Asking an agent for a short name for a chat, tab, or workspace, two ways:
//!
//! - Claude run once on its own reads an excerpt ([`TITLE_PROMPT`]) and
//!   answers a title; nothing reaches the chat or terminal named.
//! - The agent working there is asked in its own conversation
//!   ([`ask_prompt`]), and its answer is read back: from a chat's
//!   transcript ([`answer`]), or from a terminal's text ([`marked`]), where
//!   it starts with [`MARK`] so it can be told from everything else shown.
//!
//! No agent can rename what Sheprd keeps, so the client renames it with the
//! answer, after the person has seen it.

use crate::{EntryId, EntryKind, Status, Transcript, TurnEnd};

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

/// What Claude run on its own is asked; the excerpt follows on its input.
/// The limits are spelled out because agents otherwise answer a sentence.
pub const TITLE_PROMPT: &str = "The input is the end of the work in a terminal tab: \
conversations between a person and a coding agent, or what a terminal showed. Reply with a \
short title for it, as a tab would show: 2 to 5 plain words, at most 40 characters, no \
quotes, punctuation, emoji, Markdown, or explanation.";

/// What an agent's answer to [`ask_prompt`] starts with.
pub const MARK: &str = "NAME:";

/// What is being named.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Subject {
    Tab,
    Workspace,
}

impl Subject {
    fn noun(self) -> &'static str {
        match self {
            Self::Tab => "tab",
            Self::Workspace => "workspace",
        }
    }
}

/// What the agent working in `subject`, now named `current`, is asked.
/// `request` sets this ask apart from earlier ones still shown in a
/// terminal ([`terminal_answer`]). The prompt never holds [`MARK`] itself,
/// so its echo is not taken for the answer.
pub fn ask_prompt(subject: Subject, current: &str, request: u64) -> String {
    let noun = subject.noun();
    // A name holding the mark would echo as an answer.
    let current = crate::excerpt::one_line(&current.replace(MARK, ""), MAX_CHARS * 2);
    format!(
        "{} suggest a short name for this {noun}, based on the work in this conversation. \
         It is currently named \"{current}\". Reply with one line only: the word NAME in \
         capitals, a colon, a space, then the name: 2 to 5 plain words, at most {MAX_CHARS} \
         characters, no quotes, punctuation, emoji, or explanation. Do not run tools or \
         change any files.",
        request_tag(request)
    )
}

/// How [`ask_prompt`] starts, at the start of the line a terminal echoes
/// it on, where no wrapping splits it.
fn request_tag(request: u64) -> String {
    format!("Request {request}:")
}

/// The name a terminal's `text` shows in answer to the [`ask_prompt`] of
/// `request`: the last one [`marked`] after that prompt's echo. `None` until
/// the agent has echoed the prompt and answered it.
pub fn terminal_answer(text: &str, request: u64) -> Option<String> {
    let asked = text.rfind(&request_tag(request))?;
    marked(&text[asked..]).pop()
}

/// How the agent answered [`ask_prompt`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Answer {
    Name(String),
    /// The turn ended without one: stopped, refused, failed, or empty.
    NoName,
}

/// The answer to `prompt` in `transcript`, once the turn that answers it has
/// ended; `None` while it is still answering, or when the prompt is not in
/// the transcript (yet). Only a prompt entered after `after`, the
/// transcript's last entry when it was sent, counts, so a retry waits for
/// its own answer behind a busy agent.
pub fn answer(prompt: &str, transcript: &Transcript, after: Option<EntryId>) -> Option<Answer> {
    let asked = transcript.entries.iter().rposition(|entry| {
        after.is_none_or(|after| entry.id > after)
            && matches!(&entry.kind, EntryKind::User { text, .. } if text.trim() == prompt.trim())
    })?;
    let rest = &transcript.entries[asked + 1..];
    let ended = rest
        .iter()
        .position(|entry| matches!(entry.kind, EntryKind::Turn(_)))?;
    let EntryKind::Turn(summary) = &rest[ended].kind else {
        return None;
    };
    if summary.end != TurnEnd::Done {
        return Some(Answer::NoName);
    }
    let reply: String = rest[..ended]
        .iter()
        .filter_map(|entry| match &entry.kind {
            EntryKind::Agent { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    let line = reply.lines().map(str::trim).find(|line| !line.is_empty())?;
    Some(title_from(line).map_or(Answer::NoName, Answer::Name))
}

/// The names a terminal's `text` shows in answer to [`ask_prompt`], oldest
/// first: each line that starts with [`MARK`] once what the agent's view
/// draws before it (a bullet, a box edge) is set aside.
pub fn marked(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim_start_matches(|c: char| !c.is_alphanumeric());
            let rest = line.strip_prefix(MARK)?;
            // A box the agent draws its reply in closes on the right.
            title_from(rest.trim_end_matches(['│', '|', '┃']))
        })
        .collect()
}

/// The answer without the quotes, emphasis, label, or final period agents
/// add anyway, cut on a word to [`MAX_CHARS`].
pub fn title_from(answer: &str) -> Option<String> {
    const WRAPPING: &[char] = &['"', '\'', '`', '*', '_', '#', '“', '”', '‘', '’', ' ', '.'];
    let mut title = answer.trim_matches(WRAPPING);
    for label in ["Title:", "title:", "Name:", "name:", MARK] {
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

/// `prompt` as a one-line title of at most `max` characters, stripping
/// control characters and cutting at a word boundary with an ellipsis when
/// it leaves most of the room used. `None` when `prompt` has no text.
pub fn prompt_title(prompt: &str, max: usize) -> Option<String> {
    let text = crate::display::unwrap_paste(prompt)?;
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
