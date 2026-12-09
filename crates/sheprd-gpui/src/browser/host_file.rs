//! A page an agent wrote on another host, shown in a tab of this window.
//! The window cannot read the host's disk, so each request the page makes,
//! for itself or a file beside it, is fetched on demand through the host's
//! existing authenticated connection (`teleport::Host::stream`, the shared
//! SSH channel, the cloud connector, or `wsl.exe`), as a small script that
//! prints one file of the page's folder and nothing else.
//!
//! The host enforces the folder, since only it can resolve links: the
//! script refuses a folder that resolves to `/` or holds the home directory,
//! a file whose folder resolves outside the page's, a symbolic link, and
//! anything but a regular readable file within [`MAX_FILE_BYTES`], and reads
//! the file from the handle it checked. Names are
//! checked here first, so none holds `..`, a hidden component, or a control
//! character. What comes back is untrusted page content, served under the
//! same preview scheme, headers, and web-origin refusal as a local page.
use super::local_files::{ServedFile, content_type};
use super::location::{PREVIEW_ORIGINS, SEGMENT, decode_entry, plain_component};
use sheprd_client::{ConnectTarget, ScriptLimits, shell_quote};
use std::{collections::HashMap, path::Path, sync::atomic::AtomicBool, time::Duration};

/// The most one file of a host's page may hold.
pub(crate) const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
/// The most one load of a host's page, with every file it asks for, may
/// fetch; the page's own document starts a new load.
pub(crate) const MAX_PAGE_BYTES: u64 = 128 * 1024 * 1024;
/// How long a fetch may go without output before it is stopped.
const IDLE: Duration = Duration::from_secs(20);
/// Longest path accepted for a folder.
const MAX_PATH: usize = 4096;
/// Longest endpoint ID accepted.
const MAX_ENDPOINT: usize = 256;

/// A file in a folder on the host of `endpoint`, which the window's tabs
/// name it by. Saved with the tabs, so it is checked again whenever read.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "SavedHostFile")]
pub(crate) struct HostFile {
    endpoint: String,
    /// An absolute POSIX path, without a trailing `/`.
    root: String,
    /// Relative to `root`, `/`-separated.
    entry: String,
}

#[derive(serde::Deserialize)]
struct SavedHostFile {
    endpoint: String,
    root: String,
    entry: String,
}

impl TryFrom<SavedHostFile> for HostFile {
    type Error = crate::Error;

    fn try_from(saved: SavedHostFile) -> crate::Result<Self> {
        Self::checked(saved.endpoint, saved.root, saved.entry)
    }
}

/// Whether `root` is an absolute POSIX folder of plain, visible names other
/// than `/` itself.
fn valid_root(root: &str) -> bool {
    root.len() <= MAX_PATH
        && root
            .strip_prefix('/')
            .is_some_and(|rest| !rest.is_empty() && rest.split('/').all(plain_component))
}

impl HostFile {
    fn checked(endpoint: String, root: String, entry: String) -> crate::Result<Self> {
        let endpoint_ok = !endpoint.is_empty()
            && endpoint.len() <= MAX_ENDPOINT
            && !endpoint
                .chars()
                .any(|c| c.is_control() || c.is_whitespace());
        if !endpoint_ok
            || !valid_root(&root)
            || entry.is_empty()
            || !entry.split('/').all(plain_component)
        {
            return Err(crate::Error::InvalidLocalPage);
        }
        Ok(Self {
            endpoint,
            root,
            entry,
        })
    }

    /// The file at `path` on `endpoint`'s host, served from its folder.
    /// `path` is the absolute path the host's agent gave, with `%XX`
    /// escapes for bytes its request could not carry.
    pub(crate) fn from_path(endpoint: &str, path: &str) -> crate::Result<Self> {
        let path = percent_encoding::percent_decode_str(path)
            .decode_utf8()
            .map_err(|_| crate::Error::InvalidLocalPage)?;
        let (root, name) = path
            .rsplit_once('/')
            .ok_or(crate::Error::InvalidLocalPage)?;
        Self::checked(endpoint.to_owned(), root.to_owned(), name.to_owned())
    }

    pub(crate) fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// The folder served and the `/`-separated file in it.
    pub(crate) fn served(&self) -> (&str, &str) {
        (&self.root, &self.entry)
    }

    /// The file's path on its host.
    pub(crate) fn path(&self) -> String {
        format!("{}/{}", self.root, self.entry)
    }

    /// The file's own name, for the tab's title.
    pub(crate) fn name(&self) -> &str {
        self.entry.rsplit('/').next().unwrap_or_default()
    }

    /// Another file of the same folder, as a page that navigated reports it.
    pub(super) fn sibling(&self, encoded: &str) -> Option<Self> {
        let entry = decode_entry(encoded.split(['?', '#']).next().unwrap_or_default())?;
        Some(Self {
            entry,
            ..self.clone()
        })
    }

