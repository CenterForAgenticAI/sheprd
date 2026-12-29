//! Which program a built-in agent's bot starts, and the pi-family build a Pi
//! bot runs.

use super::super::{Error, Result};
use sheprd_chat_protocol::{Agent, PiProgram};
use sheprd_client::{agent_manage::find_program, settings_files::SettingsError};
use std::ffi::{OsStr, OsString};

const FETCHER: &str = "npx";
/// The variable the external `pi-acp` adapter reads for the pi command it
/// runs, stock `pi` by default: a Pi bot carries its resolved build here.
const PI_ACP_PI_COMMAND: &str = "PI_ACP_PI_COMMAND";
/// A built-in agent turn's launch spec: program, arguments, child env.
type Launch = (OsString, Vec<OsString>, Vec<(String, String)>);

/// The host's pi program choice for `agent`'s turn, from `choice`. Only Pi has
/// one, so settings that cannot be read stop no other agent's bot.
pub(super) fn host_pi_program(
    agent: Agent,
    choice: impl FnOnce() -> std::result::Result<Option<PiProgram>, SettingsError>,
) -> Result<Option<PiProgram>> {
    if agent == Agent::Pi {
        Ok(choice()?)
    } else {
        Ok(None)
    }
}

pub(in crate::bots) fn is_installed(
    agent: Agent,
    selection: Option<PiProgram>,
    path: Option<&OsStr>,
) -> bool {
    if matches!(agent, Agent::Claude) && find_program("claude", path).is_some() {
        return true;
    }
    if matches!(agent, Agent::Codex) && find_program("codex", path).is_some() {
        return true;
    }
    // A Pi bot counts as installed when it would actually start: `pi-bolt
    // --acp` where the host's choice resolves to Pi-Bolt, otherwise the
    // external `pi-acp` adapter.
    if path.is_some_and(|path| pi_bolt_acp(agent, selection, path).is_some()) {
        return true;
    }
    agent
        .candidates()
        .iter()
        .filter(|(program, _)| *program != FETCHER)
        .any(|(program, _)| find_program(program, path).is_some())
}

/// The pi-family program a Pi bot starts: the host's `[chat] pi_program`
/// choice first, then the rest in table order, and the first one found on
/// `path` wins — the same resolution Pi chats give, whether the choice
/// names a program or not: a selection naming an uninstalled program falls
/// through to the next installed one instead of refusing.
fn resolved_pi_program(selection: Option<PiProgram>, path: &OsStr) -> Option<PiProgram> {
    let mut order: Vec<PiProgram> = selection.into_iter().collect();
    for program in PiProgram::ALL {
        if !order.contains(program) {
            order.push(*program);
        }
    }
    order
        .into_iter()
        .find(|program| find_program(program.name(), Some(path)).is_some())
}

/// `pi-bolt --acp` when a Pi bot would run Pi-Bolt: the host's choice
/// (unset: the first installed pi-family program, as Pi chats resolve) names
/// Pi-Bolt and it is on `path`. pi-bolt serves ACP through its own `--acp`;
/// stock pi and pig have no native ACP mode and keep the external `pi-acp` adapter.
fn pi_bolt_acp(
    agent: Agent,
    selection: Option<PiProgram>,
    path: &OsStr,
) -> Option<(OsString, Vec<OsString>)> {
    if agent != Agent::Pi || resolved_pi_program(selection, path) != Some(PiProgram::PiBolt) {
        return None;
    }
    find_program("pi-bolt", Some(path))
        .map(|found| (found.into_os_string(), vec![OsString::from("--acp")]))
}

/// The program, arguments, and child environment a built-in agent turn
/// starts: `pi-bolt --acp` where a Pi bot resolves to Pi-Bolt, otherwise the
/// agent's first ACP candidate on `path`. [`Error::Model`] when neither can
/// start. A Pi bot on the external adapter carries its resolved build in
/// `PI_ACP_PI_COMMAND`, which the adapter runs instead of `pi`.
pub(in crate::bots) fn launch_command(
    agent: Agent,
    selection: Option<PiProgram>,
    path: &OsStr,
) -> Result<Launch> {
    let (program, args) = pi_bolt_acp(agent, selection, path)
        .or_else(|| {
            agent
                .candidates()
                .iter()
                .filter(|(program, _)| *program != FETCHER)
                .find_map(|(program, args)| {
                    find_program(program, Some(path)).map(|found| {
                        (
                            found.into_os_string(),
                            args.iter().map(OsString::from).collect::<Vec<_>>(),
                        )
                    })
                })
        })
        .ok_or(Error::Model)?;
    let env = if agent == Agent::Pi {
        resolved_pi_program(selection, path)
            .filter(|program| *program != PiProgram::PiBolt)
            .map(|program| vec![(PI_ACP_PI_COMMAND.to_owned(), program.name().to_owned())])
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    Ok((program, args, env))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn unreadable_settings_stop_only_a_pi_bot() {
        let denied = || {
            Err(SettingsError::Read {
                path: "/sheprd/config-gpui.toml".into(),
                source: std::io::Error::other("denied"),
            })
        };
        assert_eq!(host_pi_program(Agent::Claude, denied).unwrap(), None);
        assert!(matches!(
            host_pi_program(Agent::Pi, denied),
            Err(Error::Settings(_))
        ));
    }
}
