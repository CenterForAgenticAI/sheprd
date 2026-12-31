//! What Git runs in place of `ssh-keygen` in Sheprd's chats
//! (`gpg.ssh.program`). Signing a commit or tag asks the daemon, which asks
//! a paired device; anything else, and everything when no device signs here,
//! goes to the program the person's own settings name.
//!
//! Git waits for this process without a limit. It ends when an answer
//! comes, when the wait is over, or when the `git` that started it does.

mod confirm;
mod own;
mod proof;

use crate::control::{
    self, Response,
    commit_key::{self, Store, System},
    signing::{
        Answer, Ask, PATIENCE, Submission,
        object::{Kind, Signable},
    },
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use sheprd_client::link::ops::{Approval, CommitKeyHeld, HeldKey};
use std::{
    ffi::{OsStr, OsString},
    fs, io,
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    thread,
    time::{Duration, Instant},
};

/// What the chat added to `GIT_CONFIG_PARAMETERS`, left out to read the
/// person's own settings.
pub const CONFIG_ENV: &str = "SHEPRD_SIGNING_CONFIG";
/// The daemon's state directory, as the chat found it.
pub const STATE_ENV: &str = "SHEPRD_SIGNING_STATE";
/// Pause before asking again a daemon that did not answer.
const RETRY: Duration = Duration::from_secs(1);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("too many commits already wait for a signature; answer those first")]
    Busy,
    #[error("the person denied this signature")]
    Denied,
    #[error(
        "the agents' signing key cannot be used on this computer; ask the person to tag from one that has it"
    )]
    Elsewhere,
    #[error("nobody signed this tag in 10 minutes")]
    Expired,
    #[error("could not read or write what Git asked to have signed")]
    Io(#[from] io::Error),
    #[error("no signing key is set up in Git")]
    NoKey,
    #[error("the git that asked for this signature ended")]
    Orphaned,
    #[error(
        "commits wait for the person's approval, and this chat runs an older Sheprd that cannot ask for it; ask the person to restart the chat"
    )]
    Outdated,
    #[error(
        "commits are signed on the person's phone, and none that signs is paired with this computer, or its Sheprd remote control is not running; no commit was made and your changes are still staged, so stop and ask the person"
    )]
    Phoneless,
    #[error(
        "could not read how the person wants commits signed on this computer, so nothing was signed; ask them to check Settings > Commit signing"
    )]
    Record(#[from] commit_key::Error),
    #[error("only commits and tags are signed on a paired device")]
    Refused,
    #[error(
        "nobody signed this on their phone in 10 minutes, so nothing was committed and your changes are still staged; stop and tell the person, who can have you commit again"
    )]
    Unanswered,
    #[error("the remote control daemon gave an answer of the wrong kind")]
    Unexpected,
    // keep-sorted end
}

/// What the daemon's answers came to.
enum Asked {
    Signed(String),
    Unsigned,
    /// No daemon, or no device that signs.
    Nobody,
}

/// Runs as `ssh-keygen` would with `args`.
pub fn run(args: &[OsString]) -> ExitCode {
    let Some(buffer) = signing(args) else {
        return own::pass(args);
    };
    let code = sign(args, &buffer).unwrap_or_else(|error| {
        // Git shows this to whoever ran it.
        eprintln!("Sheprd: {error}");
        1
    });
    if code != 0 && fs::read(&buffer).is_ok_and(|object| object.starts_with(b"object ")) {
        return no_tag(code, &buffer);
    }
    ExitCode::from(code)
}

/// Ends with `code`, so that the `git` asking makes no tag. Before 2.45 it
/// takes a failed SSH signature for an empty one, and makes the tag
/// unsigned. Saying it worked and leaving no signature to read stops it
/// instead, though it then hides why; before 2.39 not even that does.
fn no_tag(code: u8, buffer: &Path) -> ExitCode {
    // What a program that failed may have begun to write.
    let _ = fs::remove_file(signature_file(buffer));
    // Git puts its own folder first in `PATH` for what it runs, so this is
    // the one that asked, whichever others are installed.
    match git(&["version"]).as_deref().and_then(version) {
        Some(version) if version < (2, 39) => {
            #[cfg(unix)]
            if let Some(git) = parent().filter(|pid| is_git(*pid)) {
                let _ = rustix::process::kill_process(git, rustix::process::Signal::TERM);
            }
            ExitCode::from(code)
        }
        Some(version) if version < (2, 45) => ExitCode::SUCCESS,
        _ => ExitCode::from(code),
    }
}

