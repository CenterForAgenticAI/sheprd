//! [`CommandLink`]: a host reached by a command its provider makes, as cloud
//! machines are. It runs the same script there as [`super::ShellLink`].

use super::{
    CallLimits, Error, Link, Via,
    shell::{call_script, outcome},
    valid_name,
};
use crate::{ScriptLimits, run_script_command, shell_quote};
use std::{io, process::Command, sync::atomic::AtomicBool};

/// A Unix host behind the command `open` hands over, which runs the one
/// argument appended to it in a shell there, as `ssh HOST` does.
pub struct CommandLink<F> {
    name: String,
    open: F,
}

/// Takes the command, once. What it signs in with must last until it returns.
pub type Run<'a> = dyn FnMut(Command) + 'a;

impl<F: Fn(&mut Run<'_>) -> io::Result<()> + Send + Sync> CommandLink<F> {
    /// `open` runs for each call, on the thread that makes it, and may block.
    /// `name` tells the host apart in logs.
    pub fn new(name: String, open: F) -> Self {
        Self { name, open }
    }
}

impl<F: Fn(&mut Run<'_>) -> io::Result<()> + Send + Sync> Link for CommandLink<F> {
    fn via(&self) -> Via {
        Via::Cloud(self.name.clone())
    }

    fn call_raw(&self, name: &str, request: &[u8], limits: CallLimits) -> Result<Vec<u8>, Error> {
        if !valid_name(name) {
            return Err(Error::Name);
        }
        let script = call_script(crate::find_remote_control!(), name);
        let limits = ScriptLimits {
            output: limits.output,
            idle: limits.idle,
        };
        let mut reply = Vec::new();
        let mut ran = Err(crate::Error::ScriptSpawn(
            io::ErrorKind::NotConnected.into(),
        ));
        (self.open)(&mut |mut command| {
            command.arg(format!("/bin/sh -c {}", shell_quote(&script)));
            let cancelled = AtomicBool::new(false);
            ran = run_script_command(command, request, &mut reply, limits, &cancelled);
        })
        .map_err(crate::Error::ScriptSpawn)?;
        outcome(ran, reply)
    }
}
