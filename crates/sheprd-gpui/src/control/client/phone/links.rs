//! `phone links`: how the phone reaches its computers, as text.
use sheprd_remote_control::control::phone::{Attempt, Link, LinkStatus, Phone};
use std::time::{SystemTime, UNIX_EPOCH};

/// One line per computer, then, for those it sent, its addresses' last
/// tries and its link log, indented.
pub(super) fn text(phone: &Phone, links: &[Link]) -> String {
    if links.is_empty() {
        return format!("{} is paired with no computer", phone.name);
    }
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        });
    let mut lines = vec![format!("As {} sees its computers:", phone.name)];
    for link in links {
        lines.push(headline(link, now_ms));
        lines.extend(link.attempts.iter().map(attempt));
        if !link.log.is_empty() {
            lines.push("    log:".into());
            lines.extend(link.log.iter().map(|line| format!("      {line}")));
        }
    }
    lines.join("\n")
}

fn headline(link: &Link, now_ms: u64) -> String {
    let mut line = format!("{}\t{}", link.name, link.status.name());
    if let Some(address) = &link.address {
        line.push_str(&format!(" via {address}"));
    }
    if let Some(reason) = &link.reason {
        line.push_str(&format!(": {reason}"));
    }
    if link.status != LinkStatus::Online
        && let Some(seen) = link.seen_ms
    {
        line.push_str(&format!(
            " (last seen {} ago)",
            ago(now_ms.saturating_sub(seen))
        ));
    }
    line
}

fn attempt(attempt: &Attempt) -> String {
    let kind = if attempt.kind.is_empty() {
        String::new()
    } else {
        format!("{} ", attempt.kind)
    };
    let result = match (attempt.result, &attempt.reason) {
        (None, _) => "not tried".to_string(),
        (Some(result), Some(reason)) => format!("{}: {reason}", result.name()),
        (Some(result), None) => result.name().to_string(),
    };
    format!(
        "  {}\t{result}",
        format!("{kind}{}", attempt.address).trim_end()
    )
}

/// A duration in its largest whole unit.
fn ago(ms: u64) -> String {
    let seconds = ms / 1000;
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m", seconds / 60),
        3600..86_400 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sheprd_remote_control::control::{DeviceId, phone::AttemptResult};

    #[test]
    fn an_offline_computer_says_why_and_how_each_address_failed() {
        let phone = Phone {
            device: DeviceId("p1".into()),
            name: "iPhone".into(),
            active_ms: 0,
        };
        let link = Link {
            name: "m4max".into(),
            device: "d1".into(),
            status: LinkStatus::Offline,
            reason: Some("No address answered (2 tried)".into()),
            address: None,
            seen_ms: None,
            attempts: vec![
                Attempt {
                    address: "100.84.59.116".into(),
                    kind: "Tailscale".into(),
                    result: Some(AttemptResult::Failed),
                    reason: Some("Timed out".into()),
                },
                Attempt {
                    address: "relay".into(),
                    kind: String::new(),
                    result: None,
                    reason: None,
                },
            ],
            log: vec!["12:55:01 offline".into()],
        };
        assert_eq!(
            text(&phone, &[link]),
            "As iPhone sees its computers:\n\
             m4max\toffline: No address answered (2 tried)\n  \
             Tailscale 100.84.59.116\tfailed: Timed out\n  \
             relay\tnot tried\n    \
             log:\n      \
             12:55:01 offline"
        );
    }

    #[test]
    fn durations_read_in_their_largest_unit() {
        assert_eq!(ago(5_000), "5s");
        assert_eq!(ago(120_000), "2m");
        assert_eq!(ago(7_200_000), "2h");
        assert_eq!(ago(172_800_000), "2d");
    }
}
