//! Certificate Transparency watch for web shares: polls a CT query endpoint
//! (crt.sh for Let's Encrypt production) for unexpired certificates covering
//! `HOST.ZONE` or any subdomain of it, and flags any whose serial number this
//! computer did not request. Because precertificates and final certificates
//! share one serial number (RFC 6962), matching by normalized serial avoids
//! false positives while catching certificates a relay operator minted via its
//! DNS.

use serde::Deserialize;
use std::{
    collections::{BTreeSet, HashSet},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Default CT JSON query endpoint used with Let's Encrypt production.
pub(crate) const DEFAULT_URL: &str = "https://crt.sh";
/// How often an active web share re-checks Certificate Transparency.
pub(crate) const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const TIMEOUT: Duration = Duration::from_secs(15);
const MAX_BODY: u64 = 1024 * 1024;

#[derive(Debug, Deserialize)]
struct Entry {
    #[serde(default)]
    serial_number: Option<String>,
    #[serde(default)]
    name_value: Option<String>,
    #[serde(default)]
    common_name: Option<String>,
    #[serde(default)]
    not_after: Option<String>,
}

/// One unexpected unexpired certificate observed in Certificate Transparency.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Unexpected {
    /// Normalized lowercase hex serial number, or `"unknown"` when omitted.
    pub(crate) serial: String,
}

/// Normalizes raw X.509 DER serial bytes to lowercase hex without leading zeros.
pub(crate) fn normalize_serial_bytes(bytes: &[u8]) -> String {
    let trimmed = bytes.iter().skip_while(|&&byte| byte == 0);
    let hex: String = trimmed.map(|byte| format!("{byte:02x}")).collect();
    let hex = hex.trim_start_matches('0');
    if hex.is_empty() {
        "0".to_owned()
    } else {
        hex.to_owned()
    }
}

/// Normalizes a hex serial string (optional `:`, `-`, or spaces) to lowercase
/// hex without leading zeros.
pub(crate) fn normalize_serial_str(serial: &str) -> Option<String> {
    let hex: String = serial
        .chars()
        .filter(|character| !matches!(character, ':' | '-' | ' '))
        .map(|character| character.to_ascii_lowercase())
        .collect();
    if hex.is_empty() || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let trimmed = hex.trim_start_matches('0');
    Some(if trimmed.is_empty() {
        "0".to_owned()
    } else {
        trimmed.to_owned()
    })
}

/// Builds the crt.sh-compatible JSON query URL for `host_domain` and its
/// subdomains.
pub(crate) fn query_url(base_url: &str, host_domain: &str) -> String {
    let base = base_url.trim_end_matches('/');
    format!("{base}/?q=%25.{host_domain}&output=json&exclude=expired")
}

/// Parses a CT JSON response and returns deduplicated unexpected unexpired
/// certificates covering `host_domain` or any subdomain of it.
pub(crate) fn find_unexpected(
    body: &[u8],
    host_domain: &str,
    known_serials: &HashSet<String>,
    now: SystemTime,
) -> Result<Vec<Unexpected>, serde_json::Error> {
    let entries: Vec<Entry> = serde_json::from_slice(body)?;
    let target = host_domain.trim_end_matches('.').to_ascii_lowercase();
    let suffix = format!(".{target}");
    let mut unexpected = BTreeSet::new();
    for entry in entries {
        if !covers_host(&entry, &target, &suffix) {
            continue;
        }
        if entry
            .not_after
            .as_deref()
            .and_then(parse_utc_timestamp)
            .is_some_and(|expires| expires <= now)
        {
            continue;
        }
        match entry
            .serial_number
            .as_deref()
            .and_then(normalize_serial_str)
        {
            Some(serial) if known_serials.contains(&serial) => {}
            Some(serial) => {
                unexpected.insert(serial);
            }
            None => {
                unexpected.insert("unknown".to_owned());
            }
        }
    }
    Ok(unexpected
        .into_iter()
        .map(|serial| Unexpected { serial })
        .collect())
}

/// Queries `base_url` for certificates under `host_domain` and returns any
/// unexpired ones not present in `known_serials`. Blocking.
pub(crate) fn fetch_unexpected(
    base_url: &str,
    host_domain: &str,
    known_serials: &HashSet<String>,
    now: SystemTime,
) -> Result<Vec<Unexpected>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .max_redirects(0)
        .build()
        .into();
    let url = query_url(base_url, host_domain);
    let mut response = agent
        .get(&url)
        .header("Accept", "application/json")
        .header("User-Agent", "sheprd-remote-control")
        .call()
        .map_err(|error| error.to_string())?;
    let bytes = response
        .body_mut()
        .with_config()
        .limit(MAX_BODY)
        .read_to_vec()
        .map_err(|error| error.to_string())?;
    find_unexpected(&bytes, host_domain, known_serials, now).map_err(|error| error.to_string())
}

/// Human-readable warning shown in daemon logs, `sheprd remote status`, and
/// Settings when unexpected certificates exist in CT for `host_domain`.
pub(crate) fn format_warning(host_domain: &str, unexpected: &[Unexpected]) -> Option<String> {
    let first = unexpected.first()?;
    let message = if unexpected.len() == 1 {
        format!(
            "1 unexpected certificate in Certificate Transparency for {host_domain} (serial {}); the relay operator may have issued a certificate for this host",
            first.serial
        )
    } else {
        format!(
            "{} unexpected certificates in Certificate Transparency for {host_domain} (first serial {}); the relay operator may have issued certificates for this host",
            unexpected.len(),
            first.serial
        )
    };
    Some(message)
}

fn covers_host(entry: &Entry, target: &str, suffix: &str) -> bool {
    let matches_name = |raw: &str| {
        let name = raw.trim().trim_end_matches('.').to_ascii_lowercase();
        name == target || name.ends_with(suffix)
    };
    entry
        .name_value
        .as_deref()
        .into_iter()
        .flat_map(str::lines)
        .chain(entry.common_name.as_deref())
        .any(matches_name)
}

fn parse_utc_timestamp(text: &str) -> Option<SystemTime> {
    let text = text.trim();
    let (date_part, rest) = text.split_once('T')?;
    let mut date = date_part.split('-');
    let year: i32 = date.next()?.parse().ok()?;
    let month: u8 = date.next()?.parse().ok()?;
    let day: u8 = date.next()?.parse().ok()?;
    if date.next().is_some() {
        return None;
    }
    let time_part = rest
        .strip_suffix('Z')
        .or_else(|| rest.strip_suffix('z'))
        .unwrap_or(rest);
    let time_part = time_part
        .split_once('.')
        .map_or(time_part, |(whole, _)| whole);
    let mut hms = time_part.split(':');
    let hour: u8 = hms.next()?.parse().ok()?;
    let minute: u8 = hms.next()?.parse().ok()?;
    let second: u8 = hms.next()?.parse().ok()?;
    if hms.next().is_some() {
        return None;
    }
    let month = time::Month::try_from(month).ok()?;
    let date = time::Date::from_calendar_date(year, month, day).ok()?;
    let clock = time::Time::from_hms(hour, minute, second).ok()?;
    let seconds = time::PrimitiveDateTime::new(date, clock)
        .assume_utc()
        .unix_timestamp();
    u64::try_from(seconds)
        .ok()
        .map(|seconds| UNIX_EPOCH + Duration::from_secs(seconds))
}