/// Whether `pid` runs `git`: once that one is killed, this process's parent
/// is whatever runs the person's session.
#[cfg(unix)]
fn is_git(pid: rustix::process::Pid) -> bool {
    let pid = pid.as_raw_nonzero().to_string();
    output(sheprd_client::new_command("ps").args(["-o", "comm=", "-p", &pid]))
        .is_some_and(|name| Path::new(&name).file_name() == Some(OsStr::new("git")))
}

/// The first two numbers of `git version 2.43.0`.
fn version(text: &str) -> Option<(u32, u32)> {
    let mut numbers = text.strip_prefix("git version ")?.split('.');
    Some((numbers.next()?.parse().ok()?, numbers.next()?.parse().ok()?))
}

/// The file to sign, when Git asks for its own kind of signature.
fn signing(args: &[OsString]) -> Option<PathBuf> {
    let is = |index: usize, word: &str| args.get(index).is_some_and(|arg| arg == word);
    if !(is(0, "-Y") && is(1, "sign") && is(2, "-n") && is(3, "git")) {
        return None;
    }
    args.last()
        .filter(|last| args.len() > 4 && !last.as_encoded_bytes().starts_with(b"-"))
        .map(PathBuf::from)
}

/// The exit code to give Git.
fn sign(args: &[OsString], buffer: &Path) -> Result<u8, Error> {
    let object = fs::read(buffer)?;
    // A signed push's certificate: GitHub does not use it, and a device
    // signs only what it can describe.
    let signable = Signable::parse(&object).ok_or(Error::Refused)?;
    let tag = matches!(signable.kind, Kind::Tag { .. });
    // Sheprd's setting covers every repository the chat enters, and Git puts
    // it before the one a repository made for itself.
    if !tag && own::never_asked() && own::declined() {
        fs::write(signature_file(buffer), "")?;
        return Ok(0);
    }
    // The key made in Settings signs here, at once or once the person says so.
    let ours = agents_key(&object, &signable)?;
    match ours {
        Agents::Signed(signature) => {
            fs::write(signature_file(buffer), signature)?;
            return Ok(0);
        }
        Agents::Silence if tag => return Err(Error::Expired),
        Agents::Silence => {
            fs::write(signature_file(buffer), "")?;
            return Ok(0);
        }
        Agents::Phone | Agents::Elsewhere | Agents::Unset => {}
    }
    let required = matches!(ours, Agents::Phone);
    let submission = Submission {
        object: STANDARD.encode(&object),
        folder: std::env::current_dir()?.to_string_lossy().into_owned(),
        repository: repository(),
        branch: git(&["symbolic-ref", "--quiet", "--short", "HEAD"]),
        chat: std::env::var(sheprd_chat_protocol::AGENT_CHAT_ENV).ok(),
        required,
        proof: proof::collect(&signable).unwrap_or_default(),
    };
    let signature = match ask(submission)? {
        // Never the person's own program, nor an unsigned commit: they chose
        // to have none that their phone did not sign.
        Asked::Nobody if required => return Err(Error::Phoneless),
        Asked::Unsigned if required => return Err(Error::Unanswered),
        // The person chose the agents' key, which this computer has no safe
        // place for, over their own; a commit goes without a signature.
        Asked::Nobody if matches!(ours, Agents::Elsewhere) => {
            if tag {
                return Err(Error::Elsewhere);
            }
            String::new()
        }
        // The agents' key was removed while this chat ran. Only Sheprd
        // asked for signatures here, so the commit goes without one.
        Asked::Nobody if !tag && own::never_asked() => String::new(),
        Asked::Nobody => return own::sign(args, buffer, &object),
        Asked::Signed(signature) => signature,
        Asked::Unsigned if tag => return Err(Error::Expired),
        // Git writes a commit with no signature for an empty one. It drops
        // what its signing program says on success, so the chat's own
        // instructions tell the agent what an unsigned commit means.
        Asked::Unsigned => String::new(),
    };
    fs::write(signature_file(buffer), signature)?;
    Ok(0)
}

