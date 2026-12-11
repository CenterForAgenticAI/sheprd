//! The Git objects a device needs to list a commit's changed files itself:
//! its first parent, and the trees that differ. Their contents are not
//! sent, as a tree already names each file's hash. For a tag, the commit it
//! names.

use crate::control::signing::{
    GitObject, MAX_PROOF,
    object::{Kind, Signable},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{
    collections::{BTreeMap, HashSet},
    io::{BufRead as _, BufReader, Read as _, Write as _},
    process::{Child, ChildStdin, ChildStdout, Stdio},
};

/// How much is read, more than once for a folder named in several places:
/// without a limit, a few small trees could name files without end.
const MAX_READ: usize = 2 * MAX_PROOF;

/// `None` when the objects cannot be read or are more than [`MAX_PROOF`].
pub(super) fn collect(signable: &Signable<'_>) -> Option<Vec<GitObject>> {
    let mut reader = Reader::start()?;
    let collected = match &signable.kind {
        Kind::Commit { tree, parents, .. } => walk(&mut reader, tree, parents.first().copied()),
        // `None` for a tag of something else, which the device then says.
        Kind::Tag { object, .. } => reader
            .take(object, "commit")
            .map(|_| std::mem::take(&mut reader.taken)),
    };
    reader.stop();
    collected
}

fn walk(reader: &mut Reader, tree: &str, parent: Option<&str>) -> Option<Vec<GitObject>> {
    let mut old = None;
    if let Some(parent) = parent {
        let commit = reader.take(parent, "commit")?;
        let text = std::str::from_utf8(&commit).ok()?;
        old = Some(text.lines().next()?.strip_prefix("tree ")?.to_owned());
    }
    let mut pairs = vec![(old, Some(tree.to_owned()))];
    while let Some((old, new)) = pairs.pop() {
        if old == new {
            continue;
        }
        let mut folders = |id: Option<String>| match id {
            Some(id) => entries(&reader.take(&id, "tree")?, id.len() / 2),
            None => Some(BTreeMap::new()),
        };
        let (mut old, new) = (folders(old)?, folders(new)?);
        for (name, id) in new {
            let before = old.remove(&name);
            if before.as_ref() != Some(&id) {
                pairs.push((before, Some(id)));
            }
        }
        pairs.extend(old.into_values().map(|id| (Some(id), None)));
    }
    Some(std::mem::take(&mut reader.taken))
}

/// The folders a tree lists, by name.
fn entries(tree: &[u8], width: usize) -> Option<BTreeMap<Vec<u8>, String>> {
    let mut folders = BTreeMap::new();
    let mut rest = tree;
    while !rest.is_empty() {
        let space = rest.iter().position(|byte| *byte == b' ')?;
        let (mode, after) = rest.split_at(space);
        let after = &after[1..];
        let end = after.iter().position(|byte| *byte == 0)?;
        let (name, after) = after.split_at(end);
        let (id, after) = after[1..].split_at_checked(width)?;
        if mode == b"40000" {
            let id = id.iter().map(|byte| format!("{byte:02x}")).collect();
            folders.insert(name.to_vec(), id);
        }
        rest = after;
    }
    Some(folders)
}

/// `git cat-file --batch`, which answers one object after another.
struct Reader {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    left: usize,
    unread: usize,
    seen: HashSet<String>,
    taken: Vec<GitObject>,
}

impl Reader {
    fn start() -> Option<Self> {
        let mut child = sheprd_client::new_command("git")
            .args(["cat-file", "--batch"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let (input, output) = (child.stdin.take()?, child.stdout.take()?);
        Some(Self {
            child,
            input,
            output: BufReader::new(output),
            left: MAX_PROOF,
            unread: MAX_READ,
            seen: HashSet::new(),
            taken: Vec::new(),
        })
    }

    fn stop(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    /// Object `id`'s content, kept for the device once.
    fn take(&mut self, id: &str, kind: &str) -> Option<Vec<u8>> {
        writeln!(self.input, "{id}").ok()?;
        self.input.flush().ok()?;
        let mut header = String::new();
        self.output.read_line(&mut header).ok()?;
        let mut words = header.split_whitespace().skip(1);
        if words.next()? != kind {
            return None;
        }
        let size: usize = words.next()?.parse().ok()?;
        if size > self.left {
            return None;
        }
        self.unread = self.unread.checked_sub(size)?;
        let mut content = vec![0; size + 1];
        self.output.read_exact(&mut content).ok()?;
        content.pop();
        if self.seen.insert(id.to_owned()) {
            self.left -= size;
            self.taken.push(GitObject {
                kind: kind.to_owned(),
                data: STANDARD.encode(&content),
            });
        }
        Some(content)
    }
}
