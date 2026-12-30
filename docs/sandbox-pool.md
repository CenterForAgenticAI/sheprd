# Sandbox capacity and prewarming

Set limits in the environment of the **broker process**. A client connecting
to an existing broker uses that broker's settings. Restart the broker to
change these values.

| Variable | Meaning |
| --- | --- |
| `SHEPRD_SANDBOX_SLOTS` | Lower the sandbox limit. Accepts 0 to 32. |
| `SHEPRD_DESKTOP_SLOTS` | Lower the desktop VM limit. Accepts 0 to 32. |
| `SHEPRD_SANDBOX_POOL` | Keep 1 to 4 fresh, running clones of one trusted sandbox template as capacity allows. Use `TEMPLATE:COUNT`. Unset by default. |

Omit a slot limit for automatic sizing. Zero disables new starts and image
claims in that class. An invalid slot limit disables that class with a warning.
An invalid pool setting leaves prewarming off. Existing machines on disk remain
available for inspection and deletion.

## Try it

With a broker running, save a clean, stopped sandbox and check the template
name. Every clone inherits what is on the disk. Remove credentials, workspaces
and other private data before saving.

```sh
sheprd-machine-broker sandbox template clean build-base
sheprd-machine-broker sandbox templates
```

For a foreground broker, use these settings the next time it starts.

```sh
SHEPRD_DESKTOP_SLOTS=2 SHEPRD_SANDBOX_SLOTS=4 \
  SHEPRD_SANDBOX_POOL=build-base:1 sheprd-machine-broker serve
```

Run a task from another shell.

```sh
sheprd-machine-broker sandbox task build-base -- uname -a
```

The same path serves [broker client](../crates/sheprd-machine-broker-client/README.md)
disposable image claims and MCP `vm_claim {"image":"build-base"}`. Leave
`name_prefix` unset or use the image name. Use the default lease network
policy. The pool adds no network, credential, file or command grants. Call
`start` as usual. A claim can get a running guest or a cold clone if the
pool is empty. A custom prefix, a different template or a persistent claim
uses a fresh disk copy. The audit log records `sandbox_prewarm` and marks a
successful checkout as `prewarmed` in the `claim_image` entry.

## How the broker counts machines

Desktop VMs and sandboxes have separate slot limits, priority queues and
reservations. The broker uses the sandbox flag on the image for a claim
and checks the actual machine again at start. Creating a named, stopped
machine and forking a disk require no running slot.

Both classes allow at most one slot per two host CPUs, up to 32. The host
settings reserve 4 GiB for the OS where possible, with a minimum guest
budget of 2 GiB. A sandbox slot assumes 2 GiB and a desktop slot assumes
4 GiB, with at least one desktop slot before caps. Desktop slots also respect
the platform limit and external VM count. The existing `capacity` and
`status.capacity` replies show desktop slots. A free slot cannot guarantee
that a particular guest fits.

Before boot, the broker also checks the sum of configured vCPUs and RAM
across both classes, including pending starts and idle pool guests. It
reserves the original boot allocation when resuming a saved guest or
rediscovering a running one. Changes to CPU and memory apply on the next
cold boot. External processes have no per-guest allocations in this budget.
The option to keep a slot for the person applies separately to each class
when it has at least two slots. An idle clone can be discarded to make
room for a requested machine.

## Lifetime and cleanup

One worker clones and boots at most one guest at a time. Idle clones stay
reserved and hidden from the machine list. Checkout grants a new disposable
lease and permanently removes the clone from the pool. A release, expiry or
emergency disconnect uses the broker's normal disposable cleanup. The worker
replenishes from the template. It never takes a used disk back. A person can
explicitly keep a checked-out machine, which removes it from pool cleanup.

The worker checks for work every two seconds and backs off after errors or
eviction. Failed stops and deletions remain reserved for retry. Emergency
disconnect and deleting or renaming the template disable prewarming until
the next broker start. Normal shutdown joins the worker and drains remaining
pool clones. Pool membership is in memory. After a forced process kill, check
the machine list for leftover clones before restarting tasks. The broker
never adopts or deletes an existing machine based on a name prefix.
