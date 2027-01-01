# Add Device > Nearby Sheprd: another computer running Sheprd within
# Bluetooth range, on another network. $computer is the name that computer
# gives itself.

devices-nearby-intro = On the other computer, click the phone icon at the top right. If a menu opens, choose Pair device. Then click its name here. Different Wi-Fi networks are fine.
devices-nearby-looking = Looking for computers over Bluetooth…
devices-nearby-pair = Pair
devices-nearby-pair-named = Pair with { $computer }
devices-nearby-platform-unsupported = Finding computers over Bluetooth needs macOS, Linux, or Windows.
devices-nearby-bluetooth-off = Turn on Bluetooth to find computers nearby.
devices-nearby-bluetooth-allow = To find computers nearby, allow Sheprd in System Settings > Privacy & Security > Bluetooth.
devices-nearby-bluetooth-unsupported = This computer has no Bluetooth to find computers nearby with.
devices-nearby-unavailable = Bluetooth is not available in this window.
devices-nearby-connecting = Connecting to { $computer }…
# The six digits follow on their own line.
devices-nearby-compare = Check that { $computer } shows this code:
devices-nearby-claiming = Asking { $computer } through its relays…
devices-nearby-waiting = Click Allow on { $computer } if the codes match.
devices-nearby-saving = Checking Herdr on { $computer } through its relays…
devices-nearby-cancel = Cancel
# $error is the reason, in a sentence of its own.
devices-nearby-failed = Pairing stopped: { $error }
devices-nearby-lost = Lost { $computer } over Bluetooth before the codes were shown. Bring the two closer and try again.
devices-nearby-no-herdr = { $computer } was paired, but Herdr does not answer there. Open Sheprd on it, then pair again.
devices-nearby-no-answer = { $computer } was paired, but could not be reached through its relays. Check that Remote Login is on there and that its relays are listening.
devices-nearby-save-failed = { $computer } was paired, but could not be saved: { $error }

## A pairing link, for a computer on another network out of Bluetooth range.

devices-nearby-link-intro = Out of Bluetooth range? Click Copy link on the other computer and paste the link here.
devices-nearby-link-placeholder = Pairing link
devices-nearby-link-pair = Pair

## Hosts discovered from other connected computers, added directly through relays.

devices-nearby-hosts-heading = From your other hosts
devices-nearby-hosts-checking = Checking your other hosts…
devices-nearby-host-via = on { $host }
devices-nearby-host-add = Add
devices-nearby-inspecting = Checking { $computer } via { $via }…
devices-nearby-enrolling = Adding { $computer } via { $via }…
devices-nearby-enroll-ssh = Could not reach { $computer } from { $via }: { $error }
devices-nearby-enroll-outdated = Update Sheprd on { $computer } before adding it through { $via }.
devices-nearby-enroll-no-relay = { $computer } is not listening on a relay. Turn on Remote control relays or run sheprd-relay-agent there.
devices-nearby-enroll-peer-missing = { $via } does not have sheprd-remote-control installed to reach { $computer } through its relay.
devices-nearby-enroll-mismatch = { $via } returned an unexpected identity for { $computer }. Refusing to add it.
devices-nearby-enroll-empty = empty answer
devices-nearby-enroll-missing-login = missing SSH login or host keys
devices-nearby-desktop-keys-failed = desktop-keys failed
devices-nearby-desktop-save-failed = desktop-save failed
devices-nearby-enroll-failed = Could not add { $computer } via { $via }: { $error }
devices-nearby-confirm-host-key = Enter { $computer }'s SSH host key fingerprint to verify it before adding via { $via }.
devices-nearby-confirm-host-key-hint = Run ssh-keygen -lf { $host_file } on { $computer } and paste the SHA256 fingerprint below.
devices-nearby-confirm-host-key-placeholder = SHA256:…
devices-nearby-confirm-host-key-mismatch = That fingerprint does not match { $computer }. Check the key on { $computer } and try again.
devices-nearby-confirm-host-key-trust = Trust and add
