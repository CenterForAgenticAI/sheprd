//! The privileged changes: exceptions added and removed in one run, after
//! the administrator's approval.

use super::{Loaded, SYSTEMCTL, record, record::Entry, standing, unit};
use crate::app::{
    config::RemoteConfig,
    firewall,
    firewalld::{Change, Error, Plan, Result, nixos::LanRule},
};
use std::{ffi::OsStr, path::Path, time::Duration};

const SHELL: &str = "/bin/sh";
const IPTABLES: &str = "/run/current-system/sw/bin/iptables";
const PKEXEC: &str = "/run/wrappers/bin/pkexec";
/// How long the change may take, the authentication dialog included.
const DEADLINE: Duration = Duration::from_secs(30);
/// The script's exit code when the firewall is no longer the one approved.
const CHANGED: i32 = 75;

/// Runs as root once the prompt is answered. The firewall can reload while
/// the prompt waits, so its load is checked here, right before the change.
/// Every value is an argument; nothing is spliced into the script. An
/// exception is taken out before it is added, so a retry leaves only one.
const SCRIPT: &str = r#"
systemctl=$1 iptables=$2 invocation=$3 changed=$4
shift 4
loaded() { "$systemctl" show firewall.service --property="$1" --value; }
[ "$(loaded InvocationID)" = "$invocation" ] || exit 75
[ "$(loaded StateChangeTimestampMonotonic)" = "$changed" ] || exit 75
rule() {
    operation=$1
    "$iptables" -w 3 "$operation" nixos-fw -s "$2" -d "$3" -p tcp --dport "$4" -j nixos-fw-accept
}
while [ $# -ge 4 ]; do
    while :; do
        rule -C "$2" "$3" "$4" 2>/dev/null
        case $? in
            0) rule -D "$2" "$3" "$4" || exit 1 ;;
            1) break ;;
            *) echo "cannot read the firewall rules"; exit 1 ;;
        esac
    done
    if [ "$1" = add ]; then
        rule -I "$2" "$3" "$4" || exit 1
    fi
    shift 4
done
"#;

/// How a run ended without doing all it was asked.
pub(super) enum Stopped {
    /// It ended, or never started: nothing more can land.
    Ended(Error),
    /// It was given up on, and may still land.
    Unknown(Error),
}

fn changed() -> Error {
    Error::Failed {
        program: SYSTEMCTL,
        message: "Firewall or network changed. Check the current settings.".into(),
    }
}

/// The arguments after the shell: the script, what it runs and checks, then
/// each exception to take out and the one to add.
pub(super) fn arguments(
    systemctl: &str,
    iptables: &str,
    loaded: Loaded,
    remove: &[LanRule],
    add: Option<LanRule>,
) -> Vec<String> {
    let mut args = vec![
        "-c".to_owned(),
        SCRIPT.to_owned(),
        "sheprd-firewall".to_owned(),
        systemctl.to_owned(),
        iptables.to_owned(),
        format!("{:032x}", loaded.generation),
        loaded.changed.to_string(),
    ];
    let steps = remove.iter().map(|rule| ("remove", *rule));
    for (step, rule) in steps.chain(add.map(|rule| ("add", rule))) {
        args.extend([
            step.to_owned(),
            rule.subnet(),
            rule.address.to_string(),
            rule.port.to_string(),
        ]);
    }
    args
}

fn elevated(
    loaded: Loaded,
    remove: &[LanRule],
    add: Option<LanRule>,
) -> std::result::Result<(), Stopped> {
    let mut args = vec![SHELL.to_owned()];
    args.extend(arguments(SYSTEMCTL, IPTABLES, loaded, remove, add));
    match firewall::output(PKEXEC, args.iter().map(OsStr::new), DEADLINE) {
        Ok((status, _)) if status.success() => Ok(()),
        Ok((status, _)) if status.code() == Some(CHANGED) => Err(Stopped::Ended(changed())),
        Ok((_, text)) => Err(Stopped::Ended(Error::Failed {
            program: PKEXEC,
            message: text.trim().chars().take(512).collect(),
        })),
        Err(error @ firewall::Error::Spawn { .. }) => Err(Stopped::Ended(error.into())),
        Err(error) => Err(Stopped::Unknown(error.into())),
    }
}

/// Takes out what stands in `entries` and adds `rule`, keeping the record
/// ahead of the firewall: it names the new exception before it can exist.
pub(super) fn replace(
    state: &Path,
    entries: &[Entry],
    rule: LanRule,
    run: impl FnOnce(&[LanRule], Option<LanRule>) -> std::result::Result<(), Stopped>,
) -> Result<()> {
    let old: Vec<LanRule> = entries.iter().map(|entry| entry.rule).collect();
    let mut during = entries.to_vec();
    during.retain(|entry| entry.rule != rule);
    during.push(Entry {
        granted: false,
        rule,
    });
    record::write(state, &during)?;
    match run(&old, Some(rule)) {
        Ok(()) => record::write(
            state,
            &[Entry {
                granted: true,
                rule,
            }],
        ),
        Err(Stopped::Ended(error)) => {
            record::write(state, entries)?;
            Err(error)
        }
        Err(Stopped::Unknown(error)) => Err(error),
    }
}

/// Takes out every exception in `entries` that `config` no longer uses.
pub(super) fn close(
    state: &Path,
    entries: &[Entry],
    config: &RemoteConfig,
    run: impl FnOnce(&[LanRule], Option<LanRule>) -> std::result::Result<(), Stopped>,
) -> Result<()> {
    let (kept, unused): (Vec<Entry>, Vec<Entry>) =
        entries.iter().partition(|entry| entry.rule.serves(config));
    let unused: Vec<LanRule> = unused.iter().map(|entry| entry.rule).collect();
    match run(&unused, None) {
        Ok(()) => record::write(state, &kept),
        Err(Stopped::Ended(error) | Stopped::Unknown(error)) => Err(error),
    }
}

/// Called only from the explicit Settings action, for the exception shown
/// there. Writes no firewall configuration.
pub fn allow(state: &Path, config: &RemoteConfig, rule: LanRule) -> Result<()> {
    if super::blocked(state, config) != Some(rule) {
        return Err(changed());
    }
    let loaded = Loaded {
        generation: rule.generation,
        changed: rule.changed,
    };
    let entries = standing(state, loaded)?;
    replace(state, &entries, rule, |remove, add| {
        elevated(loaded, remove, add)
    })
}

/// Carries out a change the person approved in the dialog, only while it is
/// still the one the settings need.
pub fn apply(state: &Path, config: &RemoteConfig, approved: &Change) -> Result<()> {
    let in_nixos = |cause: Error| Error::Nixos {
        cause: Box::new(cause),
    };
    let Some((unit, loaded)) = unit().and_then(|unit| {
        let loaded = Loaded::parse(&unit)?;
        Some((unit, loaded))
    }) else {
        return Ok(());
    };
    let entries = standing(state, loaded).map_err(in_nixos)?;
    let needed = super::needed(&unit, loaded, config);
    let run = |remove: &[LanRule], add: Option<LanRule>| elevated(loaded, remove, add);
    match (super::decide(&entries, needed, config), needed) {
        (Plan::Approval(change), _) if change != *approved => Err(changed()),
        (Plan::Approval(Change::Move { .. }), Some(rule)) => replace(state, &entries, rule, run),
        (Plan::Approval(_), _) => close(state, &entries, config, run),
        // A reload took the exception away while the dialog waited.
        _ => Ok(()),
    }
    .map_err(in_nixos)
}
