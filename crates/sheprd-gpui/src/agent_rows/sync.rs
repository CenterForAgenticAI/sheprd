//! Asking a device's own daemon for its agents' rows
//! (`sheprd_remote_control::control::agent_rows`). This computer's is one
//! socket away; another machine's is asked over SSH, as read marks are.
//! Everything here blocks: run it on the background executor.

use super::Error;
use crate::{device_tags::Daemon, remote, teleport::Host};
use sheprd_client::ScriptLimits;
use sheprd_remote_control::{app::agent_rows, control::agent_rows::AgentRows};
use std::{sync::atomic::AtomicBool, time::Duration};

/// What `rows` may print: one JSON answer of at most `MAX_ROWS` rows.
const OUTPUT: u64 = 2 * 1024 * 1024;
const IDLE: Duration = Duration::from_secs(20);

/// Finds the program without installing it. An older build refuses `rows`
/// and prints nothing, as does a machine without the program or without a
/// daemon running.
const READ: &str = concat!(
    crate::remote::program::find_program!(),
    "\
if [ -x \"$program\" ]; then \"$program\" rows 2>/dev/null || true; fi
cat >/dev/null
"
);

/// The device's rows, or `None` when it has no daemon that lists them.
pub(super) fn read(daemon: &Daemon, cancelled: &AtomicBool) -> Result<Option<AgentRows>, Error> {
    match daemon {
        Daemon::Local => {
            let Ok(state_dir) = remote::state_dir() else {
                return Ok(None);
            };
            Ok(agent_rows::read(&state_dir)?)
        }
        Daemon::Remote(target) => {
            let host = Host::new(target).map_err(|_| Error::Unsupported)?;
            let mut output = Vec::new();
            host.stream(
                READ,
                &[][..],
                &mut output,
                ScriptLimits {
                    output: OUTPUT,
                    idle: IDLE,
                },
                cancelled,
            )
            .map_err(Error::Run)?;
            parse(&output)
        }
    }
}

/// The host's answer, bounded; `None` when it printed nothing.
pub(super) fn parse(output: &[u8]) -> Result<Option<AgentRows>, Error> {
    if output.iter().all(u8::is_ascii_whitespace) {
        return Ok(None);
    }
    let answer: AgentRows = serde_json::from_slice(output).map_err(Error::Answer)?;
    Ok(Some(answer.bounded()))
}