/// Where Git reads the signature of `buffer`.
fn signature_file(buffer: &Path) -> PathBuf {
    let mut name = buffer.as_os_str().to_owned();
    name.push(".sig");
    PathBuf::from(name)
}

/// The daemon's state directory.
fn state_dir() -> Option<PathBuf> {
    std::env::var_os(STATE_ENV)
        .map(PathBuf::from)
        .or_else(crate::app::enroll::default_state_dir)
}

/// Where the daemon's control endpoint is.
fn endpoint() -> Option<PathBuf> {
    state_dir().map(|dir| control::address(&dir))
}

/// What the key made in Settings did.
enum Agents {
    Signed(String),
    /// The person wants to be asked, and nobody answered.
    Silence,
    /// The person signs on their phone, so no computer has one.
    Phone,
    /// There is one, but it is not kept here, or did not open.
    Elsewhere,
    Unset,
}

fn agents_key(object: &[u8], signable: &Signable<'_>) -> Result<Agents, Error> {
    let Some(dir) = state_dir().map(|dir| dir.join("signing")) else {
        return Ok(Agents::Unset);
    };
    let store = Store::new(dir, System::Agents);
    // One that cannot be read may say that only the phone signs.
    let Some(held) = store.held()? else {
        return Ok(Agents::Unset);
    };
    if held.mode.approval == Approval::Phone {
        return Ok(Agents::Phone);
    }
    let signed = with_key(&store, &held, object, signable)?;
    // The person may have had their phone take over while this waited.
    let now = store.held()?;
    if now.is_some_and(|now| now.mode.approval == Approval::Phone) {
        return Ok(Agents::Phone);
    }
    Ok(signed)
}

/// Signs with the copy `held` here, at once or once the person says so.
fn with_key(
    store: &Store<System>,
    held: &CommitKeyHeld,
    object: &[u8],
    signable: &Signable<'_>,
) -> Result<Agents, Error> {
    match held.key {
        HeldKey::Removed { .. } => return Ok(Agents::Unset),
        HeldKey::Known { .. } => return Ok(Agents::Elsewhere),
        HeldKey::Holds { .. } => {}
    }
    if held.mode.approval == Approval::Ask {
        let branch = git(&["symbolic-ref", "--quiet", "--short", "HEAD"]);
        let ask = confirm::describe(signable, repository(), branch, changes(&signable.kind));
        let parent = parent();
        match confirm::ask(ask, || parent == self::parent()) {
            confirm::Word::Sign => {}
            confirm::Word::Deny => return Err(Error::Denied),
            confirm::Word::Busy => return Err(Error::Busy),
            confirm::Word::Outdated => return Err(Error::Outdated),
            confirm::Word::Silence if parent != self::parent() => return Err(Error::Orphaned),
            confirm::Word::Silence => return Ok(Agents::Silence),
        }
    }
    Ok(match store.sign(object) {
        Ok(Some(signature)) => Agents::Signed(signature),
        Ok(None) => Agents::Elsewhere,
        Err(error) => {
            eprintln!("Sheprd: {error}");
            Agents::Elsewhere
        }
    })
}

