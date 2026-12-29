//! An update on one short line with a mark, for the places too small for
//! its news: the line between two turns, a chat's row, and a push.

use super::{Automatic, MAX_ROW, News};
use crate::{EntryKind, Transcript, excerpt::one_line};
use serde::{Deserialize, Serialize};

const PASSED: &str = "A check passed";

/// How an update reads at a glance.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    Passed,
    Failed,
    /// Neither: a review, a comment, a worker's report.
    Note,
}

/// Checks that passed while others still run: no news to act on.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Passing {
    /// The pull requests, as `#7`.
    pub subject: String,
    /// The same with their repositories, as `acme/app#7`: only updates about
    /// the same ones gather.
    #[serde(default)]
    pub about: String,
    pub count: usize,
}

/// An update on one line. Its wire form is what phones read.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Digest {
    pub kind: Automatic,
    pub mark: Mark,
    /// `#7 · A check failed`.
    pub text: String,
    /// Set when it only says that some checks passed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passing: Option<Passing>,
}

impl Passing {
    /// How several updates about the same pull requests read as one.
    pub fn line(&self) -> String {
        match self.count {
            1 => format!("{} \u{b7} {PASSED}", self.subject),
            count => format!("{} \u{b7} {count} checks passed", self.subject),
        }
    }
}

impl Digest {
    /// The digest of `text`, or `None` when Sheprd did not write it.
    pub fn of(text: &str) -> Option<Self> {
        let kind = Automatic::of(text)?;
        Some(Self::new(kind, &Automatic::news(text)))
    }

    fn new(kind: Automatic, news: &[News]) -> Self {
        let mut mark = None;
        let mut parts = Vec::new();
        for news in news {
            let (said, of_it) = line(news);
            mark = Some(worse(mark, of_it));
            parts.push(said);
        }
        Self {
            kind,
            mark: mark.unwrap_or(Mark::Note),
            text: one_line(&parts.join(" \u{b7} "), MAX_ROW),
            passing: passing(news),
        }
    }

    /// What woke the latest turn of `transcript`, running or ended, when
    /// nothing but updates did. A turn the person also wrote in is theirs.
    pub fn of_latest_turn(transcript: &Transcript) -> Option<Self> {
        let entries = &transcript.entries;
        let ended = |entry: &crate::Entry| matches!(entry.kind, EntryKind::Turn(_));
        let start = entries.iter().rposition(ended).map_or(0, |at| at + 1);
        if entries[start..]
            .iter()
            .any(|entry| matches!(entry.kind, EntryKind::User { .. }))
        {
            return Self::woke(&entries[start..]);
        }
        // Nothing started since the last turn ended.
        let end = start.checked_sub(1)?;
        let start = entries[..end]
            .iter()
            .rposition(ended)
            .map_or(0, |at| at + 1);
        Self::woke(&entries[start..end])
    }

    /// What woke the turn `transcript` is in, when nothing but updates did.
    pub fn of_running_turn(transcript: &Transcript) -> Option<Self> {
        let entries = &transcript.entries;
        let start = entries
            .iter()
            .rposition(|entry| matches!(entry.kind, EntryKind::Turn(_)))
            .map_or(0, |at| at + 1);
        Self::woke(&entries[start..])
    }

    /// Whether the person neither wrote nor answered in the turn
    /// `transcript` is in, and it is no answer to them either: an
    /// automation's prompt or Sheprd's own updates woke it. A worker's report
    /// is what a chat the person asked to delegate was waiting for, so its
    /// turn counts as asked for ([`Self::workers_woke`]).
    pub fn nobody_asked(transcript: &Transcript) -> bool {
        transcript
            .turn
            .is_some_and(|turn| turn.automated && !turn.answered)
            || Self::only_updates(transcript)
                .is_some_and(|mut kinds| !kinds.any(|kind| kind == Automatic::Workers))
    }

    /// Whether only Sheprd's updates woke the turn `transcript` is in, a
    /// report of a worker the person's chat started among them.
    pub fn workers_woke(transcript: &Transcript) -> bool {
        !transcript.turn.is_some_and(|turn| turn.automated)
            && Self::only_updates(transcript)
                .is_some_and(|mut kinds| kinds.any(|kind| kind == Automatic::Workers))
    }

    /// The updates in the turn `transcript` is in, when nothing else is and
    /// the person answered nothing. `None` too when the turn's start was
    /// dropped from a long transcript, as the person's prompt may have gone
    /// with it.
    fn only_updates(transcript: &Transcript) -> Option<impl Iterator<Item = Automatic>> {
        let ended = transcript
            .entries
            .iter()
            .rposition(|entry| matches!(entry.kind, EntryKind::Turn(_)));
        let answered = transcript.turn.is_some_and(|turn| turn.answered);
        if answered || (transcript.truncated && ended.is_none()) {
            return None;
        }
        Self::of_running_turn(transcript)?;
        let turn = &transcript.entries[ended.map_or(0, |at| at + 1)..];
        Some(turn.iter().filter_map(|entry| match &entry.kind {
            EntryKind::User { text, .. } => Automatic::of(text),
            _ => None,
        }))
    }

