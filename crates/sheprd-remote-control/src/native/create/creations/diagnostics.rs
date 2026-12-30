//! One record per transition. Never write the request or Git's free-form
//! stderr here: either can contain paths, prompts, URLs and credentials.
use super::{ApiError, NewWorkspace, Step};
use crate::hub;
use sheprd_chat_protocol::Via;
use std::{
    hash::{BuildHasher, RandomState},
    sync::{
        LazyLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

// Tags only support equality within this daemon run. An issue request ID
// can be reused after expiry, so give every attempt its own tag.
static TAGS: LazyLock<RandomState> = LazyLock::new(RandomState::new);
static NEXT: AtomicU64 = AtomicU64::new(0);

pub(super) struct Attempt {
    tag: u64,
    folder: u64,
    branch: Option<u64>,
    via: Via,
    backend: &'static str,
    started: Instant,
}

impl Attempt {
    pub(super) fn new(request: &NewWorkspace, branch: Option<&str>, via: Via) -> Self {
        Self {
            tag: TAGS.hash_one(("attempt", NEXT.fetch_add(1, Ordering::Relaxed))),
            folder: TAGS.hash_one(("folder", &request.cwd)),
            branch: branch.map(|name| TAGS.hash_one(("branch", &request.cwd, name))),
            via,
            backend: request.backend.map_or("default", |backend| backend.name()),
            started: Instant::now(),
        }
    }

    pub(super) fn log(&self, stage: Step, result: &'static str, hint: &'static str) {
        let branch = self
            .branch
            .map_or_else(|| "none".to_owned(), |tag| format!("{tag:016x}"));
        tracing::info!(
            attempt = %format_args!("{:016x}", self.tag),
            folder = %format_args!("{:016x}", self.folder),
            %branch, via = ?self.via, backend = self.backend, ?stage,
            elapsed_ms = self.started.elapsed().as_millis(), result, hint,
            "phone_workspace"
        );
    }
}

/// Only a diagnostic hint. Never decide retry or cleanup from Git's prose.
pub(super) fn hint(error: &ApiError) -> &'static str {
    match error {
        ApiError::Hub(hub::Error::Timeout) => "timeout",
        ApiError::Hub(hub::Error::Busy) => "busy",
        ApiError::Hub(hub::Error::NotConnected) => "disconnected",
        ApiError::Hub(hub::Error::BackendUnavailable(_)) => "backend_unavailable",
        ApiError::Hub(hub::Error::ProgramMissing) => "agent_missing",
        ApiError::Hub(hub::Error::ChatUnavailable) => "chat_unavailable",
        ApiError::Folder => "folder",
        ApiError::Source(_) => "source",
        ApiError::Hub(hub::Error::Core(error)) => git_hint(&error.to_string()),
        // Herdr 1 answers with Git's text, cut to 200 characters.
        ApiError::Hub(hub::Error::Daemon(message)) => git_hint(message),
        _ => "unknown",
    }
}

fn git_hint(message: &str) -> &'static str {
    let text = message.to_ascii_lowercase();
    if text.contains("no space left on device") {
        return "disk_full";
    }
    if text.contains("git-lfs") && (text.contains("not found") || text.contains("no such file")) {
        return "lfs_missing";
    }
    if text.contains("smudge")
        || text.contains("filter-process")
        || text.contains("external filter")
    {
        return "filter_failed";
    }
    if text.contains("already checked out") || text.contains("already used by worktree") {
        return "branch_in_use";
    }
    if text.contains("permission denied") {
        return "permission_denied";
    }
    if text.contains("invalid reference") {
        return "invalid_ref";
    }
    if text.contains("git refused the new worktree") {
        return "git_refused";
    }
    "unknown"
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn retries_share_only_folder_and_branch_tags_across_routes() {
        let request: NewWorkspace = serde_json::from_str(
            r#"{"cwd":"/secret/path","branch":"secret-ref","agent":"codex","prompt":"secret text"}"#,
        ).unwrap();
        let first = Attempt::new(&request, Some(&request.branch), Via::Relay);
        let retry = Attempt::new(&request, Some(&request.branch), Via::Lan);
        assert_ne!(first.tag, retry.tag);
        assert_eq!(first.folder, retry.folder);
        assert_eq!(first.branch, retry.branch);
        assert_ne!(
            first.branch,
            Attempt::new(&request, Some("other"), Via::Lan).branch
        );

        let log = tempfile::NamedTempFile::new().unwrap();
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(log.reopen().unwrap())
            .finish();
        let _other = tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default());
        let _default = tracing::subscriber::set_default(subscriber);
        first.log(
            Step::CheckingOut,
            "failed",
            git_hint("git-lfs: command not found in /secret"),
        );
        retry.log(Step::StartingChat, "ok", "none");
        let output = std::fs::read_to_string(log.path()).unwrap();
        assert!(!output.contains("secret"));
        assert!(output.contains("phone_workspace attempt="));
        assert!(output.contains("via=Relay"));
        assert!(output.contains("via=Lan"));
        assert!(output.contains("lfs_missing"));
        println!("{output}");
    }

    #[test]
    fn herdr_1_refusals_get_a_hint_without_their_text() {
        for (message, expected) in [
            (
                "fatal: 'private' is already checked out at '/private'",
                "branch_in_use",
            ),
            ("private refusal at /private", "unknown"),
        ] {
            let error = ApiError::Hub(hub::Error::Daemon(message.to_owned()));
            assert_eq!(hint(&error), expected);
        }
    }

    #[test]
    fn diagnostics_only_emit_known_hints() {
        for (message, expected) in [
            (
                "git-lfs filter-process: git-lfs: command not found",
                "lfs_missing",
            ),
            ("fatal: secret: smudge filter lfs failed", "filter_failed"),
            (
                "fatal: 'private' is already used by worktree at /private",
                "branch_in_use",
            ),
            ("error: writing file: No space left on device", "disk_full"),
            ("private\\npassword=secret", "unknown"),
        ] {
            assert_eq!(git_hint(message), expected);
        }
    }
}
