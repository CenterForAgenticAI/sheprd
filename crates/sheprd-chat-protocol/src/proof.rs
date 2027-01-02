//! What a chat's transcript proves about its own work: which checks ran
//! after its last code edit, and how they ended.
//!
//! An agent saying "tests pass" proves nothing, so only commands it ran are
//! read. A check from before the last code edit is stale, as is one followed
//! by a command that may have changed code, and one whose exit status a pipe
//! hid counts only when its output says how it ended. A failure stands until
//! the same command passes: other code passing says nothing of it. The rules
//! follow the ones Superego's Lead reads a lane's transcript by (MIT,
//! Copyright GitHub, Inc.).

mod command;
mod place;
mod shell;
mod task;
mod variables;

use self::{
    command::{Found, Step},
    place::Place,
};
use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::{EntryKind, Tool, ToolContent, ToolKind, ToolStatus, Transcript};

/// What a check looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Check {
    /// Compiling or checking types.
    Build,
    /// A repository's own gate, such as `just ci`.
    Checks,
    Lint,
    Tests,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Failed,
    Passed,
    Running,
    /// It ran, but nothing says how it ended.
    Unknown,
}

/// Where the work stands, by its checks alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// A check failed after the last code edit.
    Failed,
    /// No code was edited, so there is nothing to prove.
    NoEdits,
    /// Every check run since the last code edit passed.
    Proven,
    /// Checks ran, but only before the last code edit.
    Stale,
    /// No check says anything of the code as it stands.
    Unproven,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proof {
    /// Each check run since the last code edit, by its newest run, or by one
    /// that failed and was not run again.
    pub checks: Vec<(Check, Outcome)>,
    edited: bool,
    /// Whether a check ran before that edit.
    earlier: bool,
}

/// How one command's newest run of a check ended.
struct Run {
    check: Check,
    outcome: Outcome,
    /// Its call failed, though maybe not over this check.
    suspect: bool,
    words: String,
}

/// What of a call says how the code stands.
enum Event<'a> {
    /// The call starts, made by this sub-agent or by the agent itself.
    Call(Option<&'a str>),
    Move(Option<String>),
    Run(Run),
}

impl Proof {
    pub fn of(transcript: &Transcript) -> Self {
        let mut proof = Self::default();
        // Newest first, back to the last change of code.
        let mut events = Vec::new();
        // Whether what comes before may not be the code as it stands.
        let mut changed = transcript.entries.iter().any(|entry| {
            matches!(&entry.kind, EntryKind::Tool(tool) if tool.is_user_command()
                && matches!(tool.status, ToolStatus::Pending | ToolStatus::InProgress)
                && may_edit(tool))
        });
        for entry in transcript.entries.iter().rev() {
            changed |= transcript
                .checks_stale_through
                .is_some_and(|last| entry.id <= last);
            if proof.edited && proof.earlier {
                break;
            }
            let EntryKind::Tool(tool) = &entry.kind else {
                continue;
            };
            if edits_code(tool) {
                proof.edited = true;
                changed = true;
                continue;
            }
            if !matches!(tool.kind, ToolKind::Execute | ToolKind::UserCommand)
                || tool.is_background_row()
            {
                continue;
            }
            // A personal command runs in a separate shell. Its edits can
            // invalidate checks, but its directory never changes the agent's.
            if tool.is_user_command() {
                changed |= may_edit(tool);
                continue;
            }
            // A legacy-shaped Execute may be an agent call. Keep its shell
            // effects and failures, without crediting successful checks.
            let ambiguous = tool.has_private_command_text();
            let steps = steps(tool);
            let beside = Beside::of(&steps);
            for step in steps.into_iter().rev() {
                match step {
                    Step::Edit => {
                        proof.edited = true;
                        changed = true;
                    }
                    Step::HiddenOrEdit | Step::Unknown => changed = true,
                    Step::Hidden => {}
                    Step::Move(folder) => events.push(Event::Move(folder)),
                    Step::Check(_) if ambiguous && tool.status == ToolStatus::Completed => {}
                    Step::Check(_) if changed => proof.earlier = true,
                    Step::Check(found) => events.push(Event::Run(Run {
                        check: found.check,
                        outcome: ended(tool, &found, beside),
                        suspect: tool.status == ToolStatus::Failed,
                        words: found.words,
                    })),
                }
            }
            events.push(Event::Call(tool.parent.as_deref()));
        }
        proof.checks = summed(&newest(events));
        proof
    }

