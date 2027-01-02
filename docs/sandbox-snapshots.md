# Firecracker boot snapshots on Linux

Start the broker with the option in its environment.

```sh
SHEPRD_SANDBOX_SNAPSHOTS=1 sheprd-machine-broker serve
```

Use the usual [sandbox commands](cli.md#sandboxes-on-linux). Set the variable
on the process that runs the VMs. A client talking to an already running
broker cannot switch this on. Unset it and restart the broker for cold boots.
The default is off. Sandboxes over 4 GiB always cold boot.

The first start builds a full [Firecracker snapshot](https://github.com/firecracker-microvm/firecracker/blob/v1.19.0/docs/snapshotting/snapshot-support.md)
in the pinned base's private `boot-template` directory. Allow the size of
guest RAM plus 1 GiB of free space. One template per base is retained. It is
replaced when the host reboots, the base or bootstrap changes, or a start
needs different CPU, memory or disk geometry. Keep these files private and
local. Never edit or truncate the memory file while a guest is running.
A failed snapshot start returns an error. The broker does not retry a
possibly resumed guest on the same disk.

A separate builder boots Ubuntu with only an init script and a blank disk.
It waits on vsock before any client connects, the sandbox disk is
mounted or an agent starts. The broker pauses it, saves memory and device
state, and terminates it. Each start loads that state into a new paused
process with its own vsock. The broker replaces both placeholder devices
before resuming and removes the API socket. A one-use guest listener accepts
the host's time and fresh randomness, forces a kernel reseed, and exits.
Init invalidates cached block data, reads the current tools and identity,
and mounts the sandbox's own persistent disk.

The snapshot skips kernel startup. It does not save running commands or
erase files. Disk clones still copy what was written to their source disk,
including any credentials left there. Kernel state such as address-space
randomization can be shared between restores. Leave this option off for
workloads requiring a completely independent kernel boot.

## Verify a restore

On a KVM host, point the opt-in test at a trusted local directory containing
the pinned `firecracker`, `kernel` and `base.img`. The test creates temporary
disks and a private template, starts two machines, then starts the first
one again. It checks template reuse, disk isolation and persistence, host
time, per-machine identity and fresh Linux boot IDs.

```sh
SHEPRD_TEST_FIRECRACKER_BASE=/absolute/path/to/base \
  cargo test --locked -p sheprd-machine-host --lib restore_twice_from_one_clean_boot -- --ignored --nocapture
```

## Check a Linux build

On an x86_64 or ARM64 Linux host with KVM access and several GiB of
temporary space, run the opt-in test from the repository root.

```sh
cargo build --locked -p sheprd-machine-broker --bin sheprd-machine-broker
python3 scripts/test-firecracker-sandbox.py target/debug/sheprd-machine-broker
```

It downloads the pinned base into a private temporary home, starts its own
brokers and checks cold boot, network policy reset, distinct identities,
workspace patch export and disposable clone cleanup across a restart. Set
`HERDR_TEST_TMPDIR` to a short, existing parent directory if needed.
