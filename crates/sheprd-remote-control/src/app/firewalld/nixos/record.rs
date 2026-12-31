//! The exceptions Sheprd added to the NixOS firewall, one on each line. An
//! exception is recorded as pending before it is added, so one that lands
//! after its prompt was given up on is still found and removed.

use crate::app::{
    firewalld::{
        Error, Result,
        nixos::{LanRule, Loaded},
    },
    interfaces::Subnet,
};
use std::{fs, io, path::Path};

const RECORD: &str = "nixos-lan-rule";
const RECORD_TMP: &str = "nixos-lan-rule.tmp";

/// What is known of an exception's place in the firewall.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Grant {
    /// Adding it worked.
    Confirmed,
    /// It may stand, or not.
    Pending,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub(super) grant: Grant,
    pub(super) rule: LanRule,
}

impl Entry {
    fn line(self) -> String {
        let state = match self.grant {
            Grant::Confirmed => "granted",
            Grant::Pending => "pending",
        };
        let rule = self.rule;
        format!(
            "{state} {:032x} {} {} {} {} {}\n",
            rule.loaded.generation,
            rule.loaded.changed,
            rule.subnet.network(),
            rule.subnet.prefix(),
            rule.address,
            rule.port
        )
    }

    fn parse(line: &str) -> Option<Self> {
        let mut fields = line.split_whitespace();
        let grant = match fields.next()? {
            "granted" => Grant::Confirmed,
            "pending" => Grant::Pending,
            _ => return None,
        };
        let rule = LanRule {
            loaded: Loaded {
                generation: u128::from_str_radix(fields.next()?, 16).ok()?,
                changed: fields.next()?.parse().ok()?,
            },
            subnet: Subnet::parse(fields.next()?.parse().ok()?, fields.next()?.parse().ok()?)?,
            address: fields.next()?.parse().ok()?,
            port: fields.next()?.parse().ok()?,
        };
        fields.next().is_none().then_some(Self { grant, rule })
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
