# Settings > Commit signing: the key agents sign Git commits with
# (docs/remote-signing-plan.md).
settings-signing-section = Commit signing
settings-signing-lead = How the commits and tags your agents make are signed, on every computer.
settings-signing-working = Working…
settings-signing-mode = When an agent commits
settings-signing-auto = Sign without me
settings-signing-auto-description = Commits are signed at once, even with your other devices off.
settings-signing-confirm = Confirm every commit
settings-signing-confirm-description = Each commit waits in its chat until you approve it, on any of your devices. The computer then signs. After 10 minutes without an answer, it is made unsigned.
settings-signing-phone = Sign on my phone
settings-signing-strongest = Strongest
settings-signing-phone-description = You sign each commit on your iPhone or iPad, with Face ID or Touch ID. No computer can sign without you. If you do not answer within 10 minutes, the commit stops.
settings-signing-phone-setup = Set up your phone first
settings-signing-phone-setup-description = On an iPhone or iPad paired with this computer, open Settings > Commit Signing and pick Sign on My Phone. It makes its own key and takes you through the rest.
settings-signing-phone-confirm = Sign only on your phone?
settings-signing-phone-confirm-description = { $devices } will sign every commit, so add its key to GitHub first. Any shared key is removed from every computer, and going back later means making a new one.
settings-signing-phone-switch = Switch to my phone
settings-signing-phone-cancel = Cancel
settings-signing-devices = Devices that sign
settings-signing-devices-description = Each has a key of its own, which GitHub has to know. To add another iPhone or iPad, open Settings > Commit Signing on it.
settings-signing-no-device = No phone signs for this computer
settings-signing-no-device-description = Commits here fail until one does. On your iPhone or iPad, open Settings > Commit Signing and set it up.
settings-signing-computers-phone = Computers
settings-signing-computers-phone-count = { $count ->
    [0] They ask your phone, and keep no key.
    [one] They ask your phone. 1 still has the shared key, or may.
   *[other] They ask your phone. { $count } still have the shared key, or may.
}
settings-signing-asks-phone = Asks your phone.
settings-signing-phoneless = No phone that signs is paired with it, so commits there fail.
settings-signing-unasked-phone = Until its key is removed, it can sign without you.
settings-signing-fingerprint = Fingerprint
settings-signing-key = Signing key
settings-signing-description = Lets agents sign commits without your hardware key or passphrase. The key can only sign. Sheprd copies it to the computers in your fleet that can protect it, in the Keychain on a Mac, or with a TPM or the desktop keyring on Linux. A computer that joins later gets it when you copy it there.
settings-signing-elsewhere = Another Sheprd on this computer manages this key. Open Settings in the one you started first.
settings-signing-lost = The list of computers with this key could not be read, so some may be missing below. To be safe, make a new key.
settings-signing-unsaved = Sheprd could not write down which computer the key goes to, so it did not copy it.
settings-signing-create = Create key
settings-signing-on = Agents in new chats sign with this key. Anything running as you on a computer below, an agent included, can use or copy it, even when commits wait for you. If one may have, make a new key and delete the old one on GitHub.
settings-signing-failed = That did not work: { $error }
settings-signing-replace = New key
settings-signing-replace-confirm = Replace everywhere
settings-signing-remove = Remove
settings-signing-remove-confirm = Remove everywhere
settings-signing-github = Add it to GitHub
settings-signing-github-description = Paste the key there and choose Signing Key as its type. Until then, GitHub shows these commits as Unverified.
settings-signing-copy = Copy key
settings-signing-copied = Copied
settings-signing-open-github = Copy and open GitHub
settings-signing-computers = Computers with this key
settings-signing-computers-count = { $count ->
    [0] No computer has the private key.
    [one] 1 computer has the private key, or may.
   *[other] { $count } computers have the private key, or may.
}
settings-signing-check = Check now
settings-signing-checking = Checking…
settings-signing-here = { $name } (this computer)
settings-signing-holds-tpm = Has the key, sealed by its TPM.
settings-signing-holds-keychain = Has the key, in its Keychain.
settings-signing-holds-keyring = Has the key, in its desktop keyring. It signs only while that is unlocked.
settings-signing-unprotected = Cannot protect the key, so it was not copied. Commits there are unsigned.
settings-signing-new = Joined your fleet after you made the key, so it was not copied. Commits there are unsigned.
settings-signing-old = The sheprd-remote-control helper is missing or too old for signing. Commits there may be unsigned.
settings-signing-other = Has a newer key from another computer.
settings-signing-removed = Does not have the key.
settings-signing-unreachable = Cannot be reached.
settings-signing-waiting = Not checked yet.
settings-signing-may-have = It may still have a key.
settings-signing-unasked = It has not heard that commits wait for you, so it still signs without asking.
settings-signing-left = Left your fleet and may still have the key. To be safe, make a new key and delete the old one on GitHub.
settings-signing-copy-here = Copy here
settings-signing-use-this = Use this key
settings-signing-forget = Forget
settings-signing-forget-confirm = Forget it

settings-signing-helper-old = The signing helper needs an update on { $hosts }.
settings-signing-helper-review = Update helpers…
settings-signing-helper-confirm = Install sheprd-remote-control in your home folder over SSH on { $hosts }? Sheprd will check signing again.
settings-signing-helper-install = Install helpers
settings-signing-helper-progress = Updating signing helpers… { $done } of { $total } complete
settings-signing-helper-updated = { $host } · Signing helper updated.
settings-signing-helper-skipped = { $host } · Skipped because the connection or signing status changed.
settings-signing-helper-failed = { $host } · Update failed. { $error }
settings-signing-helper-dismiss = Dismiss
