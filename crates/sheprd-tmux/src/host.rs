//! Command transport for a tmux server on another host.
use super::{Error, Result, Tmux};
use sheprd_client::shell_quote;
use std::{any::Any, process::Command, sync::Arc};

/// A prepared command plus an optional lease (such as a shared SSH mux
/// channel) that must outlive the spawned child process.
pub struct HostCommand {
    pub command: Command,
    lease: Option<Box<dyn Any + Send>>,
}

impl HostCommand {
    pub fn new(command: Command) -> Self {
        Self {
            command,
            lease: None,
        }
    }

    pub fn with_lease(command: Command, lease: impl Send + 'static) -> Self {
        Self {
            command,
            lease: Some(Box::new(lease)),
        }
    }

    pub(super) fn into_parts(self) -> (Command, Option<Box<dyn Any + Send>>) {
        (self.command, self.lease)
    }
}

impl From<Command> for HostCommand {
    fn from(command: Command) -> Self {
        Self::new(command)
    }
}

/// Keep the host's channel or temporary credentials alive until the command
/// completes, or transfer a persistent channel lease into [`HostCommand`] so
/// the returned terminal holds it until its child is reaped.
pub trait CommandHost: Send + Sync {
    fn with_command(&self, script: &str, persistent: bool, run: CommandTask<'_>) -> Result<()>;
}

pub type CommandTask<'a> = Box<dyn FnOnce(HostCommand) -> Result<()> + 'a>;

impl Tmux {
    pub fn on_host(mut self, host: impl CommandHost + 'static) -> Self {
        self.target = Some(Arc::new(host));
        self
    }

    pub(super) fn with_command<T>(
        &self,
        command: Command,
        persistent: bool,
        run: impl FnOnce(HostCommand) -> Result<T>,
    ) -> Result<T> {
        let Some(host) = &self.target else {
            return run(HostCommand::new(command));
        };
        with_script(host.as_ref(), &remote_script(&command)?, persistent, run)
    }
}

pub(super) fn with_script<T>(
    host: &dyn CommandHost,
    script: &str,
    persistent: bool,
    run: impl FnOnce(HostCommand) -> Result<T>,
) -> Result<T> {
    let mut output = None;
    host.with_command(
        script,
        persistent,
        Box::new(|command| {
            output = Some(run(command)?);
            Ok(())
        }),
    )?;
    output.ok_or(Error::Invalid)
}

pub(super) fn remote_script(cmd: &Command) -> Result<String> {
    // Noninteractive SSH shells commonly omit Homebrew's bin directory.
    let mut script = String::from(
        "unset TMUX\nPATH=\"$PATH:/opt/homebrew/bin:/usr/local/bin:$HOME/.local/bin\"\nexport PATH\nexec tmux",
    );
    for arg in cmd.get_args() {
        script.push(' ');
        script.push_str(&shell_quote(arg.to_str().ok_or(Error::Invalid)?));
    }
    Ok(script)
}