    pub fn verdict(&self) -> Verdict {
        let any = |outcome| self.checks.iter().any(|(_, ended)| *ended == outcome);
        if any(Outcome::Failed) {
            return Verdict::Failed;
        }
        if !self.edited {
            return Verdict::NoEdits;
        }
        if self.checks.is_empty() {
            return if self.earlier {
                Verdict::Stale
            } else {
                Verdict::Unproven
            };
        }
        if any(Outcome::Unknown) || any(Outcome::Running) {
            return Verdict::Unproven;
        }
        Verdict::Proven
    }
}

/// Whether `tool` changed code. Prose leaves a check as good as it was.
fn edits_code(tool: &Tool) -> bool {
    if !matches!(
        tool.kind,
        ToolKind::Edit | ToolKind::Delete | ToolKind::Move
    ) || tool.status == ToolStatus::Failed
    {
        return false;
    }
    let mut paths = tool
        .locations
        .iter()
        .map(String::as_str)
        .chain(tool.content.iter().filter_map(|content| match content {
            ToolContent::Diff { path, .. } => Some(path.as_str()),
            _ => None,
        }))
        .peekable();
    // An edit that names no file may have been to anything.
    paths.peek().is_none() || paths.any(|path| !is_prose(path))
}

fn is_prose(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let name = name.to_ascii_lowercase();
    // These say what is built and with what.
    if matches!(name.as_str(), "cmakelists.txt" | "requirements.txt") {
        return false;
    }
    if let Some((_, extension)) = name.rsplit_once('.') {
        return matches!(extension, "adoc" | "md" | "mdx" | "rst" | "txt");
    }
    matches!(
        name.as_str(),
        "authors" | "changelog" | "license" | "readme"
    )
}

/// The newest run of each command in each folder, newest first, from
/// `events`, newest first too.
///
/// Some agents keep one shell for all their calls and some start each call
/// afresh, so two runs are of one folder only when they are either way.
fn newest(events: Vec<Event<'_>>) -> Vec<Run> {
    let mut runs: Vec<(Place, Place, Run)> = Vec::new();
    // Where each agent's kept shell is.
    let mut shells: HashMap<Option<&str>, Place> = HashMap::new();
    let mut agent = None;
    let mut afresh = Place::default();
    for (nth, event) in events.into_iter().rev().enumerate() {
        let kept = shells.entry(agent).or_default();
        match event {
            Event::Call(caller) => {
                agent = caller;
                afresh = Place::default();
            }
            Event::Move(folder) => {
                kept.go(folder.as_deref(), nth);
                afresh.go(folder.as_deref(), nth);
            }
            Event::Run(run) => {
                runs.retain(|(shell, call, earlier)| {
                    (shell, call, &earlier.words) != (&*kept, &afresh, &run.words)
                });
                runs.push((kept.clone(), afresh.clone(), run));
            }
        }
    }
    runs.into_iter().rev().map(|(.., run)| run).collect()
}

/// How each kind of check ended, from the newest run of each command.
fn summed(runs: &[Run]) -> Vec<(Check, Outcome)> {
    let mut checks: Vec<(Check, Outcome)> = Vec::new();
    for run in runs {
        let kept = checks.iter_mut().find(|(check, _)| *check == run.check);
        match kept {
            None => checks.push((run.check, run.outcome)),
            Some((_, outcome)) => match (run.outcome, *outcome) {
                (_, Outcome::Failed) => {}
                (Outcome::Failed, _) => *outcome = Outcome::Failed,
                (Outcome::Unknown, _) if run.suspect => *outcome = Outcome::Unknown,
                _ => {}
            },
        }
    }
    checks
}

pub(crate) fn may_edit(tool: &Tool) -> bool {
    steps(tool)
        .iter()
        .any(|step| matches!(step, Step::Edit | Step::HiddenOrEdit | Step::Unknown))
}

/// What `tool`'s command did. Its title quotes only the first line of a
/// longer one, whose whole text its content keeps.
fn steps(tool: &Tool) -> Vec<Step> {
    let script = tool.command();
    let cut = ["more line)", "more lines)"]
        .iter()
        .any(|end| tool.title.trim_end().ends_with(end))
        && !script.contains('\n');
    command::steps(script, cut)
}

/// Which other checks a call ran beside one, for whose its output is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Beside {
    None,
    /// Only ones that never print how many tests passed, beside one run of
    /// tests: such a count is of those.
    Countless,
    /// Only ones within other commands, whose output may be among its own.
    Hidden,
    Others,
}

