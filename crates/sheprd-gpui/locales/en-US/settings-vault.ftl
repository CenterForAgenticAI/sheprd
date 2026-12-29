# Settings > Vault: the desktop vault (docs/mobile-secret-vault-plan.md, Desktop vault).
settings-vault-section = Vault
settings-vault-lead = Secrets your agents can use, sealed on this computer. Listing them needs no unlock; reading a value does.
settings-vault-status = Vault lock
settings-vault-status-description = Unlock just this once or for ten minutes, lock now, and absorb Sheprd's waiting credentials.
settings-vault-locked = Locked
settings-vault-locked-description = Values stay sealed. Unlock to reveal, edit, or fill secrets.
settings-vault-unlocked = Unlocked
settings-vault-unlocked-description = Unlocked for { $time }. It locks when the screen locks, the computer sleeps, or Sheprd quits.
settings-vault-unlock-once = Just this once
settings-vault-unlock-window = Allow for 10 minutes
settings-vault-lock-now = Lock now · { $time }
settings-vault-unlocking = Unlocking…
settings-vault-working = Working…
settings-vault-unavailable = Vault unavailable
settings-vault-unavailable-description = Sheprd could not find its configuration directory, where the vault lives.
settings-vault-reading = Reading the vault…
settings-vault-failed = The vault action failed
settings-vault-pending = { $count ->
    [one] One Sheprd credential is waiting
   *[other] { $count } Sheprd credentials are waiting
}
settings-vault-pending-description = Saved while the vault was locked: { $names }.
settings-vault-absorb = Absorb { $count } pending
settings-vault-absorbed = Absorbed { $count } pending credentials. { $conflicts ->
    [0] {""}
   *[other] { $conflicts } stay waiting: an entry you made has the same name.
}
settings-vault-entries = Secrets
settings-vault-entries-search = Names, labels, scopes, and sync of the secrets in the vault.
settings-vault-entries-description = { $count ->
    [0] No secrets yet. Add one to fill agents' secret requests from the vault.
    [one] One secret.
   *[other] { $count } secrets.
}
settings-vault-add = Add secret
settings-vault-reveal = Reveal
settings-vault-hide = Hide · { $seconds }s
settings-vault-edit = Edit
settings-vault-delete = Delete
settings-vault-delete-confirm = Delete { $name }
settings-vault-cancel = Cancel
settings-vault-sync-synced = Synced
settings-vault-sync-leased = Leased from { $owner }
settings-vault-sync-local = Local only
settings-vault-origin-sheprd = Sheprd
settings-vault-origin-user = You
settings-vault-deliveries = { $count ->
    [one] 1 delivery
   *[other] { $count } deliveries
}
settings-vault-scope-anywhere = Ask every time
settings-vault-scope-any = Any computer
settings-vault-scope-this = This computer
settings-vault-scope-computers = { $count ->
    [one] 1 computer
   *[other] { $count } computers
}
settings-vault-scope-repositories = { $count ->
    [one] 1 repository
   *[other] { $count } repositories
}
settings-vault-form-add = New secret
settings-vault-form-edit = Edit { $name }
settings-vault-form-name = Name
settings-vault-form-label = Label
settings-vault-form-label-placeholder = What it is for
settings-vault-form-note = Note
settings-vault-form-value = Value
settings-vault-form-value-placeholder = Paste the secret
settings-vault-form-value-keep = Leave empty to keep the current value
settings-vault-form-scope = Who may receive it
settings-vault-form-repositories = Repositories
settings-vault-form-repositories-placeholder = github.com/owner/repo, separated by commas
settings-vault-form-destination = Default destination
settings-vault-form-save = Save
settings-vault-form-saving = Saving…
settings-vault-form-invalid-name = Use letters, digits, and underscores, starting with a letter or an underscore.
settings-vault-form-duplicate-name = Another secret is already named { $name }.
settings-vault-form-invalid-text = The label or note is too long.
settings-vault-form-missing-value = Enter a value.
settings-vault-form-invalid-destination = Use env-file:PATH, file:PATH, keychain:NAME, or env.
settings-vault-form-not-read = Wait until the vault has been read.
settings-vault-sync = Fleet sync
settings-vault-sync-search = How the vault's entries travel to your other devices.
settings-vault-sync-member = This computer is in a fleet: entries sync to the members their scope covers, and changes made here reach your phones as proposals.
settings-vault-sync-none = This computer is in no fleet, so entries stay here.
settings-vault-methods = Unlock methods
settings-vault-methods-description = Each method wraps the same vault key, and any one unlocks it.
settings-vault-methods-none = None enrolled yet. The first unlock enrolls this computer's keyring.
settings-vault-method-keyring = This computer's keyring
settings-vault-method-touch-id = Touch ID
settings-vault-method-hello = Windows Hello
settings-vault-method-fido2 = Security key
settings-vault-method-gpg = GPG card
settings-vault-method-phone = Paired phone
settings-vault-method-remove = Remove
settings-vault-sync-now = Sync now
settings-vault-syncing = Syncing…
settings-vault-sync-peers = { $count ->
    [0] No devices receive the vault yet
    [one] 1 device receives the vault
   *[other] { $count } devices receive the vault
}
settings-vault-sync-never = never synced
settings-vault-sync-last-ok = last synced { $ago }
settings-vault-sync-last-failed = last sync failed { $ago }
settings-vault-sync-resync = Resync needed
settings-vault-sync-pending = { $count } waiting
settings-vault-sync-conflicts = Not applied, an entry here already has the name: { $names }.
settings-vault-ago-now = just now
settings-vault-ago-minutes = { $count } min ago
settings-vault-ago-hours = { $count } h ago
settings-vault-ago-days = { $count } d ago
settings-vault-enroll = Enroll
settings-vault-enroll-phone = Paired phone { $phone }
settings-vault-enroll-phone-description = Unlock from this phone with Face ID or a fingerprint when no other method is at hand.
settings-vault-hardware = Hardware key
settings-vault-hardware-unchecked = Look for a GPG key on a smartcard or security key. Software-only keys are refused.
settings-vault-hardware-card = GPG card { $serial } holds key { $key }.
settings-vault-hardware-check = Check GPG card
settings-vault-hardware-checking = Checking…

