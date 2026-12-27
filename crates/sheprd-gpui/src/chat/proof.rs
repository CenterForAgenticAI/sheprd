//! What a chat's transcript proves about its own work: which checks ran
//! after its last code edit, and how they ended.
//!
//! An agent saying "tests pass" proves nothing, so only commands it ran are
//! read. A check from before the last code edit is stale, and one whose exit
//! status a pipe hid counts only when its output says how it ended. The rules
//! follow the ones Superego's Lead reads a lane's transcript by (MIT,
//! Copyright GitHub, Inc.).
// i18n: migrated

mod command;

use sheprd_chat_protocol::{EntryKind, Tool, ToolContent, ToolKind, ToolStatus, Transcript};

/// What a check looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Check {
    /// Compiling or checking types.
    Build,
    /// A repository's own gate, such as `just ci`.
    Checks,
    Lint,
    Tests,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Failed,
    Passed,
    Running,
    /// It ran, but nothing says how it ended.
    Unknown,
}

/// Where the work stands, by its checks alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Proof {
    /// Each check run since the last code edit, by its newest run.
    pub(crate) checks: Vec<(Check, Outcome)>,
    edited: bool,
    /// Whether a check ran before that edit.
    earlier: bool,
}

impl Proof {
    pub(crate) fn of(transcript: &Transcript) -> Self {
        let mut proof = Self::default();
        for entry in transcript.entries.iter().rev() {
            let EntryKind::Tool(tool) = &entry.kind else {
                continue;
            };
            if edits_code(tool) {
                proof.edited = true;
                continue;
            }
            if tool.kind != ToolKind::Execute {
                continue;
            }
            for (check, outcome) in ran(tool) {
                if proof.edited {
                    proof.earlier = true;
                    return proof;
                }
                if !proof.checks.iter().any(|(kind, _)| *kind == check) {
                    proof.checks.push((check, outcome));
                }
            }
        }
        proof
    }

    pub(crate) fn verdict(&self) -> Verdict {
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
    if let Some((_, extension)) = name.rsplit_once('.') {
        return matches!(extension, "adoc" | "md" | "mdx" | "rst" | "txt");
    }
    matches!(
        name.as_str(),
        "authors" | "changelog" | "license" | "readme"
    )
}

/// The checks `tool`'s command ran, and how each ended.
fn ran(tool: &Tool) -> Vec<(Check, Outcome)> {
    let found = command::checks(&tool.title);
    let alone = found.len() == 1;
    let output = || {
        tool.content.iter().rev().find_map(|content| match content {
            ToolContent::Text { text } => said(text),
            _ => None,
        })
    };
    found
        .into_iter()
        .map(|found| {
            let outcome = match tool.status {
                ToolStatus::Pending | ToolStatus::InProgress => Outcome::Running,
                // Left in the background, its status is only that it started.
                _ if in_background(tool) => Outcome::Unknown,
                ToolStatus::Completed if found.decides => Outcome::Passed,
                // One of several failed, or what followed the check did.
                ToolStatus::Failed if alone && found.last => Outcome::Failed,
                ToolStatus::Completed | ToolStatus::Failed if alone => {
                    output().unwrap_or(Outcome::Unknown)
                }
                ToolStatus::Completed | ToolStatus::Failed => Outcome::Unknown,
            };
            (found.check, outcome)
        })
        .collect()
}

fn in_background(tool: &Tool) -> bool {
    tool.content.iter().any(|content| {
        matches!(content, ToolContent::Text { text }
            if text.contains("running in background")) // i18n: data
    })
}

/// How a check's own output says it ended, when it does.
fn said(output: &str) -> Option<Outcome> {
    let mut passed = false;
    for line in output.lines().rev().take(200) {
        let line = line.trim().to_ascii_lowercase();
        // i18n: data
        let failed = line.starts_with("test result: failed")
            || line.starts_with("error:")
            || line.starts_with("error[")
            || line.starts_with("failed ")
            || count_before(&line, "failed").is_some_and(|count| count > 0)
            || count_before(&line, "failing").is_some_and(|count| count > 0);
        if failed {
            return Some(Outcome::Failed);
        }
        // i18n: data
        passed |= line.starts_with("test result: ok")
            || count_before(&line, "passed").is_some_and(|count| count > 0)
            || count_before(&line, "passing").is_some_and(|count| count > 0);
    }
    passed.then_some(Outcome::Passed)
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
