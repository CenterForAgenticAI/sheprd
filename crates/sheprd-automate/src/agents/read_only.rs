//! `agent { read_only = true }`: the agent's own command-line restrictions,
//! which hold whatever its prompt says or a commit it reads asks. A script
//! that starts an agent on content others wrote, such as each new commit,
//! needs this rather than an instruction the agent could be talked out of.

use super::Error;
use std::path::{Path, PathBuf};

/// The folder in a checkout's Git directory where a script can leave a
/// read-only Claude chat what to read, such as a diff: Claude may read the
/// checkout and this folder, and nothing else outside it.
pub const REVIEW_DIR: &str = "sheprd-review";

/// Arguments that keep `harness` from changing anything: Claude gets only its
/// read tools (no shell, no edits, no web) and the rail tools to publish what
/// it found; Codex runs in its read-only sandbox (no writes, no network) and
/// never asks to leave it. Other agents cannot be restricted this way.
pub fn chat_args(harness: &str, checkout: Option<&Path>) -> Result<Vec<String>, Error> {
    let args: &[&str] = match harness {
        "claude" => &[
            "--tools",
            "Read,Grep,Glob",
            "--permission-mode",
            "dontAsk",
            "--allowedTools",
            "mcp__sheprd-rail__rail_upsert,mcp__sheprd-rail__rail_list,mcp__sheprd-rail__rail_remove",
        ],
        "codex" => &[
            "-c",
            "sandbox_mode=\"read-only\"",
            "-c",
            "approval_policy=\"never\"",
        ],
        _ => {
            return Err(Error::ReadOnlyHarness {
                harness: harness.to_owned(),
            });
        }
    };
    let mut args = args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
    if harness == "claude"
        && let Some(dir) = checkout.and_then(review_dir)
    {
        args.push("--add-dir".to_owned());
        args.push(dir.to_string_lossy().into_owned());
    }
    Ok(args)
}

/// `checkout`'s [`REVIEW_DIR`], created when missing.
fn review_dir(checkout: &Path) -> Option<PathBuf> {
    let output = sheprd_client::new_command("git")
        .arg("-C")
        .arg(checkout)
        .args([
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            REVIEW_DIR,
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let dir = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn claude_gets_only_read_tools_and_the_review_folder() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().canonicalize().unwrap();
        crate::testing::git(&repo, &["init", "-q", "-b", "main"]);
        let args = chat_args("claude", Some(&repo)).unwrap();
        let tools = args.iter().position(|arg| arg == "--tools").unwrap();
        assert_eq!(args[tools + 1], "Read,Grep,Glob");
        let added = args.iter().position(|arg| arg == "--add-dir").unwrap();
        assert_eq!(
            PathBuf::from(&args[added + 1]),
            repo.join(".git").join(REVIEW_DIR)
        );
        assert!(repo.join(".git").join(REVIEW_DIR).is_dir());
    }

    #[test]
    fn codex_runs_sandboxed_and_others_are_refused() {
        let args = chat_args("codex", None).unwrap();
        assert!(args.contains(&"sandbox_mode=\"read-only\"".to_owned()));
        assert!(matches!(
            chat_args("gemini", None),
            Err(Error::ReadOnlyHarness { .. })
        ));
    }
}
