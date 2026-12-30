# `sheprd-machine-broker-client`

Standalone protocol types and blocking local-socket client for
`sheprd-machine-broker`.

Designed for reuse by Sheprd, Moltis, ms-hub, menu bar apps, and standalone
MCP servers without depending on GPUI, Tokio, or macOS frameworks.

## Quick start

```rust,no_run
use sheprd_machine_broker_client::{
    Client,
    protocol::{ClaimTarget, LeasePolicy, Owner, OwnerKind},
};

let mut client = Client::connect_default()?;
let owner = Owner::new("moltis-1", "Moltis", OwnerKind::Agent)?;
let lease = client.claim(
    ClaimTarget::Image {
        image: "macos-dev".into(),
        name_prefix: Some("moltis".into()),
    },
    owner,
    LeasePolicy::disposable(120),
)?;
client.start(&lease.lease_id)?;
let exec = client.agent_exec(&lease.lease_id, vec!["uname".into(), "-a".into()], None, 30_000)?;
println!("{}", exec.stdout);
client.release(&lease.lease_id)?;
# Ok::<(), sheprd_machine_broker_client::Error>(())
```

To show people where a client works, add its project and worktree with
`owner.with_context(Some(OwnerContext::new("forecast", Some("week-view".into()))?))`.
These are names, never paths, and grant nothing.

## Agent log

`log_write` keeps what an agent is about to run, on any computer, and returns
the entry once it is on disk. `log_finish` adds how it went, once, and only for
the owner that wrote it. `log_read` lists the entries, newest first;
`before_id` reads on from the last one of a reply. The broker
runs and checks none of it. Show people whose words these are.

`log_connect` and `log_disconnect` decide which other computers may write to it
over SSH, and are for people only.

## For people only

`create_linux` and `create_macos` make a machine from nothing, and
`cancel_install` stops that. One install runs at a time. Poll `status` for its
`install`: the phase, the bytes downloaded, and for a Mac the `percent` of
macOS on its disk. `update_settings` changes what agents may do. The broker
refuses all of these to an owner that is not `OwnerKind::Human`, but it cannot
check what a program of the same user says it is.

## Restart after an update

On macOS and Linux, Sheprd checks the installed service's executable, socket
and process ID before restarting an older release. A dedicated local client
sends `PrepareRestart` and keeps the connection open after `RestartReady`.
The broker refuses a handoff during a request, lease, install, pending deletion
or a broker-owned Linux guest's lifetime. During handoff new requests get
`Busy`. Closing the connection cancels the reservation. It expires after 30
seconds if the caller stalls.

A broker predating this protocol needs one manual restart. When leases,
installs and Linux guests have stopped, run `sheprd-machine-broker service
restart` for the installed service, or quit and reopen the menu bar app for
its embedded broker. The manual command unconditionally ends all leases.