impl Beside {
    fn of(steps: &[Step]) -> Self {
        let checks = || {
            steps.iter().filter_map(|step| match step {
                Step::Check(found) => Some(found),
                Step::Edit | Step::Hidden | Step::HiddenOrEdit | Step::Move(_) | Step::Unknown => {
                    None
                }
            })
        };
        let hidden = steps
            .iter()
            .any(|step| matches!(step, Step::Hidden | Step::HiddenOrEdit));
        if checks().count() == 1 {
            return if hidden { Self::Hidden } else { Self::None };
        }
        if hidden {
            return Self::Others;
        }
        let mut counting = checks().filter(|found| !found.countless);
        match (counting.next(), counting.next()) {
            (Some(found), None) if found.check == Check::Tests => Self::Countless,
            _ => Self::Others,
        }
    }
}

/// How `found` ended, with these run `beside` it in `tool`.
fn ended(tool: &Tool, found: &Found, beside: Beside) -> Outcome {
    let alone = beside == Beside::None;
    match tool.status {
        ToolStatus::Pending | ToolStatus::InProgress => Outcome::Running,
        // Left in the background, its status is only that it started.
        _ if in_background(tool) => Outcome::Unknown,
        ToolStatus::Completed if found.decides => Outcome::Passed,
        // One of several failed, or what followed the check did.
        ToolStatus::Failed if (alone || beside == Beside::Hidden) && found.last => Outcome::Failed,
        ToolStatus::Completed | ToolStatus::Failed if alone => printed(tool, true),
        ToolStatus::Completed if beside == Beside::Countless && found.check == Check::Tests => {
            printed(tool, false)
        }
        ToolStatus::Completed | ToolStatus::Failed => Outcome::Unknown,
    }
}

/// How `tool`'s output says its check ended, a failure in any of it first.
/// `alone` is whether an error in it can be of no other check.
fn printed(tool: &Tool, alone: bool) -> Outcome {
    let script = tool.command();
    let mut passed = false;
    let mut unclear = false;
    for content in &tool.content {
        // The command itself may lead its output.
        let ToolContent::Text { text } = content else {
            continue;
        };
        if text == script {
            continue;
        }
        match said(text) {
            Some(Said::Failed) => return Outcome::Failed,
            Some(Said::Error) if alone => return Outcome::Failed,
            Some(Said::Error) => unclear = true,
            Some(Said::Passed) => passed = true,
            None => {}
        }
    }
    if passed && !unclear {
        Outcome::Passed
    } else {
        Outcome::Unknown
    }
}

fn in_background(tool: &Tool) -> bool {
    tool.content.iter().any(|content| {
        matches!(content, ToolContent::Text { text }
            if text.contains("running in background"))
    })
}

/// What a call's output says of its checks.
enum Said {
    /// Something in it failed, though maybe not the tests.
    Error,
    /// Tests failed.
    Failed,
    Passed,
}

/// How a check's own output says it ended, when it does.
fn said(output: &str) -> Option<Said> {
    let mut error = false;
    let mut passed = false;
    for line in output.lines().rev().take(200) {
        let line = line.trim().to_ascii_lowercase();
        // A linter that cannot start says "Failed to parse", say, while
        // pytest names each test that failed: "FAILED tests/a.py".
        let broke = line.starts_with("failed to ");
        let failed = line.starts_with("test result: failed")
            || (line.starts_with("failed ") && !broke)
            || count_before(&line, "failed").is_some_and(|count| count > 0)
            || count_before(&line, "failing").is_some_and(|count| count > 0);
        if failed {
            return Some(Said::Failed);
        }
        error |= broke || line.starts_with("error:") || line.starts_with("error[");
        passed |= line.starts_with("test result: ok")
            || count_before(&line, "passed").is_some_and(|count| count > 0)
            || count_before(&line, "passing").is_some_and(|count| count > 0);
    }
    if error {
        return Some(Said::Error);
    }
    passed.then_some(Said::Passed)
}

/// The number right before `word`, as in "3 failed".
fn count_before(line: &str, word: &str) -> Option<u64> {
    let mut last = "";
    for token in line.split(|c: char| !c.is_ascii_alphanumeric()) {
        if token.is_empty() {
            continue;
        }
        if token == word {
            return last.parse().ok();
        }
        last = token;
    }
    None
}

#[cfg(test)]
mod tests;
