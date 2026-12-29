//! The simulators Xcode has, and which one a caller means.
use super::{super::ErrorCode, error};
use serde::Deserialize;
use std::{collections::BTreeMap, path::Path};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Device {
    pub udid: String,
    pub name: String,
    pub state: String,
    pub runtime: String,
}

impl Device {
    pub(super) fn booted(&self) -> bool {
        self.state == "Booted"
    }
}

#[derive(Deserialize)]
struct Listing {
    devices: BTreeMap<String, Vec<Row>>,
}

#[derive(Deserialize)]
struct Row {
    udid: String,
    name: String,
    state: String,
}

pub(super) fn parse(json: &[u8]) -> crate::Result<Vec<Device>> {
    let listing: Listing = serde_json::from_slice(json)?;
    let mut devices: Vec<_> = listing
        .devices
        .into_iter()
        .filter_map(|(key, rows)| {
            // com.apple.CoreSimulator.SimRuntime.iOS-27-1
            let version = key.rsplit('.').next()?.strip_prefix("iOS-")?;
            let runtime = format!("iOS {}", version.replace('-', "."));
            Some(rows.into_iter().filter_map(move |row| {
                // The id becomes a file name and an argument.
                uuid::Uuid::parse_str(&row.udid).ok()?;
                Some(Device {
                    udid: row.udid.to_uppercase(),
                    name: super::super::printable(&row.name, 120).replace(['\n', '\t'], " "),
                    state: row.state,
                    runtime: runtime.clone(),
                })
            }))
        })
        .flatten()
        .collect();
    devices.sort_by_key(|device| !device.booted());
    Ok(devices)
}

pub(super) fn available(xcrun: &Path) -> crate::Result<Vec<Device>> {
    let output = sheprd_client::new_command(xcrun)
        .args(["simctl", "list", "devices", "available", "--json"])
        .stdin(std::process::Stdio::null())
        .output()?;
    if !output.status.success() {
        return Err(error(
            ErrorCode::Unsupported,
            "Could not list simulators. Install Xcode, open it once, and choose it with xcode-select",
        ));
    }
    parse(&output.stdout)
}

fn describe(devices: &[&Device]) -> String {
    devices
        .iter()
        .map(|device| format!("{} ({}, {})", device.udid, device.name, device.runtime))
        .collect::<Vec<_>>()
        .join("; ")
}

/// The one device `wanted` names, by id or exact name. Several may share a
/// name across iOS versions: the only running one is meant, else it refuses.
fn find<'a>(known: &'a [Device], wanted: &str) -> crate::Result<&'a Device> {
    let matches: Vec<_> = known
        .iter()
        .filter(|device| device.udid.eq_ignore_ascii_case(wanted) || device.name == wanted)
        .collect();
    let running: Vec<_> = matches.iter().filter(|device| device.booted()).collect();
    match (matches.as_slice(), running.as_slice()) {
        ([], _) => Err(error(
            ErrorCode::NotFound,
            format!("No iOS Simulator is called {wanted}; see `sheprd simulator list`"),
        )),
        ([only], _) => Ok(only),
        (_, [only]) => Ok(only),
        _ => Err(error(
            ErrorCode::InvalidRequest,
            format!(
                "Several simulators are called {wanted}; name one by id: {}",
                describe(&matches)
            ),
        )),
    }
}

/// The devices `wanted` names, each once.
pub(super) fn named<'a>(known: &'a [Device], wanted: &[String]) -> crate::Result<Vec<&'a Device>> {
    let mut chosen: Vec<&Device> = Vec::new();
    for name in wanted {
        let device = find(known, name)?;
        if !chosen.contains(&device) {
            chosen.push(device);
        }
    }
    Ok(chosen)
}

/// As [`named`], or with no names the only running device. It never picks
/// among several: another agent may be using the others.
pub(super) fn choose<'a>(known: &'a [Device], wanted: &[String]) -> crate::Result<Vec<&'a Device>> {
    if !wanted.is_empty() {
        return named(known, wanted);
    }
    let running: Vec<_> = known.iter().filter(|device| device.booted()).collect();
    match running.as_slice() {
        [only] => Ok(vec![only]),
        [] => Err(error(
            ErrorCode::NotFound,
            "No iOS Simulator is running; name one from `sheprd simulator list` to start it",
        )),
        several => Err(error(
            ErrorCode::InvalidRequest,
            format!(
                "Several simulators are running; name one: {}",
                describe(several)
            ),
        )),
    }
}