    fn woke(turn: &[crate::Entry]) -> Option<Self> {
        let mut kind = None;
        let mut news = Vec::new();
        for entry in turn {
            let EntryKind::User { text, guest, .. } = &entry.kind else {
                continue;
            };
            // A guest's words are never Sheprd's, whatever they say.
            let of = Automatic::of(text).filter(|_| guest.is_none())?;
            kind.get_or_insert(of);
            news.extend(Automatic::news(text));
        }
        Some(Self::new(kind?, &news))
    }
}

/// `one` with `other`: a failure outweighs a note, a note a pass.
fn worse(one: Option<Mark>, other: Mark) -> Mark {
    match (one, other) {
        (Some(Mark::Failed), _) | (_, Mark::Failed) => Mark::Failed,
        (Some(Mark::Note), _) | (_, Mark::Note) => Mark::Note,
        _ => Mark::Passed,
    }
}

/// `#7`, for the chat's own repository nearly always; other subjects whole.
fn short(subject: &str) -> String {
    match subject.rsplit_once('#') {
        Some((_, number)) => format!("#{number}"),
        None => subject.to_owned(),
    }
}

fn line(news: &News) -> (String, Mark) {
    if news.items.is_empty() {
        let mark = if news.subject.ends_with("\u{201d} failed") {
            Mark::Failed
        } else {
            Mark::Note
        };
        return (news.subject.clone(), mark);
    }
    let mut said: Vec<(&str, usize)> = Vec::new();
    for item in &news.items {
        match said.iter_mut().find(|(seen, _)| seen == item) {
            Some((_, count)) => *count += 1,
            None => said.push((item, 1)),
        }
    }
    let mut parts: Vec<(String, Mark)> = said
        .into_iter()
        .map(|(item, count)| phrase(item, count))
        .collect();
    // What failed first, as the end of a long line is cut.
    parts.sort_by_key(|(_, mark)| match mark {
        Mark::Failed => 0,
        Mark::Note => 1,
        Mark::Passed => 2,
    });
    let mark = parts
        .iter()
        .fold(None, |mark, (_, other)| Some(worse(mark, *other)));
    let mut text = short(&news.subject);
    for (part, _) in &parts {
        text.push_str(" \u{b7} ");
        text.push_str(part);
    }
    (text, mark.unwrap_or(Mark::Note))
}

/// One item as `sheprd-acp`'s watch words it, shorter, `count` times over.
/// One worded otherwise shows as it is.
fn phrase(item: &str, count: usize) -> (String, Mark) {
    if let Some(how) = item.strip_prefix("A check ") {
        let mark = if how == "passed" {
            Mark::Passed
        } else {
            Mark::Failed
        };
        let text = match (count, how.strip_prefix("was ")) {
            (1, _) => item.to_owned(),
            (_, Some(what)) => format!("{count} checks were {what}"),
            (_, None) => format!("{count} checks {how}"),
        };
        return (text, mark);
    }
    if let Some(summary) = item.strip_prefix("All ").and_then(summed_up) {
        return summary;
    }
    for opening in [
        "A review bot gave confidence ",
        "A review bot updated its comment: confidence ",
    ] {
        if let Some(score) = item.strip_prefix(opening) {
            let mark = if score == "5/5" {
                Mark::Passed
            } else {
                Mark::Note
            };
            return (format!("Review score {score}"), mark);
        }
    }
    let (text, mark) = match item {
        "Review decision is now approved" => ("Approved", Mark::Passed),
        "Review decision is now changes requested" => ("Changes requested", Mark::Note),
        "It now conflicts with its base branch" => ("Conflicts with its base branch", Mark::Failed),
        "It was merged; Sheprd stopped watching it" => ("Merged", Mark::Passed),
        "It was closed; Sheprd stopped watching it" => ("Closed", Mark::Note),
        other => (other, Mark::Note),
    };
    (text.to_owned(), mark)
}

/// `27 checks on 8bd5dff passed`, or `… finished: 2 failed`.
fn summed_up(rest: &str) -> Option<(String, Mark)> {
    let (total, rest) = rest.split_once(" checks on ")?;
    let (_, outcome) = rest.split_once(' ')?;
    if outcome == "passed" {
        return Some((format!("All {total} checks passed"), Mark::Passed));
    }
    let failed = outcome
        .strip_prefix("finished: ")?
        .strip_suffix(" failed")?;
    Some((format!("{failed} of {total} checks failed"), Mark::Failed))
}

/// The passing checks `news` tells of, when it tells nothing else.
fn passing(news: &[News]) -> Option<Passing> {
    let mut subjects: Vec<String> = Vec::new();
    let mut about: Vec<&str> = Vec::new();
    let mut count = 0;
    for news in news {
        if news.items.is_empty() || news.items.iter().any(|item| item != PASSED) {
            return None;
        }
        count += news.items.len();
        let subject = short(&news.subject);
        if !subjects.contains(&subject) {
            subjects.push(subject);
        }
        if !about.contains(&&*news.subject) {
            about.push(&news.subject);
        }
    }
    (count > 0).then(|| Passing {
        subject: subjects.join(", "),
        about: about.join(", "),
        count,
    })
}
