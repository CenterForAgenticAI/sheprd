//! The tools disk: a tar archive the guest unpacks as it boots, so the shared
//! base needs no changes and a sandbox always runs this build's agent.

use crate::Name;
use sha2::{Digest as _, Sha256};
use std::{
    fmt::Write as _,
    fs::File,
    io::{self, Write as _},
    path::Path,
};

macro_rules! agent_file {
    ($path:literal) => {
        include_bytes!(concat!("../../../../../linux/sheprd-machine-agent/", $path))
    };
}

const FILES: &[(&str, u32, &[u8])] = &[
    ("init", 0o755, agent_file!("sandbox/init")),
    ("stop", 0o755, agent_file!("sandbox/stop")),
    ("agent/agent.py", 0o644, agent_file!("agent.py")),
    ("agent/forward.py", 0o644, agent_file!("forward.py")),
    ("agent/network.py", 0o644, agent_file!("network.py")),
    ("agent/stream.py", 0o644, agent_file!("stream.py")),
    ("agent/wayland.py", 0o644, agent_file!("wayland.py")),
];

/// Writes the tools disk of sandbox `name` to `path`.
pub fn write(path: &Path, name: &Name, identity: &[u8]) -> io::Result<()> {
    let mut archive = tar::Builder::new(File::create(path)?);
    let mut add = |file: &str, mode: u32, bytes: &[u8]| {
        let mut header = tar::Header::new_gnu();
        header.set_size(bytes.len() as u64);
        header.set_mode(mode);
        archive.append_data(&mut header, file, bytes)
    };
    for &(file, mode, bytes) in FILES {
        add(file, mode, bytes)?;
    }
    add("name", 0o644, format!("{name}\n").as_bytes())?;
    add("machine-id", 0o444, machine_id(identity).as_bytes())?;
    archive.into_inner()?.flush()
}

/// The guest's `/etc/machine-id`, which follows the machine's identity: a
/// clone gets one of its own, and a restart keeps it.
fn machine_id(identity: &[u8]) -> String {
    let mut id = String::with_capacity(33);
    for byte in &Sha256::digest(identity)[..16] {
        let _ = write!(id, "{byte:02x}");
    }
    id.push('\n');
    id
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::{collections::BTreeMap, io::Read as _};

    #[test]
    fn holds_the_agent_and_who_the_sandbox_is_in_whole_sectors() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tools.tar");
        let name = Name::try_from("box-2".to_owned()).unwrap();
        write(&path, &name, b"identity").unwrap();
        // Firecracker ignores what is past the last whole sector of a disk.
        assert_eq!(std::fs::metadata(&path).unwrap().len() % 512, 0);

        let mut files = BTreeMap::new();
        for entry in tar::Archive::new(File::open(&path).unwrap())
            .entries()
            .unwrap()
        {
            let mut entry = entry.unwrap();
            let file = entry.path().unwrap().display().to_string();
            let mode = entry.header().mode().unwrap();
            let mut text = String::new();
            entry.read_to_string(&mut text).unwrap();
            files.insert(file, (mode, text));
        }
        assert_eq!(files["name"].1, "box-2\n");
        assert_eq!(files["init"].0, 0o755);
        assert_eq!(files["stop"].0, 0o755);
        assert!(files["agent/agent.py"].1.contains("def serve_vsock"));
        assert_eq!(files["agent/forward.py"].0, 0o644);
        assert_eq!(files["agent/network.py"].0, 0o644);
    }

    #[test]
    fn machine_ids_differ_between_clones_and_last_between_starts() {
        let id = machine_id(b"one");
        assert_eq!(id.len(), 33);
        assert_eq!(id, machine_id(b"one"));
        assert_ne!(id, machine_id(b"two"));
    }
}
