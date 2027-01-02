# Linux sandboxes on Apple silicon

Use the broker bundled with an up-to-date Sheprd or Sheprd VM installation.
Its signed `sheprd-vm` helper runs the guest through Virtualization.framework.
A standalone broker binary also needs that helper installed. If an older
helper still owns running machines, stop or suspend them before updating.

The first sandbox downloads a pinned ARM64 Ubuntu image and matching kernel
on the Mac. Subsequent sandboxes reuse that base. The guest boots directly
from the kernel with a read-only base, a read-only tools disk and a private
sparse disk for changes. Stopping preserves those changes. A template copies
the stopped disk, and each clone gets its own hostname and machine ID.

The guest is offline. It has loopback, with no network adapter, host NAT,
shared folders, screen, input devices or shared clipboard. The broker talks
to the command agent over virtio sockets on port 7470. Closing the app leaves
the guest running in the VM service.

## Check a build on a Mac

With the broker running, pick an unused name and run these commands. The
first run should show `aarch64` and only the `lo` interface. The machine ID
and the file in `/root` should survive the cold boot.

```sh
sheprd-machine-broker sandbox new vz-check
sheprd-machine-broker sandbox run vz-check -- uname -m
sheprd-machine-broker sandbox run vz-check -- ip -brief link
sheprd-machine-broker sandbox run vz-check -- sh -c 'cat /etc/machine-id | tee /root/before'
sheprd-machine-broker sandbox stop vz-check
sheprd-machine-broker sandbox run vz-check -- cmp /root/before /etc/machine-id
sheprd-machine-broker sandbox stop vz-check
sheprd-machine-broker sandbox delete vz-check
```

For a clone check, save the stopped machine as a template before deleting it.
In a clone, `/root/before` should still contain the original ID, and
`/etc/machine-id` should differ. The Mac always cold-boots Linux sandboxes.
