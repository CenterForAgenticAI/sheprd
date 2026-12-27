//! Many folders' repository identities in one host script. A window asks
//! again every few seconds for each workspace of each host, so one SSH
//! command per Git query would start processes without pause.

use super::inspect::describe;
use crate::teleport::Host;
use sheprd_client::ScriptLimits;
use sheprd_vcs::git::Identity;
use std::{sync::atomic::AtomicBool, time::Duration};

/// The most folders one script is asked about.
pub const MAX_IDENTITIES: usize = 64;
const MAX_PATH: usize = 4096;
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
    pub error: Option<sheprd_client::Error>,
}

/// Whether `path` can be asked about: one line, absolute on its host.
fn valid(path: &str) -> bool {
    path.starts_with('/') && path.len() <= MAX_PATH && !path.chars().any(char::is_control)
}

/// Reads the first [`MAX_IDENTITIES`] of `checkouts` with one script on
/// `host`. Answers come one by one, so `idle` bounds each folder rather than
/// the batch, and those before a blocked folder are kept. Blocking; use only
/// on a background worker.
pub fn identities<S: AsRef<str>>(
    host: &Host,
    checkouts: &[S],
    idle: Duration,
    cancelled: &AtomicBool,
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
        output: (checkouts.len() * MAX_RECORD) as u64,
    };
    let error = host
        .stream(READ, input.as_bytes(), &mut output, limits, cancelled)
        .err();
    let mut found = parse(&output);
    found.truncate(checkouts.len());
    Identities { found, error }
}

/// The complete records in `output`; one cut short, and all after anything
/// unexpected, are left out so no answer lands on another folder.
fn parse(output: &[u8]) -> Vec<Found> {
    let complete = output
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map_or(&[][..], |end| &output[..end]);
    let Ok(text) = std::str::from_utf8(complete) else {
        return Vec::new();
    };
    let mut lines = text.split('\n');
    let mut found = Vec::new();
    while let Some(word) = lines.next() {
        found.push(match word {
            "outside" => Found::Outside,
            "unavailable" => Found::Unavailable,
            "checkout" => {
                let (Some(common), Some(own), Some(root), Some(branch)) =
                    (lines.next(), lines.next(), lines.next(), lines.next())
                else {
                    break;
                };
                let branch = (!branch.is_empty()).then(|| branch.to_owned());
                Found::Checkout(describe(common, own, root, branch))
            }
            _ => break,
        });
    }
    found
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
