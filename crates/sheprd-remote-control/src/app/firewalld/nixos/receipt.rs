//! The rules Sheprd inserted, or may have, in the NixOS firewall. Each names
//! the firewall start it was inserted in: a reload drops the rule with its
//! chain, and the entry then says nothing about the active rules.

use super::{Active, LanRule};
use crate::app::firewalld::{Error, Result};
use std::{fs, io, path::Path};

const RECEIPT: &str = "nixos-lan-rule";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub(super) rule: LanRule,
    /// The insert was seen to succeed. An attempt that gave up may still
    /// have landed, so its rule is removed later but never relied on.
    pub(super) confirmed: bool,
}

impl Entry {
    fn line(self) -> String {
        let LanRule {
            address,
            network,
            prefix,
            port,
            active,
        } = self.rule;
        let state = if self.confirmed { "open" } else { "attempted" };
        format!(
            "{state} {:032x} {} {network} {prefix} {address} {port}\n",
            active.invocation, active.changed
        )
    }

    fn parse(line: &str) -> Option<Self> {
        let mut fields = line.split_whitespace();
        let confirmed = match fields.next()? {
            "open" => true,
            "attempted" => false,
            _ => return None,
        };
        Some(Self {
            confirmed,
            rule: LanRule {
                active: Active {
                    invocation: u128::from_str_radix(fields.next()?, 16).ok()?,
                    changed: fields.next()?.parse().ok()?,
                },
                network: fields.next()?.parse().ok()?,
                prefix: fields.next()?.parse().ok()?,
                address: fields.next()?.parse().ok()?,
                port: fields.next()?.parse().ok()?,
            },
        })
    }
}

pub(super) fn read(state: &Path) -> Result<Vec<Entry>> {
    let path = state.join(RECEIPT);
    match fs::read_to_string(&path) {
        Ok(text) => Ok(text.lines().filter_map(Entry::parse).collect()),
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(source) => Err(Error::Io {
            operation: "read the firewall change in",
            path,
            source,
        }),
    }
}

/// Written beside the receipt and renamed over it, so a failed write never
/// loses track of a rule that stands.
pub(super) fn write(state: &Path, entries: &[Entry]) -> Result<()> {
    let path = state.join(RECEIPT);
    let temporary = state.join("nixos-lan-rule.tmp");
    let text: String = entries.iter().map(|entry| entry.line()).collect();
    fs::write(&temporary, text)
        .and_then(|()| fs::rename(&temporary, &path))
        .map_err(|source| Error::Io {
            operation: "record the firewall change in",
            path,
            source,
        })
}
