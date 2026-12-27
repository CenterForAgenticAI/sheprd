//! The host's dedicated tmux server, driven through the tmux adapter over
//! the same route Teleport's scripts take, so a terminal a move starts there
//! is one the app recognizes and recovers like its own.

use super::{Host, Route};
use sheprd_client::SshLane;
use sheprd_tmux::{CommandHost, CommandTask, Error, HostCommand, Tmux};

impl Host {
    /// The tmux adapter on this host's `sheprd` server.
    pub(in crate::teleport) fn tmux(&self) -> Tmux {
        Tmux::new(0).on_host(Scripted(self.clone()))
    }
}

/// Runs the adapter's commands where this host's scripts run.
struct Scripted(Host);

impl CommandHost for Scripted {
    fn with_command(
        &self,
        script: &str,
        persistent: bool,
        run: CommandTask<'_>,
    ) -> Result<(), Error> {
        let host = &self.0;
        match &host.route {
            Route::Local => {
                let mut command = sheprd_client::new_command("/bin/sh");
                sheprd_client::login_env::apply(&mut command);
                #[cfg(any(test, feature = "test-support"))]
                command.envs(host.env.iter().map(|(key, value)| (key, value)));
                if let Ok(path) = std::env::join_paths(host.local_search_path()) {
                    command.env("PATH", path);
                }
                command.args(["-c", script]);
                run(HostCommand::new(command))
            }
            Route::Ssh(target) => {
                let lane = if persistent {
                    SshLane::Stream
                } else {
                    SshLane::Quick
                };
                let (command, channel) = sheprd_client::ssh::shared_script_command_from(
                    host.made_for.0,
                    target,
                    script,
                    lane,
                )?;
                run(match channel {
                    Some(channel) => HostCommand::with_lease(command, channel),
                    None => HostCommand::new(command),
                })
            }
            Route::Wsl(distro) => run(HostCommand::new(sheprd_client::wsl::script_command(
                distro, script,
            )?)),
            #[cfg(feature = "cloud")]
            Route::Cloud {
                provider,
                account,
                id,
            } => crate::cloud::with_command(*provider, account, id, &false.into(), |mut cmd| {
                cmd.arg(format!("/bin/sh -c {}", sheprd_client::shell_quote(script)));
                run(HostCommand::new(cmd))
            })?,
        }
    }
}