fn ask(submission: Submission) -> Result<Asked, Error> {
    let Some(address) = endpoint() else {
        return Ok(Asked::Nobody);
    };
    let parent = parent();
    let start = Instant::now();
    let submit = Ask::Submit(Box::new(submission));
    let mut waiting: Option<String> = None;
    loop {
        let next = waiting
            .as_ref()
            .map_or_else(|| submit.clone(), |id| Ask::Wait { id: id.clone() });
        let answer = match control::request(&address, &control::Request::Signing(next)) {
            Ok(Response::Signing(answer)) => Some(answer),
            Ok(_) => return Err(Error::Unexpected),
            // An older daemon, or none.
            Err(_) if waiting.is_none() => return Ok(Asked::Nobody),
            Err(_) => None,
        };
        if parent != self::parent() {
            if let Some(id) = waiting {
                let gone = control::Request::Signing(Ask::Withdraw { id });
                let _ = control::request(&address, &gone);
            }
            return Err(Error::Orphaned);
        }
        match answer {
            Some(Answer::Pending { id }) => waiting = Some(id),
            Some(Answer::Signed { signature }) => return Ok(Asked::Signed(signature)),
            Some(Answer::Denied) => return Err(Error::Denied),
            Some(Answer::Expired) => return Ok(Asked::Unsigned),
            Some(Answer::Off) => return Ok(Asked::Nobody),
            Some(Answer::Busy) => return Err(Error::Busy),
            Some(Answer::Refused) => return Err(Error::Refused),
            Some(Answer::Status { .. }) => return Err(Error::Unexpected),
            // The daemon restarted: ask it anew, within the same wait.
            Some(Answer::Unknown) | None if start.elapsed() < PATIENCE => {
                thread::sleep(RETRY);
                if answer.is_some() {
                    waiting = None;
                }
            }
            Some(Answer::Unknown) | None => return Ok(Asked::Unsigned),
        }
    }
}

/// The process that started this one: another once that one ends.
#[cfg(unix)]
fn parent() -> Option<rustix::process::Pid> {
    rustix::process::getppid()
}

/// Windows has no such answer, and chats there do not use this helper.
#[cfg(not(unix))]
fn parent() -> u32 {
    0
}

/// What a commit changes from its first parent, as `3 files changed, …`.
fn changes(kind: &Kind<'_>) -> Option<String> {
    let Kind::Commit { tree, parents, .. } = kind else {
        return None;
    };
    git(&["diff", "--shortstat", parents.first()?, tree])
}

/// `origin`'s repository, as `owner/name`, or else the working tree's name.
fn repository() -> Option<String> {
    let named = git(&["remote", "get-url", "origin"]).and_then(|url| {
        let url = url.trim_end_matches('/').trim_end_matches(".git");
        let mut parts = url.rsplit(['/', ':']);
        let name = parts.next().filter(|name| !name.is_empty())?;
        Some(match parts.next().filter(|owner| !owner.is_empty()) {
            Some(owner) => format!("{owner}/{name}"),
            None => name.to_owned(),
        })
    });
    named.or_else(|| {
        let root = git(&["rev-parse", "--show-toplevel"])?;
        Some(Path::new(&root).file_name()?.to_string_lossy().into_owned())
    })
}

/// What `git ARGS` prints, trimmed; `None` when it fails or says nothing.
fn git<S: AsRef<OsStr>>(args: &[S]) -> Option<String> {
    output(sheprd_client::new_command("git").args(args))
}

fn output(command: &mut Command) -> Option<String> {
    let output = command
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    let text = text.trim();
    (output.status.success() && !text.is_empty()).then(|| text.to_owned())
}

/// Prints the key Git is told it signs with (`gpg.ssh.defaultKeyCommand`).
/// Only its presence matters: the signature names the key that made it.
pub fn print_key() -> ExitCode {
    let asked = endpoint().and_then(|address| {
        control::request(&address, &control::Request::Signing(Ask::Status)).ok()
    });
    let key = match asked {
        Some(Response::Signing(Answer::Status { devices })) => {
            devices.into_iter().next().map(|device| device.key)
        }
        _ => None,
    };
    // Git then runs the helper, which falls back to the person's own key.
    let key = key.unwrap_or_else(|| "ssh-none AAAA".to_owned());
    println!("key::{key}");
    ExitCode::SUCCESS
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    #[test]
    fn reads_gits_version() {
        use super::version;
        assert_eq!(version("git version 2.43.0"), Some((2, 43)));
        assert_eq!(version("git version 2.54.0 (Apple Git-157)"), Some((2, 54)));
        assert_eq!(version("git version 2.56.1.windows.1"), Some((2, 56)));
        assert_eq!(version("git version 3.0-rc1"), None);
        assert_eq!(version("something else"), None);
    }
}
