//! Typing a reply to an agent in a herdr-core terminal. `terminal.send`
//! types into whatever program has the terminal, a shell included, so the
//! reply is checked against what the core says now, just before it goes,
//! and an idle agent's is typed only while the core still reports it idle.

use crate::{
    Core, Error, Result,
    agent::Until,
    agent_name,
    backend::info,
    wire::{STATUS_MISMATCH, SendText, StatusState, Terminal},
};
use sheprd_client::herdr::AgentKind;

/// What became of a reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Replied {
    Sent,
    /// The agent it was written to no longer runs in the terminal.
    Gone,
}

/// Blocking: types `text` into `terminal` for the agent named `agent`, if
/// that agent still has it. The core refuses a blocked agent
/// ([`crate::wire::BLOCKED`]), and an idle one that went to work meanwhile
/// ([`crate::wire::STATUS_MISMATCH`]).
pub fn reply(core: &Core, terminal: &str, agent: &str, text: &str) -> Result<Replied> {
    let listed = core.list(false)?;
    let Some(record) = listed
        .terminals
        .iter()
        .find(|record| record.address == terminal)
    else {
        return Ok(Replied::Gone);
    };
    if !agent_in_front(record, agent) {
        return Ok(Replied::Gone);
    }
    let idle = record
        .status
        .as_ref()
        .is_some_and(|status| status.state == StatusState::Idle);
    core.send(&SendText {
        terminal,
        text,
        only_if: idle.then_some("idle"),
        ..SendText::default()
    })?;
    Ok(Replied::Sent)
}

/// Blocking: types `text` into `terminal` for the agent named `agent`
/// once its turn is over, as notes the user wrote reach a Herdr 1 agent:
/// nothing joins a running turn until `until`'s deadline, after which the
/// text goes in anyway. The core refuses a blocked agent
/// ([`crate::wire::BLOCKED`]); a stop request is `Error::Stopped`.
pub fn when_free(
    core: &Core,
    terminal: &str,
    agent: &str,
    text: &str,
    until: Until<'_>,
) -> Result<Replied> {
    when_free_gated(core, terminal, agent, text, until, &Open).map_err(|failed| failed.error)
}

/// What decides, for [`when_free_gated`], whether the text may still go.
pub trait SendGate {
    /// Asked just before each send: whether to send at all. Once it says
    /// yes, the text is on its way until [`Self::reopen`].
    fn open(&self) -> bool;
    /// The core refused the send, so nothing was typed: the text may be
    /// taken back again while the agent works.
    fn reopen(&self);
}

/// A gate that always lets the text go.
struct Open;

impl SendGate for Open {
    fn open(&self) -> bool {
        true
    }

    fn reopen(&self) {}
}

/// A [`when_free_gated`] that failed.
#[derive(Debug)]
pub struct Failed {
    pub error: Error,
    /// Whether the text had gone to the core when it failed: only then may
    /// it have been typed, as an answer lost after the send can hide.
    pub sending: bool,
}

/// [`when_free`] that asks `gate` just before each send whether to send at
/// all: `false` ends it with `Error::Stopped`, nothing typed. A caller that
/// may still take the text back makes the gate the one place deciding, so
/// either it takes it back or the text goes, never both. A send the core
/// refuses reopens the gate.
pub fn when_free_gated(
    core: &Core,
    terminal: &str,
    agent: &str,
    text: &str,
    until: Until<'_>,
    gate: &impl SendGate,
) -> std::result::Result<Replied, Failed> {
    let before = |error: Error| Failed {
        error,
        sending: false,
    };
    loop {
        let listed = core.list(false).map_err(before)?;
        let Some(record) = listed
            .terminals
            .iter()
            .find(|record| record.address == terminal)
        else {
            return Ok(Replied::Gone);
        };
        if !agent_in_front(record, agent) {
            return Ok(Replied::Gone);
        }
        let state = record.status.as_ref().map(|status| status.state);
        let left = until.check_in().map_err(before)?;
        if state == Some(StatusState::Working)
            && let Some(timeout) = left
        {
            core.wait(terminal, timeout).map_err(before)?;
            continue;
        }
        if !gate.open() {
            return Err(before(Error::Stopped));
        }
        // Past the deadline the text goes in whatever the agent does.
        let idle = left.is_some() && state == Some(StatusState::Idle);
        let sent = core.send(&SendText {
            terminal,
            text,
            only_if: idle.then_some("idle"),
            ..SendText::default()
        });
        match sent {
            Ok(_) => return Ok(Replied::Sent),
            // It went to work between the list and the send: wait again,
            // the text still unsent.
            Err(Error::Refused {
                kind: Some(kind), ..
            }) if kind == STATUS_MISMATCH => {
                gate.reopen();
                continue;
            }
            // Refused, or never written: nothing was typed.
            Err(error @ (Error::Refused { .. } | Error::Busy)) => {
                gate.reopen();
                return Err(before(error));
            }
            Err(error) => {
                return Err(Failed {
                    error,
                    sending: true,
                });
            }
        }
    }
}

/// Whether `record`'s terminal still runs the agent named `agent`. Its
/// report outlives it, so the terminal's own shell back in front means it
/// left, unless the agent is the program the terminal started.
pub fn agent_in_front(record: &Terminal, agent: &str) -> bool {
    let Ok(now) = info(record) else {
        return false;
    };
    if agent_name(&now).as_deref() != Some(agent) {
        return false;
    }
    let Some(front) = record
        .foreground
        .as_ref()
        .filter(|front| record.pid == Some(front.pid))
    else {
        return true;
    };
    // The terminal's own program is in front: the agent is still there if
    // that program is this very agent, started as it or `exec`ed by its
    // shell. Another agent `exec`ed there may not have reported yet.
    let program = record.argv.first().map_or("", String::as_str);
    let is = |kind: Option<AgentKind>| kind.is_some_and(|kind| kind.name() == agent);
    is(AgentKind::identify(None, &front.name, &front.argv))
        || is(AgentKind::identify(None, program, &record.argv))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
