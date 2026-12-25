//! A password sent to authorize a Linux package update, typed in another
//! Sheprd that reaches this computer when no one is at its screen to answer
//! the system authentication prompt.
//!
//! The app hands it to the install helper on that helper's stdin, one line
//! each: `1` or `0` for whether the computer should stop asking for Sheprd
//! updates, then the password. Nothing writes it anywhere else, and every
//! copy is wiped when dropped. One that waits for an install to start is
//! kept at most [`KEEP`].

use std::{
    io::{BufRead, Write},
    process::ChildStdin,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

/// How long a password sent before its install starts is kept.
const KEEP: Duration = Duration::from_secs(30 * 60);
/// The longest line a helper reads: far past any real password.
pub(crate) const LINE_LIMIT: u64 = 4096;

/// A password for the package transaction.
pub struct Credential {
    pub(crate) password: Zeroizing<String>,
    /// Allow this user's later Sheprd updates without a password.
    pub(crate) remember: bool,
}

impl Credential {
    /// `None` for an empty password, or one with a line break, which no
    /// prompt takes.
    pub fn new(password: Zeroizing<String>, remember: bool) -> Option<Self> {
        (!password.is_empty() && !password.contains(['\n', '\r', '\0']))
            .then_some(Self { password, remember })
    }

    fn line(&self) -> Zeroizing<Vec<u8>> {
        let mut line = Zeroizing::new(Vec::with_capacity(self.password.len() + 2));
        line.push(if self.remember { b'1' } else { b'0' });
        line.extend_from_slice(self.password.as_bytes());
        line.push(b'\n');
        line
    }

    /// The next credential on `reader`, `None` at its end. A malformed or
    /// overlong line is skipped.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn read(reader: &mut impl BufRead) -> Option<Self> {
        loop {
            let mut line = Zeroizing::new(Vec::new());
            let read = std::io::Read::take(&mut *reader, LINE_LIMIT)
                .read_until(b'\n', &mut line)
                .ok()?;
            if read == 0 {
                return None;
            }
            if line.last() != Some(&b'\n') {
                // Overlong: drop the rest of it.
                if read as u64 == LINE_LIMIT {
                    let mut rest = Zeroizing::new(Vec::new());
                    if reader.read_until(b'\n', &mut rest).ok()? == 0 {
                        return None;
                    }
                    continue;
                }
                return None;
            }
            line.pop();
            let remember = match line.first() {
                Some(b'1') => true,
                Some(b'0') => false,
                _ => continue,
            };
            let Ok(password) = std::str::from_utf8(&line[1..]) else {
                continue;
            };
            if let Some(credential) = Self::new(Zeroizing::new(password.to_owned()), remember) {
                return Some(credential);
            }
        }
    }
}

impl std::fmt::Debug for Credential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credential")
            .field("remember", &self.remember)
            .finish_non_exhaustive()
    }
}

#[derive(Default)]
struct Slot {
    /// Sent before an install started, and when.
    pending: Option<(Credential, Instant)>,
    /// The running install helper's stdin.
    helper: Option<ChildStdin>,
}

/// Where the app leaves a password for the install it runs, or is about to.
#[derive(Clone, Default)]
pub(crate) struct Authorizer(Arc<Mutex<Slot>>);

impl Authorizer {
    /// Hands `credential` to the running install helper, or keeps it for
    /// the next one.
    pub(crate) fn send(&self, credential: Credential) {
        let mut slot = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(helper) = slot.helper.as_mut() {
            if helper.write_all(&credential.line()).is_ok() && helper.flush().is_ok() {
                return;
            }
            slot.helper = None;
        }
        slot.pending = Some((credential, Instant::now()));
    }

    /// An install helper started: it gets a password sent for it, and any
    /// sent while it runs.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn attach(&self, mut helper: ChildStdin) {
        let mut slot = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((credential, at)) = slot.pending.take()
            && at.elapsed() < KEEP
            && (helper.write_all(&credential.line()).is_err() || helper.flush().is_err())
        {
            return;
        }
        slot.helper = Some(helper);
    }

    /// Drops a password no install took in [`KEEP`].
    pub(crate) fn expire(&self) {
        let mut slot = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if slot
            .pending
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() >= KEEP)
        {
            slot.pending = None;
        }
    }

    /// The install ended, or never will: nothing sent for it is kept.
    pub(crate) fn clear(&self) {
        let mut slot = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        slot.pending = None;
        slot.helper = None;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn read_all(bytes: &[u8]) -> Vec<(String, bool)> {
        let mut reader = std::io::Cursor::new(bytes.to_vec());
        std::iter::from_fn(|| Credential::read(&mut reader))
            .map(|credential| (credential.password.to_string(), credential.remember))
            .collect()
    }

    #[test]
    fn a_line_round_trips() {
        let credential = Credential::new(Zeroizing::new("p ä:ss".into()), true).unwrap();
        let line = credential.line();
        assert_eq!(read_all(&line), [("p ä:ss".to_owned(), true)]);
    }

    #[test]
    fn malformed_and_overlong_lines_are_skipped() {
        let mut bytes = b"x-bad\n0\n".to_vec();
        bytes.extend(std::iter::repeat_n(b'a', LINE_LIMIT as usize + 10));
        bytes.extend_from_slice(b"\n0second\n");
        assert_eq!(read_all(&bytes), [("second".to_owned(), false)]);
    }

    #[test]
    fn a_line_without_its_end_is_not_taken() {
        assert!(read_all(b"0partial").is_empty());
    }

    #[test]
    fn empty_or_multiline_passwords_are_refused() {
        assert!(Credential::new(Zeroizing::new(String::new()), false).is_none());
        assert!(Credential::new(Zeroizing::new("a\nb".into()), false).is_none());
    }

    #[test]
    fn debug_never_shows_the_password() {
        let credential = Credential::new(Zeroizing::new("hunter2".into()), false).unwrap();
        assert!(!format!("{credential:?}").contains("hunter2"));
    }
}
