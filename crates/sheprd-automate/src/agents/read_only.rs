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

/// Arguments that keep `harness` from changing anything, whatever the
/// checkout it reads holds. Only Claude can be held this way: `--restricted`
/// ignores every settings file (so no project hook runs), removes the tools
/// that run commands or code and the web, confines file tools to the
/// checkout and the review folder, and refuses the bypass mode;
/// `--strict-mcp-config` keeps project MCP servers out, leaving only the
/// ones Sheprd passes; `--tools` leaves just the read tools, and `dontAsk`
/// denies everything else but the rail tools without asking. Other agents,
/// Codex among them, read project configuration that can add commands, so
/// they refuse `read_only` rather than look safe.
pub fn chat_args(harness: &str, checkout: Option<&Path>) -> Result<Vec<String>, Error> {
    if harness != "claude" {
        return Err(Error::ReadOnlyHarness {
            harness: harness.to_owned(),
        });
    }
    let mut args = [
        "--restricted",
        "--strict-mcp-config",
        "--disable-slash-commands",
        "--tools",
        "Read,Grep,Glob",
        "--permission-mode",
        "dontAsk",
        "--allowedTools",
        "mcp__sheprd-rail__rail_upsert,mcp__sheprd-rail__rail_list,mcp__sheprd-rail__rail_remove",
    ]
    .iter()
    .map(|arg| (*arg).to_owned())
    .collect::<Vec<_>>();
    if let Some(dir) = checkout.and_then(review_dir) {
        args.push("--add-dir".to_owned());
        args.push(dir.to_string_lossy().into_owned());
    }
    Ok(args)
}

/// Marks `pane` as a chat `script` started read-only, so reuse never hands
/// a read-only step an agent started without those restrictions.
pub(super) fn remember(store: &crate::store::Store, script: &str, pane: &str, now: i64) {
    let _ = store.record_dispatch(script, KIND, pane, "1", Some(pane), now);
}

/// Whether `script` started `pane` read-only.
pub(super) fn started_read_only(store: &crate::store::Store, script: &str, pane: &str) -> bool {
    store.has_dispatch(script, KIND, pane, "1").unwrap_or(false)
}

const KIND: &str = "read-only-agent";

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

    // The Git fixture is Unix-only.
    #[cfg(unix)]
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
    fn claude_ignores_project_settings_and_mcp_and_others_are_refused() {
        let args = chat_args("claude", None).unwrap();
        for flag in ["--restricted", "--strict-mcp-config"] {
            assert!(args.iter().any(|arg| arg == flag), "{flag}: {args:?}");
        }
        for harness in ["codex", "gemini"] {
            assert!(matches!(
                chat_args(harness, None),
                Err(Error::ReadOnlyHarness { .. })
            ));
        }
    }

    #[test]
    fn only_a_pane_started_read_only_counts_as_one() {
        let dir = tempfile::tempdir().unwrap();
        let store = crate::store::Store::open(&dir.path().join("a.db")).unwrap();
        remember(&store, "/s/review.luau", "p1", 1);
        assert!(started_read_only(&store, "/s/review.luau", "p1"));
        assert!(!started_read_only(&store, "/s/review.luau", "p2"));
        assert!(!started_read_only(&store, "/s/other.luau", "p1"));
    }
}
