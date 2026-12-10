//! Which pull requests a call's output names, and which of its commands
//! printed each.

use std::path::Path;

use serde_json::{Map, Value};
use sheprd_chat_protocol::PullRequest;

use super::{Work, addresses, messages};

/// How a command's output names its pull request.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Prints {
    /// A line that is its address.
    Address,
    /// The `url:` line above the body, as `gh pr view` prints it.
    Header,
    /// One object with exactly these fields.
    Json(Vec<String>),
    /// Its address on a line, or a sentence such as
    /// `✓ Merged pull request OWNER/REPO#7`, as `gh pr` says what it changed.
    Message,
    /// It does not, such as a diff, which may mention others.
    Nothing,
    /// Its address in what the server said, as `git push` passes it on.
    Remote,
    /// What a person wrote, or a part the command picks, on lines of its own.
    Text,
}

/// Every pull request `texts` mention, for a call whose commands print
/// only what they did.
pub(super) fn any(unnamed: &[&Work], texts: &[&str]) -> Vec<PullRequest> {
    if unnamed.is_empty() {
        return Vec::new();
    }
    let said = unnamed
        .iter()
        .any(|command| command.prints == Prints::Message);
    texts
        .iter()
        .flat_map(|text| {
            let messages = said.then(|| messages(text)).into_iter().flatten();
            addresses(text).chain(messages)
        })
        .collect()
}

/// The pull requests `command`, which changed one its arguments do not
/// name, printed itself, told from what the reads beside it printed. With
/// `loose`, any line may be what a person wrote.
///
/// Such text names whatever its author likes, and a pull request changed is
/// the agent's own to automations, so it is taken for nothing but the pull
/// request of the command's own number and repository.
pub(super) fn own(
    command: &Work,
    texts: &[&str],
    loose: bool,
    repo_in: &mut dyn FnMut(&Path) -> Option<String>,
) -> Vec<PullRequest> {
    let expected = command.number.and_then(|number| {
        let repo = repo_in(command.dir.as_deref()?)?;
        PullRequest::new(&repo, number, Vec::new())
    });
    let mut found = Vec::new();
    // Once a person's text began, nothing after says surely that it ended.
    let mut written = loose;
    for line in texts.iter().flat_map(|text| lines(text)) {
        written |= line.body;
        match (&command.prints, &expected) {
            (Prints::Message, Some(expected)) => found.extend(
                PullRequest::parse(line.text)
                    .into_iter()
                    .chain(messages(line.text))
                    .filter(|pull| pull.is(expected)),
            ),
            (Prints::Message, None) if !written => {
                found.extend(PullRequest::parse(line.text));
                if line.text.starts_with(['✓', '!']) {
                    found.extend(messages(line.text));
                }
            }
            (Prints::Remote, _) if !written && line.text.starts_with("remote:") => {
                found.extend(addresses(line.text));
            }
            _ => {}
        }
    }
    found.retain(|pull| command.may_be(pull));
    found
}

/// The pull requests `reads` looked at: the one each names, else the one
/// its output does, else its number in the repository of its folder.
pub(super) fn read(
    reads: &[Work],
    texts: &[&str],
    repo_in: &mut dyn FnMut(&Path) -> Option<String>,
) -> Vec<PullRequest> {
    let mut found = Vec::new();
    for command in reads {
        if let Some(pull) = &command.named {
            found.push(pull.clone());
            continue;
        }
        let mut here = |number: u64| {
            let repo = match &command.repo {
                Some(repo) => repo.clone(),
                None => repo_in(command.dir.as_deref()?)?,
            };
            PullRequest::new(&repo, number, Vec::new())
        };
        let mut shown: Vec<PullRequest> = Vec::new();
        for pull in printed(&command.prints, texts, &mut here) {
            if command.may_be(&pull) && !shown.iter().any(|known| known.is(&pull)) {
                shown.push(pull);
            }
        }
        // More than the commands that print alike could have: which are
        // theirs cannot be told.
        let alike = reads
            .iter()
            .filter(|other| {
                other.named.is_none()
                    && other.prints == command.prints
                    && other.number == command.number
            })
            .count();
        if shown.is_empty() {
            found.extend(
                command
                    .number
                    .filter(|number| !is_missing(*number, texts))
                    .and_then(here),
            );
        } else if shown.len() <= alike {
            found.append(&mut shown);
        }
    }
    found
}

/// What `texts` name the way `prints` says; `here` is a number's pull
/// request in the command's own repository.
fn printed(
    prints: &Prints,
    texts: &[&str],
    here: &mut dyn FnMut(u64) -> Option<PullRequest>,
) -> Vec<PullRequest> {
    let outside = || {
        texts
            .iter()
            .flat_map(|text| lines(text))
            .filter(|l| !l.body)
    };
    match prints {
        Prints::Address => outside()
            .filter_map(|line| PullRequest::parse(line.text))
            .collect(),
        Prints::Header => outside()
            .filter_map(|line| PullRequest::parse(line.text.strip_prefix("url:")?.trim()))
            .collect(),
        Prints::Json(fields) => texts
            .iter()
            .flat_map(|text| objects(text))
            .filter(|object| {
                object.len() == fields.len()
                    && fields.iter().all(|field| object.contains_key(field))
            })
            .filter_map(|object| match object.get("url").and_then(Value::as_str) {
                Some(url) => PullRequest::parse(url),
                None => here(object.get("number")?.as_u64()?),
            })
            .collect(),
        Prints::Message | Prints::Nothing | Prints::Remote | Prints::Text => Vec::new(),
    }
}

/// Whether `gh` said there is no pull request `number`, as it does for an
/// issue's.
fn is_missing(number: u64, texts: &[&str]) -> bool {
    let message = format!("Could not resolve to a PullRequest with the number of {number}.");
    texts.iter().any(|text| text.contains(&message))
}

struct Line<'a> {
    /// Part of the text a person wrote, below `gh pr view`'s header.
    body: bool,
    text: &'a str,
}

fn lines(text: &str) -> impl Iterator<Item = Line<'_>> {
    let (mut header, mut body) = (false, false);
    text.lines().map(move |line| {
        if line.starts_with("title:\t") {
            (header, body) = (true, false);
        } else if !body && line.starts_with("author:\t") {
            // A comment, as `--comments` prints them.
            header = true;
        } else if header && line == "--" {
            (header, body) = (false, true);
        }
        Line {
            body,
            text: line.trim_end(),
        }
    })
}

/// The JSON objects that start a line of `text`.
fn objects(text: &str) -> impl Iterator<Item = Map<String, Value>> + '_ {
    text.match_indices('{')
        .filter(|(at, _)| *at == 0 || text[..*at].ends_with('\n'))
        .filter_map(|(at, _)| {
            serde_json::Deserializer::from_str(&text[at..])
                .into_iter()
                .next()?
                .ok()
        })
}
