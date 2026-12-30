# Remote sandbox hosts

On a Mac or Linux computer, use a sandbox managed by a broker already running
under your account on a trusted SSH host. Each command opens its own OpenSSH
connection. Sheprd saves no host registration or credentials.

```text
sheprd-machine-broker sandbox remote HOST SOCKET SUBCOMMAND [ARGS...]
```

## Set up the connection

1. Choose a host you trust with the commands, source files and results. Use a
   dedicated alias in your local `~/.ssh/config`. For example, replace the
   following host name and user with your own.

   ```sshconfig
   Host build-box
       HostName build.example.org
       User dana
   ```

   Write the literal alias directly on a plain `Host` line. Wildcards,
   negations, quoted patterns and aliases declared only in included files
   do not qualify. Use ASCII letters, digits, dots, hyphens or underscores,
   starting with a letter or digit. Put the user and port in SSH config.
   OpenSSH still reads your configuration, including matching defaults.
   Use trusted settings without extra forwards, interactive helpers or
   commands. Verify the host key beforehand and set up noninteractive login.
2. On the host, confirm that the SSH server permits local Unix socket
   forwarding and that your user can run `sheprd-machine-broker status`.
   Find the broker's actual private socket. The usual path is
   `$HOME/.local/state/sheprd/app/machine-broker.sock` on that host.
   Check for a custom service path, `SHEPRD_MACHINE_BROKER_SOCKET` or
   `XDG_STATE_HOME` there.
3. Pass the absolute remote path literally. It can be up to 103 bytes.
   Use only ASCII letters, digits, dots, hyphens and underscores between
   slashes. There is no shell expansion of `~` or environment variables.

## Run commands

```sh
socket=/home/dana/.local/state/sheprd/app/machine-broker.sock
sheprd-machine-broker sandbox remote build-box "$socket" list --json
sheprd-machine-broker sandbox remote build-box "$socket" new review
sheprd-machine-broker sandbox remote build-box "$socket" run review -- uname -a
sheprd-machine-broker sandbox remote build-box "$socket" stop review
sheprd-machine-broker sandbox remote build-box "$socket" template review clean
sheprd-machine-broker sandbox remote build-box "$socket" task clean -- id
```

The supported commands are `new`, `run`, `delete`, `stop`, `clone`, `template`,
`import`, `diff`, `list`, `templates` and `task`. Use `--json` where the local
command supports it. The wrapper supplies its own `--socket`. Network policy,
port forwarding and credential delivery stay local to the sandbox host.

Use `run NAME -- COMMAND [ARG...]` for an existing sandbox or
`task TEMPLATE [REPO] -- COMMAND [ARG...]` for a disposable clone. Arguments after
`--` go to the guest through the broker protocol. The CLI returns the same
exit status as the corresponding local sandbox command.

When you supply `REPO`, the task uploads tracked files from that **local**
checkout, runs the command in `/workspace` and prints a patch for review.
Without `--json`, guest output goes to stderr so you can redirect stdout to
a patch file. For a persistent sandbox, use `import NAME [DIR]`, run commands
in the guest's `/workspace`, then use `diff NAME` to print the patch locally.
Check the files before uploading and keep secrets out of files and arguments.

## Connection lifetime

The CLI runs foreground `ssh -N -T -L` with batch authentication, strict host
key checks and `ExitOnForwardFailure`. It disables connection sharing, agent
and X11 forwarding, and GSSAPI credential delegation. The local listener lives
in a private temporary directory. It carries the ordinary broker protocol,
which grants access to your account's broker. The sandbox command allowlist
applies only to this CLI. Other programs running as your user could also
access that temporary socket.

Startup times out after 15 seconds. A successful local bind does not prove the
remote broker is listening. If the first request fails, check the host's
socket path, permissions and SSH forwarding policy. The CLI never retries a
command or falls back to the local broker.

On completion, failure or interruption the CLI kills and reaps its SSH child
and removes the local socket and directory. Interrupting the connection may
leave work already accepted by the remote broker running. Check `list` on
the same host before repeating an operation.
