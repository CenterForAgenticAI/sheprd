//! Many folders' repository identities in one host script. A window asks
//! again every few seconds for each workspace of each host, so one SSH
//! command per Git query would start processes without pause.

use super::inspect::describe;
use crate::teleport::Host;
use sheprd_client::ScriptLimits;
use sheprd_vcs::git::Identity;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

/// The most folders one script is asked about.
pub const MAX_IDENTITIES: usize = 64;
const MAX_PATH: usize = 4096;
/// What the script says before it looks at any folder.
const READY: &[u8] = b"ready\n";
/// A checkout's record is a word, three paths, and a branch.
const MAX_RECORD: usize = 5 * (MAX_PATH + 1);

/// What a host said about one folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    Checkout(Identity),
    /// Confirmed to be in no Git checkout.
    Outside,
    /// Neither could be shown: a broken checkout, or a folder gone or unreadable.
    Unavailable,
}

/// The folders answered, in the order asked, and what stopped the rest.
#[derive(Debug)]
pub struct Identities {
    pub found: Vec<Found>,
    /// Whether the script started on the host, so that a timeout is its next
    /// folder's rather than the connection's.
    pub ready: bool,
    pub error: Option<sheprd_client::Error>,
}

/// Whether `path` can be asked about: one line, absolute on its host.
fn valid(path: &str) -> bool {
    path.starts_with('/') && path.len() <= MAX_PATH && !path.chars().any(char::is_control)
}

/// Reads the first [`MAX_IDENTITIES`] of `checkouts` with one script on
/// `host`. Answers come one by one, so `idle` bounds each folder rather than
/// the batch, and those before a blocked folder are kept. A host that keeps
/// sending something is never idle, so the script also ends at `deadline`.
/// Blocking; use only on a background worker.
pub fn identities<S: AsRef<str>>(
    host: &Host,
    checkouts: &[S],
    idle: Duration,
    deadline: Instant,
) -> Identities {
    let checkouts = &checkouts[..checkouts.len().min(MAX_IDENTITIES)];
    // Paths are data on stdin, never script text. An invalid one is sent as
    // a blank line, which the script answers without looking.
    let mut input = String::new();
    for checkout in checkouts {
        let checkout = checkout.as_ref();
        if valid(checkout) {
            input.push_str(checkout);
        }
        input.push('\n');
    }
    let mut output = Vec::new();
    let limits = ScriptLimits {
        idle,
        output: (READY.len() + checkouts.len() * MAX_RECORD) as u64,
    };
    let error = until(deadline, |stop| {
        host.stream(READ, input.as_bytes(), &mut output, limits, stop)
    })
    .err();
    let records = output.strip_prefix(READY);
    let mut found = parse(records.unwrap_or_default());
    found.truncate(checkouts.len());
    Identities {
        found,
        ready: records.is_some(),
        error,
    }
}

/// Runs `script`, raising its stop flag at `deadline`: an idle limit alone
/// never ends one that keeps sending something. Not run at all once the
/// deadline has passed. Blocking; use only on a background worker.
pub fn until<T>(
    deadline: Instant,
    script: impl FnOnce(&AtomicBool) -> sheprd_client::Result<T>,
) -> sheprd_client::Result<T> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(sheprd_client::Error::ScriptTimeout);
    }
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        // Dropped when the script ends, which ends the timer's one wait.
        let (_running, ended) = mpsc::channel::<()>();
        let stop = &stop;
        std::thread::Builder::new()
            .name("identities-deadline".into())
            .spawn_scoped(scope, move || {
                if ended.recv_timeout(remaining) == Err(mpsc::RecvTimeoutError::Timeout) {
                    stop.store(true, Ordering::Release);
                }
            })
            .map_err(sheprd_client::Error::ScriptSpawn)?;
        script(stop).map_err(|error| match error {
            // Only the timer raises the flag.
            sheprd_client::Error::ScriptCancelled => sheprd_client::Error::ScriptTimeout,
            error => error,
        })
    })
}

/// The complete records in `output`; one cut short, and all after anything
/// unexpected, are left out so no answer lands on another folder. A checkout
/// whose paths or branch are not UTF-8 is unavailable, and hides no other.
fn parse(output: &[u8]) -> Vec<Found> {
    let complete = output
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map_or(&[][..], |end| &output[..end]);
    let mut lines = complete.split(|byte| *byte == b'\n');
    let mut found = Vec::new();
    while let Some(word) = lines.next() {
        found.push(match word {
            b"outside" => Found::Outside,
            b"unavailable" => Found::Unavailable,
            b"checkout" => {
                let (Some(common), Some(own), Some(root), Some(branch)) =
                    (lines.next(), lines.next(), lines.next(), lines.next())
                else {
                    break;
                };
                checkout([common, own, root, branch]).unwrap_or(Found::Unavailable)
            }
            _ => break,
        });
    }
    found
}

fn checkout(record: [&[u8]; 4]) -> Result<Found, std::str::Utf8Error> {
    let [common, own, root, branch] = record.map(std::str::from_utf8);
    let branch = Some(branch?)
        .filter(|branch| !branch.is_empty())
        .map(str::to_owned);
    Ok(Found::Checkout(describe(common?, own?, root?, branch)))
}

// Git reads no input, so it cannot take the folders still to come. No
// diagnostics are parsed. An inaccessible path or a Git marker (including a
// dangling symlink) does not prove a folder is outside Git.
const READ: &str = r#"
nl='
'
checkout() (
    dirs=$(git -C "$1" rev-parse --path-format=absolute --git-common-dir --git-dir --show-toplevel </dev/null 2>/dev/null) || exit 1
    case "$dirs" in
        *"$nl"*"$nl"*"$nl"*) exit 1 ;;
        *"$nl"*"$nl"*) ;;
        *) exit 1 ;;
    esac
    code=0
    branch=$(git -C "$1" symbolic-ref --quiet --short HEAD </dev/null 2>/dev/null) || code=$?
    # 1 is a detached HEAD.
    [ "$code" -le 1 ] || exit 1
    printf 'checkout\n%s\n%s\n' "$dirs" "$branch"
)
outside() (
    [ -z "${GIT_DIR:-}" ] || exit 1
    cd "$1" 2>/dev/null || exit 1
    path=$(pwd -P) || exit 1
    while :; do
        [ -r "$path" ] && [ -x "$path" ] || exit 1
        [ ! -e "$path/.git" ] && [ ! -L "$path/.git" ] || exit 1
        [ "$path" = / ] && break
        path=${path%/*}
        [ -n "$path" ] || path=/
    done
    printf 'outside\n'
)
printf 'ready\n'
while IFS= read -r folder; do
    case "$folder" in
        /*) checkout "$folder" || outside "$folder" || printf 'unavailable\n' ;;
        *) printf 'unavailable\n' ;;
    esac
done
"#;

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
#[path = "tests/identities.rs"]
mod tests;
