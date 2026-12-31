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

/// `pkexec`'s exit codes when it ran nothing: the prompt was dismissed, or
/// the approval refused.
const REFUSED: [i32; 2] = [126, 127];

/// Runs as root once the prompt is answered. The firewall can reload while
/// the prompt waits, so its load is checked here, right before the change,
/// and again after adding: an exception that landed in a newer load, which
/// nobody approved and the record does not name, is taken out at once.
/// Every value is an argument; nothing is spliced into the script. An
/// exception is taken out before it is added, so a retry leaves only one.
const SCRIPT: &str = r#"
systemctl=$1 iptables=$2 invocation=$3 changed=$4
shift 4
loaded() { "$systemctl" show firewall.service --property="$1" --value; }
approved() {
    [ "$(loaded InvocationID)" = "$invocation" ] &&
        [ "$(loaded StateChangeTimestampMonotonic)" = "$changed" ]
}
rule() {
    operation=$1
    "$iptables" -w 3 "$operation" nixos-fw -s "$2" -d "$3" -p tcp --dport "$4" -j nixos-fw-accept
}
take() {
    while :; do
        rule -C "$@" 2>/dev/null
        case $? in
            0) rule -D "$@" || exit 1 ;;
            1) return ;;
            *) echo "cannot read the firewall rules"; exit 1 ;;
        esac
    done
}
approved || exit 75
while [ $# -ge 4 ]; do
    take "$2" "$3" "$4"
    if [ "$1" = add ]; then
        rule -I "$2" "$3" "$4" || exit 1
        approved || { take "$2" "$3" "$4"; exit 75; }
    fi
    shift 4
done
"#;

/// How a run ended without doing all it was asked.
pub(super) enum Stopped {
    /// It changed nothing in the firewall the record describes.
    Untouched(Error),
    /// It may have done some of it: which exceptions stand is not known.
    Partial(Error),
}

/// `entries` while a change runs: none is known to stand, or to be gone.
fn unsure(entries: &[Entry]) -> impl Iterator<Item = Entry> + '_ {
    entries.iter().map(|entry| Entry {
        granted: false,
        ..*entry
    })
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
        Ok((status, _)) if status.code() == Some(CHANGED) => Err(Stopped::Untouched(changed())),
        Ok((status, text)) => {
            let error = Error::Failed {
                program: PKEXEC,
                message: text.trim().chars().take(512).collect(),
            };
            Err(match status.code() {
                Some(code) if REFUSED.contains(&code) => Stopped::Untouched(error),
                _ => Stopped::Partial(error),
            })
        }
        Err(error @ firewall::Error::Spawn { .. }) => Err(Stopped::Untouched(error.into())),
        Err(error) => Err(Stopped::Partial(error.into())),
    }
}

/// Runs a change with the record ahead of the firewall: `during` stands
/// while it runs and after it stopped partway, `after` once it is done, and
/// `before` again if it changed nothing.
fn recorded(
    state: &Path,
    before: &[Entry],
    during: &[Entry],
    after: &[Entry],
    run: impl FnOnce() -> std::result::Result<(), Stopped>,
) -> Result<()> {
    record::write(state, during)?;
    match run() {
        Ok(()) => record::write(state, after),
        Err(Stopped::Untouched(error)) => {
            record::write(state, before)?;
            Err(error)
        }
        Err(Stopped::Partial(error)) => Err(error),
    }
}

/// Takes out what stands in `entries` and adds `rule`.
pub(super) fn replace(
    state: &Path,
    entries: &[Entry],
    rule: LanRule,
    run: impl FnOnce(&[LanRule], Option<LanRule>) -> std::result::Result<(), Stopped>,
) -> Result<()> {
    let old: Vec<LanRule> = entries.iter().map(|entry| entry.rule).collect();
    let added = Entry {
        granted: true,
        rule,
    };
    let during: Vec<Entry> = unsure(entries)
        .filter(|entry| entry.rule != rule)
        .chain(unsure(&[added]))
        .collect();
    recorded(state, entries, &during, &[added], || run(&old, Some(rule)))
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
    let old: Vec<LanRule> = unused.iter().map(|entry| entry.rule).collect();
    let during: Vec<Entry> = kept.iter().copied().chain(unsure(&unused)).collect();
    recorded(state, entries, &during, &kept, || run(&old, None))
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
    let Some((unit, loaded)) = unit().map_err(in_nixos)? else {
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
