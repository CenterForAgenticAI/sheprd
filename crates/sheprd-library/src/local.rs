//! This host as the library records it: its identity, the repository a chat
//! is in, which addresses are safe to keep, and the import of the threads it
//! kept before. The chats, the app, and the phones' daemon share it, so each
//! records alike and whichever runs first imports.
use std::{path::Path, time::Duration};

use sheprd_traces::redact::Redactor;

use crate::{Host, Library, Result, import};

/// Refuses addresses that hold what the redactor takes for a secret, as a
/// signed one does.
pub struct Secrets(Redactor);

impl Default for Secrets {
    fn default() -> Self {
        Self(Redactor::new(None))
    }
}

impl Secrets {
    pub fn allow(&self, url: &str) -> bool {
        self.0.redact(url) == url
    }
}

/// This computer, as Traces names it.
pub fn host() -> Option<Host> {
    let traces = sheprd_traces::path()?;
    let host = sheprd_traces::Host::local(traces.parent()?).ok()?;
    Some(Host {
        id: host.id,
        label: host.label,
    })
}

/// The name of the repository `cwd` is in, whichever worktree that is.
pub fn repository(cwd: &Path) -> Option<String> {
    let common = sheprd_memory::Checkout::find(cwd).ok()?.common_dir;
    let named = if common.file_name()? == ".git" {
        common.parent()?
    } else {
        &common
    };
    let name = named.file_name()?.to_str()?;
    Some(name.strip_suffix(".git").unwrap_or(name).to_owned())
}

/// Takes in the threads kept in `dir` before the library was, going on
/// from where an earlier call stopped; `limit` bounds this one.
pub fn import(
    library: &mut Library,
    host: &Host,
    dir: Option<&Path>,
    limit: Option<Duration>,
) -> Result<usize> {
    let Some(dir) = dir else { return Ok(0) };
    let secrets = Secrets::default();
    import::threads(library, host, dir, limit, repository, |url| {
        secrets.allow(url)
    })
}

/// [`import`] of this host's own threads into its library at `path`, for a
/// program that starts before any chat does.
pub fn import_kept(path: &Path) -> Result<usize> {
    let (Some(host), Some(dir)) = (host(), sheprd_chat_protocol::thread::threads_dir()) else {
        return Ok(0);
    };
    if !dir.is_dir() {
        return Ok(0);
    }
    import(&mut Library::open(path)?, &host, Some(&dir), None)
}
