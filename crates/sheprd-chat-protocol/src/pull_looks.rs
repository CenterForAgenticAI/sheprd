//! What GitHub last answered about a pull request, shared by the chats of one
//! computer: several often watch the same one, and each is a process of its
//! own. Whoever looks first asks and leaves the answer here; the others,
//! waiting or a little later, take it instead of asking again.

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest as _, Sha256};

const MAX_BYTES: u64 = 8 * 1024 * 1024;
/// How long an answer nobody replaced is kept.
const KEEP: Duration = Duration::from_secs(24 * 60 * 60);
/// The most read of `gh`'s list of sign-ins.
const MAX_HOSTS: u64 = 1024 * 1024;
/// What makes `gh` ask as someone else, whose answer is not everyone's.
const IDENTITY: [&str; 6] = [
    "GH_TOKEN",
    "GITHUB_TOKEN",
    "GH_ENTERPRISE_TOKEN",
    "GITHUB_ENTERPRISE_TOKEN",
    "GH_HOST",
    "GH_CONFIG_DIR",
];

#[derive(Serialize, Deserialize)]
struct Kept {
    /// When GitHub was asked, in Unix milliseconds: what changed later may
    /// not be in it.
    began_ms: u64,
    answer: Value,
}

/// The folder answers are shared in on this computer.
pub fn directory() -> Option<PathBuf> {
    crate::nudge::directory().map(|nudges| nudges.with_file_name("pull-looks"))
}

