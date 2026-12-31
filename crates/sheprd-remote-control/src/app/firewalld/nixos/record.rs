//! The exceptions Sheprd added to the NixOS firewall, one on each line. An
//! exception is recorded as pending before it is added, so one that lands
//! after its prompt was given up on is still found and removed.

use crate::app::firewalld::{Error, Result, nixos::LanRule};
use std::{fs, io, path::Path};

const RECORD: &str = "nixos-lan-rule";
const RECORD_TMP: &str = "nixos-lan-rule.tmp";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    /// Whether adding it is known to have worked.
    pub(super) granted: bool,
    pub(super) rule: LanRule,
}

impl Entry {
    fn line(self) -> String {
        let state = if self.granted { "granted" } else { "pending" };
        let rule = self.rule;
        format!(
            "{state} {:032x} {} {} {} {} {}\n",
            rule.generation, rule.changed, rule.network, rule.prefix, rule.address, rule.port
        )
    }

    fn parse(line: &str) -> Option<Self> {
        let mut fields = line.split_whitespace();
        let granted = match fields.next()? {
            "granted" => true,
            "pending" => false,
            _ => return None,
        };
        let rule = LanRule {
            generation: u128::from_str_radix(fields.next()?, 16).ok()?,
            changed: fields.next()?.parse().ok()?,
            network: fields.next()?.parse().ok()?,
            prefix: fields.next()?.parse().ok().filter(|prefix| *prefix <= 32)?,
            address: fields.next()?.parse().ok()?,
            port: fields.next()?.parse().ok()?,
        };
        fields.next().is_none().then_some(Self { granted, rule })
    }
}

pub(super) fn read(state: &Path) -> Result<Vec<Entry>> {
    let path = state.join(RECORD);
    match fs::read_to_string(&path) {
        Ok(text) => Ok(text.lines().filter_map(Entry::parse).collect()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(source) => Err(Error::Io {
            operation: "read",
            path,
            source,
        }),
    }
}

/// Replaces the record whole, so an interrupted write never loses it.
pub(super) fn write(state: &Path, entries: &[Entry]) -> Result<()> {
    let temp = state.join(RECORD_TMP);
    let text: String = entries.iter().map(|entry| entry.line()).collect();
    fs::write(&temp, text).map_err(|source| Error::Io {
        operation: "write",
        path: temp.clone(),
        source,
    })?;
    let path = state.join(RECORD);
    fs::rename(&temp, &path).map_err(|source| Error::Io {
        operation: "replace",
        path,
        source,
    })
}
