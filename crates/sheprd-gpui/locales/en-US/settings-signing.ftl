# Settings > Commit signing: the key agents sign Git commits with
# (docs/remote-signing-plan.md).
settings-signing-section = Commit signing
settings-signing-lead = One key signs the commits and tags your agents make, on every computer.
settings-signing-working = Working…
settings-signing-mode = When an agent commits
settings-signing-auto = Sign without me
settings-signing-auto-description = Commits are signed at once, even with your other devices off.
settings-signing-confirm = Confirm every commit
settings-signing-confirm-description = Each commit waits in its chat until you approve it, on any of your devices. After 10 minutes without an answer, it is made unsigned.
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
settings-signing-old = Needs a newer Sheprd. Until then, commits there may be unsigned.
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
