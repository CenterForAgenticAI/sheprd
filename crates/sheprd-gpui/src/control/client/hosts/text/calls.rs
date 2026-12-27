//! `host calls`: each host's SSH commands, by the feature that ran them.
use crate::control::protocol::hosts::{CallTally, HostCalls};
use std::fmt::Write as _;

pub(in crate::control::client::hosts) fn calls(hosts: &[HostCalls]) -> String {
    if hosts.is_empty() {
        return "No SSH commands since Sheprd started".to_owned();
    }
    let mut text = String::new();
    for host in hosts {
        if !text.is_empty() {
            text.push('\n');
        }
        let _ = write!(text, "{}", host.host);
        if host.targets.iter().any(|target| *target != host.host) {
            let _ = write!(text, " ({})", host.targets.join(", "));
        }
        let _ = writeln!(
            text,
            "\n{:>12}{:>9}{:>9}{:>9}",
            "last minute", "total", "failed", "unknown"
        );
        row(&mut text, &host.tally, "all");
        for feature in &host.features {
            row(&mut text, &feature.tally, &feature.feature);
        }
    }
    text.trim_end().to_owned()
}

fn row(text: &mut String, tally: &CallTally, name: &str) {
    let _ = writeln!(
        text,
        "{:>12}{:>9}{:>9}{:>9}  {name}",
        tally.last_minute, tally.total, tally.failed, tally.unknown
    );
}
