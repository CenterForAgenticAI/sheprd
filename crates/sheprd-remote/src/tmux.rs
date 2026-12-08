//! Run a tmux control client or a short tmux command on its owning device.
use sheprd_client::{ConnectTarget, SshLane};
use sheprd_tmux::{CommandHost, CommandTask, Error, HostCommand, Tmux};

struct Device(ConnectTarget);

/// Whether `target` has a command transport that can run tmux.
pub fn supports(target: &ConnectTarget) -> bool {
    match target {
        ConnectTarget::Ssh { .. } | ConnectTarget::Wsl { .. } => true,
        #[cfg(feature = "cloud")]
        ConnectTarget::Cloud { .. } => true,
        _ => false,
    }
}

/// A saved session may be restored before its device is available.
pub fn on_host(tmux: Tmux, target: &ConnectTarget) -> Option<Tmux> {
    supports(target).then(|| tmux.on_host(Device(target.clone())))
}

impl CommandHost for Device {
    fn with_command(
        &self,
        script: &str,
        persistent: bool,
        run: CommandTask<'_>,
    ) -> Result<(), Error> {
        match &self.0 {
            ConnectTarget::Ssh { target, .. } => {
                let lane = if persistent {
                    SshLane::Stream
                } else {
                    SshLane::Quick
                };
                let (command, channel) =
                    sheprd_client::ssh::shared_script_command(target, script, lane)?;
                let host_command = match channel {
                    Some(channel) => HostCommand::with_lease(command, channel),
                    None => HostCommand::new(command),
                };
                run(host_command)
            }
            ConnectTarget::Wsl { distro, .. } => run(HostCommand::new(
                sheprd_client::wsl::script_command(distro, script)?,
            )),
            #[cfg(feature = "cloud")]
            ConnectTarget::Cloud {
                provider,
                account,
                id,
                ..
            } => crate::cloud::with_command(*provider, account, id, &false.into(), |mut cmd| {
                cmd.arg(format!("/bin/sh -c {}", sheprd_client::shell_quote(script)));
                run(HostCommand::new(cmd))
            })?,
            _ => Err(Error::Invalid),
        }
    }
}