    pub(super) fn page_url(&self) -> String {
        let entry: Vec<String> = self
            .entry
            .split('/')
            .map(|part| percent_encoding::utf8_percent_encode(part, SEGMENT).to_string())
            .collect();
        format!("{}{}", PREVIEW_ORIGINS[0], entry.join("/"))
    }

    /// The address `browser open` on the host gives for this file, with
    /// `%`, spaces, and anything outside printable ASCII escaped, so it
    /// survives a request's labels and splits.
    pub(crate) fn address(path: &str) -> String {
        const ESCAPED: &percent_encoding::AsciiSet =
            &percent_encoding::CONTROLS.add(b' ').add(b'%');
        percent_encoding::utf8_percent_encode(path, ESCAPED).to_string()
    }
}

/// Whether this computer can fetch a page from `target`'s host: SSH and
/// cloud hosts through a POSIX shell here, WSL through `wsl.exe`.
pub(crate) fn reachable(target: &ConnectTarget) -> bool {
    match target {
        ConnectTarget::Ssh { .. } => cfg!(any(target_os = "linux", target_os = "macos")),
        #[cfg(feature = "cloud")]
        ConnectTarget::Cloud { .. } => cfg!(any(target_os = "linux", target_os = "macos")),
        ConnectTarget::Wsl { .. } => cfg!(windows),
        _ => false,
    }
}

/// What each load of a host's page may still fetch. A request is counted
/// against the load it was made under, which [`PageBudget::load`] names when
/// it is queued: a reload starts a new budget, and requests the previous
/// load left queued spend only what that load had left, never the new one's.
/// Older loads' requests are dropped. A fetch reserves the most it may take
/// before it starts and gives back what it did not use, so fetches running at
/// once never take more than [`MAX_PAGE_BYTES`] of one load between them.
#[derive(Debug, Default)]
pub(crate) struct PageBudget(std::sync::Mutex<Loads>);

#[derive(Debug, Default)]
struct Loads {
    current: Spent,
    previous: Option<Spent>,
}

#[derive(Clone, Copy, Debug, Default)]
struct Spent {
    load: u64,
    bytes: u64,
}

impl Loads {
    fn of(&mut self, load: u64) -> Option<&mut Spent> {
        if self.current.load == load {
            return Some(&mut self.current);
        }
        self.previous.as_mut().filter(|spent| spent.load == load)
    }
}

/// Bytes a fetch may take, from one load's budget.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Reserved {
    load: u64,
    pub(crate) bytes: u64,
}

impl PageBudget {
    fn loads(&self) -> std::sync::MutexGuard<'_, Loads> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The load a request made now belongs to.
    pub(crate) fn load(&self) -> u64 {
        self.loads().current.load
    }

    /// The page started loading again: at the top level, or reloaded.
    pub(crate) fn start_load(&self) {
        let mut loads = self.loads();
        loads.previous = Some(loads.current);
        loads.current = Spent {
            load: loads.current.load.wrapping_add(1),
            bytes: 0,
        };
    }

    /// Reserves up to one file's worth of what `load` has left: 413 when it
    /// has nothing left, 503 when it is older than the previous load.
    pub(crate) fn reserve(&self, load: u64) -> Result<Reserved, u16> {
        let mut loads = self.loads();
        let spent = loads.of(load).ok_or(503_u16)?;
        let bytes = MAX_PAGE_BYTES
            .saturating_sub(spent.bytes)
            .min(MAX_FILE_BYTES);
        if bytes == 0 {
            return Err(413);
        }
        spent.bytes += bytes;
        Ok(Reserved { load, bytes })
    }

    /// Gives back what a fetch reserved and did not use, to its own load.
    pub(crate) fn settle(&self, reserved: Reserved, used: u64) {
        if let Some(spent) = self.loads().of(reserved.load) {
            spent.bytes = spent
                .bytes
                .saturating_sub(reserved.bytes.saturating_sub(used));
        }
    }
}

/// The hosts of the endpoints windows connect to, by endpoint ID, so a page
/// created for a tab, or restored with it, knows where to fetch from. A tab
/// whose endpoint no window has is not served.
#[derive(Default)]
pub(crate) struct Hosts(HashMap<String, ConnectTarget>);

impl gpui::Global for Hosts {}

impl Hosts {
    /// Remembers `target` as `endpoint`'s host, when it can be fetched from.
    pub(crate) fn remember(&mut self, endpoint: &str, target: &ConnectTarget) {
        if !reachable(target) || self.0.get(endpoint) == Some(target) {
            return;
        }
        self.0.insert(endpoint.to_owned(), target.clone());
    }

    pub(crate) fn get(&self, endpoint: &str) -> Option<&ConnectTarget> {
        self.0.get(endpoint)
    }
}