/// Where `gh` keeps who is signed in, as it looks for it itself.
fn hosts(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<PathBuf> {
    let set = |name| var(name).filter(|value| !value.is_empty());
    let dir = set("GH_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(set("XDG_CONFIG_HOME")?).join("gh")))
        .or_else(|| Some(PathBuf::from(set("AppData")?).join("GitHub CLI")))
        .or_else(|| Some(PathBuf::from(set("HOME")?).join(".config").join("gh")))?;
    Some(dir.join("hosts.yml"))
}

/// Tells apart the accounts programs ask as: by their environments, and by
/// whom `gh` is signed in as now, which `gh auth switch` changes. Only a
/// digest of either leaves this function.
pub fn identity(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> String {
    let mut all = Sha256::new();
    for name in IDENTITY {
        let value = var(name).unwrap_or_default();
        let bytes = value.as_encoded_bytes();
        all.update((bytes.len() as u64).to_le_bytes());
        all.update(bytes);
    }
    // Without the file, `gh` has no sign-in of its own to switch.
    if let Some(bytes) =
        hosts(&var).and_then(|path| crate::private::read_up_to(&path, MAX_HOSTS).ok())
    {
        all.update(bytes);
    }
    hex(&all.finalize())
}

/// The answer about `subject`, asked for at or after `since_ms`: one another
/// program left in `dir`, or else what `ask` gives, left there for others.
/// Waits while another asks the same. `ask` gets the answer there was, too
/// old to do. Blocks. Without a folder that works, `ask` answers alone.
pub fn share<E>(
    dir: &Path,
    subject: &str,
    since_ms: u64,
    ask: impl FnOnce(Option<&Value>) -> Result<Value, E>,
) -> Result<Value, E> {
    let name = hex(&Sha256::digest(subject.as_bytes()));
    let path = dir.join(format!("{name}.json"));
    let fresh = |kept: &Kept| kept.began_ms >= since_ms;
    if let Some(kept) = read(&path).filter(fresh) {
        return Ok(kept.answer);
    }
    // Held to the end of this look; the system lets go of it in a crash.
    let _turn = crate::private::lock_in(dir, &format!("{name}.lock")).ok();
    let last = read(&path);
    if let Some(kept) = last.as_ref().filter(|kept| fresh(kept)) {
        return Ok(kept.answer.clone());
    }
    let began_ms = crate::github_calls::now_ms();
    let answer = ask(last.as_ref().map(|kept| &kept.answer))?;
    let kept = Kept { began_ms, answer };
    if let Ok(bytes) = serde_json::to_vec(&kept)
        && bytes.len() as u64 <= MAX_BYTES
    {
        // Not kept, it is only asked again.
        let _ = crate::private::write(dir, &path, &bytes);
    }
    clean(dir);
    Ok(kept.answer)
}

fn read(path: &Path) -> Option<Kept> {
    let bytes = crate::private::read_up_to(path, MAX_BYTES).ok()?;
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    let kept: Kept = serde_json::from_slice(&bytes).ok()?;
    // One from the future would never grow old.
    (kept.began_ms <= crate::github_calls::now_ms()).then_some(kept)
}

/// Drops answers nobody replaced for [`KEEP`]. Their locks stay: removing
/// one another program waits for would let two ask at once.
fn clean(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|file| file.modified())
            .is_ok_and(|at| now.duration_since(at).is_ok_and(|age| age > KEEP));
        if old && entry.path().extension().is_some_and(|kind| kind == "json") {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use crate::pull_looks::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn those_looking_at_once_ask_github_once() {
        let dir = tempfile::tempdir().unwrap();
        let asked = AtomicUsize::new(0);
        let ready = std::sync::Barrier::new(4);
        let since = crate::github_calls::now_ms();
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    ready.wait();
                    let answer = share(dir.path(), "o/r#1", since, |_| {
                        asked.fetch_add(1, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(50));
                        Ok::<_, ()>(json!("open"))
                    });
                    assert_eq!(answer, Ok(json!("open")));
                });
            }
        });
        assert_eq!(asked.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn an_answer_from_before_the_change_is_asked_again() {
        let dir = tempfile::tempdir().unwrap();
        let ask = |since, answer: &str| {
            share(dir.path(), "o/r#1", since, |last| {
                Ok::<_, ()>(json!([answer, last]))
            })
            .unwrap()
        };
        assert_eq!(ask(0, "first"), json!(["first", null]));
        assert_eq!(ask(0, "second"), json!(["first", null]));
        let later = crate::github_calls::now_ms() + 60_000;
        assert_eq!(ask(later, "third"), json!(["third", ["first", null]]));
        // A failure is not kept.
        let failed = share(dir.path(), "o/r#1", later, |_| Err("offline"));
        assert_eq!(failed, Err("offline"));
        assert_eq!(ask(0, "fourth")[0], "third");
    }

    #[test]
    fn enterprise_tokens_separate_cached_answers_on_the_same_host() {
        let signed_in = |variable: &str, token: &str| {
            identity(|name| match name {
                "GH_HOST" => Some("github.example.com".into()),
                name if name == variable => Some(token.into()),
                _ => None,
            })
        };
        for variable in ["GH_ENTERPRISE_TOKEN", "GITHUB_ENTERPRISE_TOKEN"] {
            assert_ne!(signed_in(variable, "one"), signed_in(variable, "two"));
        }
    }

    #[test]
    fn another_account_is_told_apart() {
        let one = identity(|name| (name == "GH_TOKEN").then(|| "a".into()));
        let other = identity(|name| (name == "GITHUB_TOKEN").then(|| "a".into()));
        assert_ne!(one, other);
        assert_ne!(one, identity(|_| None));

        // `gh auth switch` changes only its own file.
        let home = tempfile::tempdir().unwrap();
        let config = home.path().join(".config").join("gh");
        fs::create_dir_all(&config).unwrap();
        let as_user = |user: &str| {
            let hosts = format!("github.com:\n    user: {user}\n");
            fs::write(config.join("hosts.yml"), hosts).unwrap();
            identity(|name| (name == "HOME").then(|| home.path().into()))
        };
        let mona = as_user("mona");
        assert_ne!(mona, as_user("sam"));
        assert_eq!(mona, as_user("mona"));
    }
}