# The commit signing card: the key agents sign Git commits with.
settings-vault-commit = Commit signing key for agents
settings-vault-commit-description = Lets agents sign commits without your hardware key or passphrase. The key can only sign. Sheprd copies it to the computers in your fleet that can protect it, in the Keychain on a Mac, or with a TPM or the desktop keyring on Linux. A computer that joins later gets it when you copy it there.
settings-vault-commit-elsewhere = Another Sheprd on this computer manages this key. Open Settings in the one you started first.
settings-vault-commit-lost = The list of computers with this key could not be read, so some may be missing below. To be safe, make a new key.
settings-vault-commit-unsaved = Sheprd could not write down which computer the key goes to, so it did not copy it.
settings-vault-commit-create = Create key
settings-vault-commit-on = Agents in new chats sign commits with this key. Nobody can copy it off a disk, but anything running as you on a computer below, an agent included, can sign with it and can copy it. If one may have, make a new key and delete the old one on GitHub.
settings-vault-commit-failed = That did not work: { $error }
settings-vault-commit-replace = New key
settings-vault-commit-replace-confirm = Replace everywhere
settings-vault-commit-remove = Remove
settings-vault-commit-remove-confirm = Remove everywhere
settings-vault-commit-github = Add it to GitHub
settings-vault-commit-github-description = Paste the key there and choose Signing Key as its type. Until then, GitHub shows these commits as Unverified.
settings-vault-commit-copy = Copy key
settings-vault-commit-copied = Copied
settings-vault-commit-open-github = Copy and open GitHub
settings-vault-commit-computers = Computers with this key
settings-vault-commit-computers-count = { $count ->
    [0] No computer has the private key.
    [one] 1 computer has the private key, or may.
   *[other] { $count } computers have the private key, or may.
}
settings-vault-commit-check = Check now
settings-vault-commit-checking = Checking…
settings-vault-commit-here = { $name } (this computer)
settings-vault-commit-holds-tpm = Has the key, sealed by its TPM.
settings-vault-commit-holds-keychain = Has the key, in its Keychain.
settings-vault-commit-holds-keyring = Has the key, in its desktop keyring. It signs only while that is unlocked.
settings-vault-commit-unprotected = Cannot protect the key, so it was not copied. Commits there are unsigned.
settings-vault-commit-new = Joined your fleet after you made the key, so it was not copied. Commits there are unsigned.
settings-vault-commit-old = Needs a newer Sheprd.
settings-vault-commit-other = Has a newer key from another computer.
settings-vault-commit-removed = Does not have the key.
settings-vault-commit-unreachable = Cannot be reached.
settings-vault-commit-waiting = Not checked yet.
settings-vault-commit-may-have = It may still have a key.
settings-vault-commit-left = Left your fleet and may still have the key. To be safe, make a new key and delete the old one on GitHub.
settings-vault-commit-copy-here = Copy here
settings-vault-commit-use-this = Use this key
settings-vault-commit-forget = Forget
settings-vault-commit-forget-confirm = Forget it