/// The script that prints `entry` of `root` on the host: a status line,
/// `ok SIZE` followed by exactly SIZE bytes, or `missing`, `refused`, or
/// `large` alone. `root` and `entry` are already checked names; the script
/// resolves links and confines the file to the folder. The file is opened
/// once and read from that handle, which must be the very file its name
/// holds, not a link, by inode after opening: a name swapped for a link
/// between the checks and the read cannot lead out of the folder.
fn script(root: &str, entry: &str, max_bytes: u64) -> String {
    format!(
        // i18n: data
        r#"r={root}
e={entry}
m={max_bytes}
if ! cd -P -- "$r" 2>/dev/null; then echo missing; exit 0; fi
r=$(pwd -P)
if [ "$r" = / ]; then echo refused; exit 0; fi
h=$(cd -P -- "${{HOME:-/}}" 2>/dev/null && pwd -P || echo /)
case "$h/" in "$r"/*) echo refused; exit 0 ;; esac
f=$r/$e
if ! cd -P -- "${{f%/*}}" 2>/dev/null; then echo missing; exit 0; fi
d=$(pwd -P)
case "$d/" in "$r"/*) ;; *) echo refused; exit 0 ;; esac
b=${{f##*/}}
if [ -L "$b" ]; then echo refused; exit 0; fi
if [ ! -f "$b" ] || [ ! -r "$b" ]; then echo missing; exit 0; fi
# A file gone since the check ends the shell here, which reads as a bad
# gateway, never as content.
exec 3< "$b"
set -f
if [ -L "$b" ]; then echo refused; exit 0; fi
set -- $(ls -di -- "$b")
i=$1
set -- $(ls -diL /dev/fd/3)
if [ "$i" != "$1" ] || [ ! -f /dev/fd/3 ]; then echo refused; exit 0; fi
set -- $(ls -lL /dev/fd/3)
s=$5
if [ "$s" -gt "$m" ]; then echo large; exit 0; fi
printf 'ok %s\n' "$s"
exec cat <&3
"#,
        root = shell_quote(root),
        entry = shell_quote(entry),
    )
}

/// The file's bytes from the script's output, or the status a refusal
/// answers with. Anything but exactly the announced bytes is a bad gateway.
fn parse(mut output: Vec<u8>, max_bytes: u64) -> Result<Vec<u8>, u16> {
    let Some(end) = output.iter().position(|byte| *byte == b'\n') else {
        return Err(502);
    };
    let status = match std::str::from_utf8(&output[..end]) {
        Ok(status) => status.to_owned(),
        Err(_) => return Err(502),
    };
    match status.as_str() {
        "missing" => return Err(404),
        "refused" => return Err(403),
        "large" => return Err(413),
        _ => {}
    }
    let size = status
        .strip_prefix("ok ")
        .and_then(|size| size.parse::<u64>().ok())
        .ok_or(502_u16)?;
    if size > max_bytes {
        return Err(413);
    }
    output.drain(..=end);
    if output.len() as u64 != size {
        return Err(502);
    }
    Ok(output)
}

/// Fetches `request_path` of the page's folder `root` from `target`'s host,
/// at most `max_bytes` of it. Blocking: call only on a worker.
pub(super) fn fetch(
    target: &ConnectTarget,
    root: &str,
    request_path: &str,
    max_bytes: u64,
    cancelled: &AtomicBool,
) -> Result<ServedFile, u16> {
    let entry = request_path.trim_start_matches('/');
    let entry = if entry.is_empty() || entry.ends_with('/') {
        format!("{entry}index.html")
    } else {
        entry.to_owned()
    };
    let entry = decode_entry(&entry).ok_or(404_u16)?;
    if !valid_root(root) {
        return Err(403);
    }
    let host = sheprd_remote::teleport::Host::new(target).map_err(|_| 502_u16)?;
    let mut output = Vec::new();
    let limits = ScriptLimits {
        // The status line, then one byte past the limit, so an oversized
        // file reads as too large rather than as cut short.
        output: max_bytes + 64,
        idle: IDLE,
    };
    if let Err(error) = host.stream(
        &script(root, &entry, max_bytes),
        std::io::empty(),
        &mut output,
        limits,
        cancelled,
    ) {
        tracing::debug!(%error, "Could not fetch a file of a host's page");
        return Err(502);
    }
    let bytes = parse(output, max_bytes)?;
    let path = Path::new(&entry);
    if super::markdown::is_markdown(path) {
        let name = entry.rsplit('/').next().unwrap_or_default();
        return Ok(ServedFile {
            bytes: super::markdown::page(&String::from_utf8_lossy(&bytes), name).into_bytes(),
            content_type: "text/html; charset=utf-8",
            markdown: true,
        });
    }
    Ok(ServedFile {
        bytes,
        content_type: content_type(path),
        markdown: false,
    })
}

#[cfg(test)]
mod tests;
