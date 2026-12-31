# Plan: sign Git commits from any Sheprd device

An agent runs a plain `git commit` on a computer. The phone in the person's
hand, or Sheprd on the other Mac they are using, shows the commit. They
approve with Face ID, a fingerprint or Touch ID, and Git gets its signature.
The private key never leaves that device, and nobody has to touch the
YubiKey plugged into the first computer.

**Phase 1's code is written (Phases); no real device has signed with it yet,
and the phase 0 spikes are still to run.** The owner settled the main
questions on 2026-12-10 (Decided); choices still marked *(proposed)* need
confirmation before their phase. Read
`AGENTS.md` first. This plan builds on `docs/mobile-secret-vault-plan.md`,
whose request, answer and audit path is the closest thing that exists.

## Answer

**It is possible, and Git needs no patch.** Each device gets its own
non-exportable P-256 key, registered on GitHub as a signing key. Git calls a
small helper in place of `ssh-keygen`. The helper hands the whole commit to
this computer's `sheprd-remote-control`, which sends it through the existing
encrypted channel to the device. The device works out what it is signing from
the commit itself, asks the person, and signs.

Three findings shape the design:

1. **Use `gpg.ssh.program`, not an ssh-agent, for commits and tags.** Git
   gives that program the full commit object. An agent only gets a 64-byte
   hash, which no device can describe or check.
2. **The device can verify most of what it shows.** The commit names its
   tree and parent by hash, so the device can recompute the changed files
   from Git's own objects. The repository, the branch and the asking chat
   cannot be proved, and are shown as claims.
3. **SSH login is a different promise.** A device can prove which server it
   is logging in to, never what the connection will then do. It comes later,
   with its own key and its own wording.

## What was tested

Run on 2026-12-10 in a temporary folder with its own `HOME`, throwaway keys
and repositories. No personal key, agent or setting was used. macOS 27.0.1,
Git 2.55.0, OpenSSH 10.5p1.

| Question | Result |
| --- | --- |
| Can a Secure Enclave key sign what Git accepts? | **Yes.** A CryptoKit `SecureEnclave.P256` key signed a commit and a tag through a `gpg.ssh.program` helper. `git verify-commit` and `verify-tag` said `Good "git" signature ... with ECDSA key`. |
| Can the same key pose as a security key (`sk-ecdsa`)? | Yes, also accepted. It gains nothing here (Key type). |
| What does the helper receive? | `-Y sign -n git -f KEYFILE -U BUFFER`, where `BUFFER` is the exact commit or tag object: tree, parents, author, committer, message. |
| What does an ssh-agent receive for the same commit? | 95 bytes: `SSHSIG`, the namespace `git`, and a SHA-512 hash. |
| Can it be set up without touching Git's config files? | **Yes**, with `GIT_CONFIG_COUNT` variables in the environment. Setting only the program and `gpg.ssh.defaultKeyCommand` is enough. |
| Can the device list changed files itself? | **Yes.** A script given only the signed bytes and raw Git objects checked every hash and derived `A src/sk/a.txt`. |
| What does that cost? | For the last 200 non-merge commits of this repository: 23 objects and 39 KB at the median, 132 KB at the 95th percentile, 255 KB at most (commits and trees, no file contents). |
| Does Git wait for a slow helper? | Yes, with no timeout of its own. `git commit` leaves `index.lock` free while it waits. **`git commit -a` holds it**, which blocks other Git writes in that worktree. |
| What if the waiting `git` is killed? | No commit is made, but **the helper keeps running**, so it must watch for its parent's end and withdraw the request. |
| What if the helper refuses? | `fatal: failed to write commit object`, exit 128. Changes stay staged, and the helper's message reaches the agent. |
| Can the helper let a commit through unsigned? | **Yes.** When it exits 0 and leaves an empty signature file, Git writes a normal commit with no signature header, and `git fsck` is clean. Git does not document this. |
| Can commits made unsigned be signed afterwards? | Yes. `git rebase --force-rebase -S BASE` signed three, with the same final tree and new commit ids. It asks once per commit. |
| Can the same key do SSH login? | **Yes.** A test ssh-agent backed by the Secure Enclave key did a real `git push` to a throwaway `sshd`, as `ecdsa` and as `sk-ecdsa`. |
| Can a device tell where an SSH login goes? | **Yes.** Apple's `/usr/bin/ssh` sent `session-bind@openssh.com` first. The server's host key signature over the session id verified, and the login request named the same session and host key. |
| How long does GitHub keep an SSH login waiting? | **Between 90 and 150 seconds.** A connection held for 90 seconds could still log in; one held for 150 was dropped. An SSH approval has about a minute and a half, unlike a commit's. |

Not tested: Face ID, Touch ID and fingerprint prompts, Android Keystore, any
YubiKey, and registering a key on a real GitHub account. Each is a spike
below.

## Question 1: a signer on the device

### Key type

| Platform | Key | Unlock |
| --- | --- | --- |
| iPhone, iPad | Secure Enclave, P-256 | Face ID or Touch ID, `.biometryCurrentSet` |
| Mac | Secure Enclave, P-256, in the signed app's own keychain group | Touch ID |
| Android | Keystore, P-256, StrongBox when present | `BIOMETRIC_STRONG` |

- Apple: the Secure Enclave "[works only with NIST P-256 elliptic curve
  keys][apple-se]". Android's StrongBox lists "[ECDSA, ECDH
  P-256][android-keystore]". So the type is **`ecdsa-sha2-nistp256`** on
  every platform. Ed25519 is not available in this hardware.
- **Not `sk-ecdsa`.** It is for FIDO security keys, and adds a "user
  present" flag and a counter. A Sheprd device could fill them in, but no one
  could check that it told the truth, and GitHub shows the same badge. The
  `sk-` types stay for real security keys (Question 2).
- **A new key, not the pairing key.** `DeviceKey` signs in the background
  after the first unlock, with no prompt. A signing key must ask each time.
- **Biometrics only**, as already decided for the vault. Enrolling another
  face or finger ends the key: the device makes a new one to register, and
  old commits stay Verified.
- **Android batches.** A key that needs a fingerprint *per use* allows one
  signature per prompt, which makes signing ten commits painful. Use a key
  valid for 15 seconds after the prompt, so one approved list is one prompt.
- A simulator or a device without the hardware cannot enrol.

### GitHub

**GitHub shows both types as Verified.** Read from GitHub's public API on
2026-12-10, `verified: true`, `reason: valid`, not signed by GitHub itself:

- `ecdsa-sha2-nistp256`: [Homebrew/brew 4750ba8][gh-brew],
  [neovim 8b1c7c0][gh-neovim].
- `sk-ecdsa-sha2-nistp256@openssh.com`: the latest 200 commits of
  [openssh-portable][gh-openssh].

Also:

- The public key must be added as a **signing** key. [There is no
  limit][gh-ssh-2022] to how many an account has, so one per device is fine.
  The committer's email must be a verified one on the account, as today.
- Verification is [recorded when the commit is pushed][gh-verify] and
  persists "even if signing keys are rotated, revoked". Removing a lost
  phone's key does not spoil history.
- Adding a key by API needs [`write:ssh_signing_key`][gh-api-keys]. Sheprd's
  sign-in has `repo` only, and should keep it that way. The person adds the
  key on github.com, from a link and a copy button **on the device**.

## Question 2: a YubiKey in the person's hand

The existing key is `ssh-ed25519` on the card's OpenPGP applet, offered by
`gpg-agent`.

| Where | Existing OpenPGP key | FIDO2 key (`ed25519-sk`) | PIV key |
| --- | --- | --- | --- |
| **Plugged into the other Mac** | **Yes, the easy case.** Sheprd there asks that Mac's own ssh-agent to sign after showing the request. Same key, nothing to add on GitHub. | Yes, the same way | Yes, the same way |
| **Android**, NFC or USB | Yes: Yubico's SDK has an [OpenPGP module][yk-android] that signs and authenticates | Yes, same SDK | Yes |
| **iPhone, NFC** | Likely, with our own card commands: Yubico's Swift SDK has no OpenPGP session, but [Pass for iOS][passforios] lists the OpenPGP applet and talks to it | Yes: [YubiKit for Swift][yk-swift] 1.5.0 has CTAP2 over NFC | Yes |
| **iPhone, USB-C** | Likely, same commands over the smart card interface | Only with [firmware 5.8][yk-58] or later, which adds FIDO over the smart card interface | Yes |

- **FIDO2 over raw CTAP fits SSH.** OpenSSH's `sk` signature covers
  `SHA256(application) || flags || counter || SHA256(message)`
  ([PROTOCOL.u2f][ossh-u2f]), which is what a CTAP2 assertion for `ssh:`
  signs. It needs a *new* key made for the purpose. Apple's passkey sheet
  cannot replace YubiKit: it signs browser JSON, a separate signature type
  that this plan has not seen GitHub accept.
- **The OpenPGP key on a phone asks for the card's PIN** on the phone, and a
  tap for NFC. Yubico's documents do not say how a card set to require touch
  behaves over NFC, where there is nothing to touch. Test this first, on a
  spare key.
- iOS apps must list each card application they open
  ([Core NFC][apple-nfc]), and one NFC session runs at a time, with the app
  open.

**Recommendation.** Support the YubiKey on the other Mac early, because it
costs little. On phones the device key is as strong against this threat
model (hardware-bound, present person) and needs no second object, so phone
YubiKey support comes last, only if wanted.

## Question 3: routing

### Commit signing, end to end

```mermaid
sequenceDiagram
    autonumber
    participant A as Agent: git commit
    participant H as Helper (gpg.ssh.program)
    participant D as Daemon, this computer
    participant P as Device
    A->>H: commit object, on disk
    H->>D: control socket: object, folder, pane
    D->>D: parse, collect Git objects, pick devices
    D-->>P: live socket if open, and a sealed push
    P->>D: GET request, through the pinned TLS or Noise channel
    P->>P: parse the object, check hashes, list the changes
    P->>P: person reviews, biometric, sign
    P->>D: POST signature
    D->>D: verify against this device's registered key and the object
    D-->>H: signature
    H->>H: verify, write BUFFER.sig
    H-->>A: commit written
```

**The answer proves itself.** The daemon accepts only a signature that
verifies over the object it asked about, with a key that device registered.
Nothing else has to be trusted about who answered.

### Which device is asked

In order *(proposed)*:

1. **The device that sent the turn.** The chat already records it for phones:
   `Origin.phone` is the authenticated device id, set by the daemon
   (`crates/sheprd-chat-protocol/src/origin.rs`). Desktops say only
   `Desktop` and `Remote`, so an id must be added there.
2. **This computer**, when someone is using it: Touch ID here, or the local
   YubiKey.
3. **Everything else, after 20 seconds**, or at once when the first device
   is unreachable.

All devices can open the request from the start; the order only decides who
is alerted. The first valid signature wins and the others clear at once.

Today no push is routed by origin: every paired device gets one
(`server/notifier.rs`). Step 1 is new code.

### Phone

- **App open:** the request arrives on the live socket, as chat questions do.
- **App closed:** a time-sensitive push through the existing relay, sealed to
  the phone's notify key. It carries the request id, the subject and the
  claimed repository. The Live Activity shows "Signature needed".
- **Tapping opens the app** on the request. Signing from the lock screen is
  ruled out: [`authenticationRequired`][apple-authreq] only unlocks the
  phone, the system can [forbid a biometric prompt][apple-noninter] where the
  app has no screen, and the person would approve something they did not see.
- **One tap, then Face ID.** The prompt's text is written by the phone from
  what it checked, such as "Sign 'Fix relay retry', 5 files".

### Sheprd on another computer

Today that Sheprd reaches this one over SSH, and this daemon has no way to
ask it anything. Two ways to add one:

| Way | Verdict |
| --- | --- |
| **A follower over the SSH connection it already has**: `sheprd-remote-control signing follow` streams requests out and takes answers in, like the existing `presence` and `pull-requests` verbs but kept open | **Chosen.** Works for saved SSH hosts and fleet members alike, needs no fleet or wire change, and ends when the connection does. |
| A new purpose on the fleet's daemon-to-daemon tunnel | Later, if requests must arrive while Sheprd is closed there. The app is what shows the sheet, so it gains little. |

The sheet offers Touch ID (a Secure Enclave key of that Mac) or **that Mac's
YubiKey**, through its own ssh-agent. This is not `ssh -A`: the YubiKey's
agent is never exposed here, only answers to requests a person saw. Fleet
SSH lines already say `no-agent-forwarding`, and stay that way.

### Waiting, offline, and no answer

- **A request waits 10 minutes, then the commit is made unsigned** and the
  agent pushes it as usual (Decided). The helper returns an empty signature, so
  the same `git commit` succeeds. Git drops what its signing program prints on
  success, so the chat's instructions tell the agent what an unsigned commit
  means. A Git version where that stops working gets a refusal
  that tells the agent to run the commit again with `--no-gpg-sign`. A test
  covers both.
- **Only silence does this.** Deny fails the commit, and so does a signature
  that does not verify. A tag that nobody approved fails too, as tags name
  releases *(proposed)*.
- **The person is told.** The expired request stays in the device's log as
  "committed unsigned", with the subject. A repository that requires signed
  commits refuses the push; the agent reports that and stops.
- **One wait, not one per commit** *(proposed)*. After a request expires, the
  next commits on this computer go unsigned at once, until a device opens
  Sheprd or answers. Otherwise a ten-commit rebase would take 100 minutes.
- **Pushes should expire with the request**: today iOS sets no expiry and
  Android's is fixed at an hour.
- **Agents give up sooner.** Their shell tools often stop a command after a
  couple of minutes. The chat's instructions must say that a commit may wait
  10 minutes for a person, and to run it in the background or with a longer limit and plain `git commit`, not
  `-a`, so the index stays free.
- **A retry is a new request**, since the commit's time changed. The old one
  is withdrawn when its `git` ends.
- **No device reachable** waits the same 10 minutes, as a phone often comes
  back. With no device enrolled, the helper is not set up at all.
- **Back at this computer:** the sheet here offers the YubiKey, which runs
  the person's own signing command unchanged.

## A key of the agents' own

Added 2026-12-28, for a person who wants agents to sign with nobody there.
Since 2026-12-30 this is the one key, unless the person signs on their phone
(Signing on the phone alone). A phone's own key also signs where there is no
shared key, until it is deleted in the iOS app's Settings > Commit Signing.

Settings > Commit signing makes one Ed25519 SSH key without a passphrase. The person
adds it to GitHub as a **signing** key, which cannot log in or push. With no
passphrase, whoever copies the file has the key, so there is never a file to
copy.

- **Kept** only where the system protects it: in the Keychain on a Mac, and on
  Linux sealed by the TPM together with the system's own key (`systemd-creds
  --user`, systemd 256 or later), which opens on that computer and for that
  user alone, even after a restart with nobody logged in. A Linux computer
  without a TPM uses the desktop keyring that already holds Sheprd's sign-ins
  (Secret Service: GNOME Keyring, KWallet, KeePassXC) if it is unlocked. That
  one stays locked after a restart until the person logs in there with their
  password, and nothing asks them for it, so commits meanwhile go unsigned; so
  does a commit on a Mac whose Keychain is locked. A
  keyring with an empty password protects nothing, which Sheprd cannot tell.
  The app keeps the original, and each computer seals its own copy
  (`sheprd_remote_control::control::commit_key`). `STATE_DIR/signing/agent.json`
  says which key and what protects it.
- **Made** by the person in Settings, or by an agent with `sheprd signing
  create`, which never replaces a key. An agent in a chat where there is none
  is told to offer it when a commit cannot be signed, and to wait for a yes.
  That yes is an instruction, not a lock: a program running as the person can
  run the command too. All it gains is a key GitHub does not know yet, and
  Settings opens on it at once. An MCP client is refused, and from an SSH host the
  command only opens Settings for the person to make the key.
- **Copied** to this computer's agents and every fleet host this computer may
  reach when the key is made, over the host's `Link`. Any member of the fleet
  can add a host, so one that joins later is told the public half alone and
  shows in Settings with Copy here, until the person presses it. So does one
  that comes back after a new key was made, whatever it held before. The host is
  first asked what it can do (`commit-key.status`, which tries it); only one
  that protects the key is sent the private half (`commit-key.offer`). No
  operation gives it back. A host the fleet withholds is never asked, nor is a
  machine outside the fleet.
- **Listed** in Settings, one row per computer, with Remove. A copy is written
  to disk before it is sent, and not sent if that fails, so a computer that
  never answered, cannot be reached,
  or left the fleet still shows as one that may have it.
- **Used** by the same helper, in its own memory, before any device's own key is asked for,
  in Sheprd's chats. On Linux the TPM takes about a second for each commit.
  Where the person's Git settings do not say whether to sign commits, the
  chat's environment turns it on; a repository that says not to still gets
  unsigned commits. Windows hosts do not sign.
- **Asks first, if the person wants.** Settings > Commit signing, here or on a
  phone, has "Sign without me", the default, and "Confirm every commit". The
  key and its copies are the same either way. To confirm, the helper asks the
  chat it runs in (`Command::SignCommit`), which shows a permission request on
  every device that has the chat open and sends the usual push; the first
  answer counts, and auto accepting never gives one, so the push also comes
  while it is on. The computer then signs with its own copy. The request shows
  the subject, the start of the message, the author where it is not the
  committer, and the size of the change; it says so where text is cut, and
  draws a hidden character as `U+FFFD`. The terminal view signs only a
  commit it showed whole. Without an answer in 10 minutes, or
  without a chat to ask, a commit goes unsigned and a tag fails. A chat with
  too many commits waiting, or one started by a Sheprd too old to ask, fails
  the commit and says why, so nothing goes unsigned that the person could have
  been asked about.
  This is Sheprd's rule, not the key's: a program running as the person can
  still use the key directly, or answer the chat itself.
- **The choice travels** (`CommitKeyMode`) with the time it was made, and the
  latest wins; of two at once, the stricter. A time from the future counts
  as now; a phone follows such a choice to ask only once that time came, or it
  would undo what the person picks on it. Whatever runs on a host can edit its record, so a host may only have
  the others ask: one that says to stop asking is told again to ask. Only the
  app here and a phone paired with this computer stop it. A computer that did
  not hear yet that commits wait shows in Settings as signing without asking,
  and one whose Sheprd is too old to ask is left without the key meanwhile.
- **On phones:** `/api/v2/signing/shared` reads the public key and the choice,
  changes the choice, has the computer's open app make the first key, or
  removes the key. A removal names the key, as the phone may send it days
  later, when that computer is back. It leaves the name in that computer's
  record, and its app then removes the key everywhere; a copy removed there by
  itself leaves none, and changes nothing elsewhere. A phone passes on what was
  chosen on it, and what it heard only when that is to ask. It asks a second
  computer to make the key only after the first said it made none. Where
  computers name different keys it shows each with its fingerprint, and the
  person picks theirs: a host can name a key of its own.
- **Where it cannot be kept,** such as a cloud machine with neither, an
  enrolled device is asked as before; without one the commit goes unsigned at
  once, and the chat's instructions have the agent say so and ask whether to
  sign it later. A tag fails instead, as Git has no unsigned signed tag.
- **Removed** while a chat runs, the person's own settings sign again; a
  commit only Sheprd wanted signed is made without a signature.

What it gives up: any process running as the person on a computer that holds
the key, an agent that read something hostile included, can sign as them and
can also copy the key: it asks the same store Sheprd does (`systemd-creds
--user decrypt`, the unlocked keyring, or the Keychain through Sheprd's own
program). Removing the key from that computer does not take such a copy back;
only a new key, and deleting the old one on GitHub, does. Verified then says
no more than that. A device's approval stays the stronger choice. A computer that left
the fleet cannot be told to remove its copy, so the person makes a new key and
deletes the old one on GitHub.

## Signing on the phone alone

Decided 2026-12-31: a third choice in Settings > Commit signing, "Sign on my
phone" (`Approval::Phone`), for a person who wants no computer able to sign
without them. It is the design above, made strict:

- **No computer keeps the shared key.** A computer that hears the choice stops
  using its copy and deletes it, and takes none while the choice stands
  (`commit_key::Store`). The app deletes the original as well, so going back
  means a new shared key to add to GitHub.
- **Silence stops the commit.** After 10 minutes, a denial, or with no phone
  that signs paired with that computer, `git commit` fails, the changes stay
  staged, and the agent is told to stop and ask. Nothing goes unsigned, nor to
  the person's own signing program. The next commit asks again, however long
  the phone was away. The request says so (`required`), and the phone's sheet
  shows when it fails.
- **Set up on the phone**, as only it can make its key: make the key, add it to
  GitHub beside the current one, then switch, which is what removes the shared
  key. Nothing changes before that last step. On a computer the choice can be
  made once a phone that signs is paired with it, by a second click.
- **Each iPhone or iPad has its own key,** and signs for the computers it is
  paired with. Settings lists a computer that no such phone is paired with, as
  commits there fail.
- **Only the person starts it**, on a phone or in the app here: a host that
  says so changes itself alone, as it would otherwise delete the key from all
  the others. None can end it: one that says otherwise is told again. A phone
  shows that another device chose it, and passes nothing on.
- **A computer that has not heard yet** keeps its copy until it is back in
  reach, and shows as able to sign without the person. One whose Sheprd is too
  old to ask a phone loses the key too, and its commits go unsigned.
- **What it does not stop:** a program running as the person can still commit
  with signing turned off, as under What "Verified" means.

## Question 4: one mechanism, or several

| Need | Mechanism |
| --- | --- |
| Commits, tags, merges, rebases | The helper. Same request for all; a rebase asks for its whole list where Sheprd starts it, and commit by commit otherwise. |
| `git push` by an agent | **HTTPS with `gh`, as today.** It needs no approval and is unaffected by signed commits. |
| `git push` and `ssh host` over SSH | A Sheprd ssh-agent socket, with the same request path and a **separate** key (phase 4). |
| Commits on an SSH or cloud host | The same helper, with that host's own `sheprd-remote-control`. Phones already pair with each host directly, so requests and pushes come from it. |
| A host with only `sheprd-relay-agent` | Not supported. It has no phone API; install the daemon there. |
| A signed push (`git push --signed`) | Refused. GitHub does not use it, and the device should sign only commits and tags. |

### SSH login, and why it is weaker

The device can check the `session-bind@openssh.com` message
([PROTOCOL.agent][ossh-agent]): it holds the server's host key and that
key's signature over this session. The device compares the key with the ones
it fetched from GitHub itself, or saw before, and shows "SSH login to
github.com as git". A signature works for that one session only.

It cannot see the command, repository or branch, and once approved the
connection can push anywhere the account can. So:

- a separate key, so approving commits never grants login;
- a refusal when the client sends no binding, or the binding does not match;
- no approval windows;
- an approval worded as access, not as a push;
- every device alerted at once and a 90-second limit, since GitHub drops a
  login that waits longer (What was tested).

## Question 5: what exists

| Project | Fits? | Take from it |
| --- | --- | --- |
| **[Secretive][secretive]** | No: one Mac, its own Secure Enclave and Touch ID, no remote device. | Proof that P-256 enclave keys work with Git tools; a notice on each use. |
| **[Krypton `kr`][kr]** | Closest in spirit: the key lived on the phone and signed commits and tags. Archived on 2023-11-07. | The idea. Its end is a reason not to depend on someone else's service. |
| **[Akamai `akr`][akr]** | No: needs the Akamai MFA app, describes itself as early preview, documents SSH login and not Git signing. | Phone keys as FIDO keys for SSH. |
| **[1Password][op-agent]** | No: approval happens on the computer running it. By default an approval lasts until 1Password locks, for a whole app. | What to avoid: an approval per app means every agent in that app. |
| **[gitsign][gitsign]** | No: GitHub does not show its signatures as Verified, since Sigstore's root is not trusted there. It signs in with a browser and logs each commit publicly. | Nothing here. |
| **GitHub signs it** ([`createCommitOnBranch`][gh-commit-api]) | No: "automatically GPG signed" and Verified, with **no person involved**. It also bypasses local commits and hooks. | A warning (What "Verified" means). |
| **macOS's own enclave SSH keys** (`sc_auth create-ctk-identity`, [notes][ctk]) | Not for remote use. | A possible local signer with no Sheprd running. |
| **SSH certificates from a phone to a short-lived key here** | No: while it lasts, every process here can use that key without asking. | |

Other designs weighed and rejected:

- **Forwarding the other Mac's ssh-agent (`ssh -A`).** Any process here could
  use it, and the touch prompt says nothing about what is being signed.
- **An ssh-agent for commits too**, for one mechanism. The device would see
  only a hash, and would have to believe this computer about everything.
- **Copying one key to all devices.** It could be exported, and losing one
  device would mean replacing it everywhere.
- **Approving here what a key here signs.** An agent running as the same user
  could use that key itself. (A key that signs without approval, and says so,
  is offered separately: A key of the agents' own.)
- **A Sheprd service that signs.** The vault's rule holds: no server has
  keys.

## Security

### What the device shows, and how it knows

The daemon runs as the same user as the agents, so everything it says could
be an agent's invention. The device **never signs a hash or blob it was
given**: it parses the object, builds the bytes to sign itself, and refuses
anything that is not a well-formed commit or tag.

| Shown | How the device knows | If it cannot check |
| --- | --- | --- |
| Subject, message, author, committer, date | It is the signed text | Refuses |
| Changed files | Recomputed: the parent commit hashes to the parent id, its tree and the new tree hash to theirs, and so on down | "Files not checked", with no list |
| A file's changes | The contents hash to the ids in those trees; fetched when opened | Not shown |
| Committer is the person | Compared with the emails on the device | A warning |
| Repository | **A claim.** With the phone's own GitHub sign-in it can ask GitHub whether the parent commit is there, which proves the repository or a fork of it | "According to studio" |
| Branch, folder, chat, agent | **Claims.** Never provable: Git does not sign them | "According to studio" |

Claims look different from checked facts on every screen. Control and
direction-changing characters are made visible. A merge lists its parents
and is compared with the first. SHA-1 limits these checks exactly as far as
it limits Git's own signatures.

### Threats

| Adversary | Can | Cannot |
| --- | --- | --- |
| **An agent or any process here** | Ask as often as it likes, under any chat's name. Show a harmless subject over a harmful change, which the file list and contents expose only if someone looks. Delete or hold back requests. | Get a signature without a person approving on a device, or have approved bytes differ from signed ones. |
| **This computer, taken over** | The same | Read a key. Use an old approval for another commit. |
| **A relay** | Delay or drop. See times and padded sizes. | Read, forge or replay: requests travel inside the existing Noise and ML-KEM tunnel (`docs/relay-plan.md`). Pushes are sealed to the phone. |
| **Another fleet member** | With SSH here, what an agent can | Answer for a device: its key is not registered. |
| **A thief with a locked device** | See a notification, if previews are on | Sign: there is no passcode fallback. |
| **An agent that swaps the key to register** | Show its own key on this computer | Get it onto GitHub: the key and its fingerprint are copied from the **device**, never from here. |

**Replay.** A commit signature is good for exactly one object, so replaying
it recreates the same commit. Requests have a random id, an expiry, and are
answered once. SSH signatures are tied to one session.

**Wearing the person down.** One request shows at a time. At most eight
wait, with a limit per hour. Deny offers "Stop asking for an hour".

### What "Verified" means

It means that a registered key signed it, not that this flow did. An agent
holding a `gh` token can still push unsigned commits, or have GitHub itself
sign commits through its API. "Require signed commits" accepts those. A
repository that wants proof of a person needs a check against the list of
device keys (Git's `allowedSignersFile`), which Sheprd can export. This
feature makes honest signing easy. It does not contain a hostile agent.

### No approval windows

Left out (Decided): each commit is approved on its own. "This chat, 10
minutes" could not be kept as written. Every process here runs as the same
user and can claim to be that chat, so a window would in truth be "anything
on this computer". If it returns, the only form a device can check is
"follow-ups to this commit": each new commit's parent is the last one signed.

### Unsigned commits after a wait

An agent can get an unsigned commit by waiting, or by asking for one with
`--no-gpg-sign`, as it can today. That gives it no signature, and the commit
is plainly not Verified. The cost is that a missing badge does not say
whether the person was away or the agent never asked; the device's log does.

### Losing a device

1. Remove it in Settings > Fleet, or unpair it. The daemon stops asking it
   and forgets its key. With no device left, commits and tags already waiting
   are signed as the person's own Git settings say.
2. Remove its signing key on GitHub, from the link shown then. **This is the
   step that matters**, and Sheprd cannot do it silently.
3. Commits already pushed stay Verified. A thief could sign only with the
   owner's face or finger.

### Audit

- **The device's log is the record to trust**: time, computer, claims,
  checked facts, the resulting commit id (which it can compute), and denials
  and expiries. 1,000 entries.
- The computer keeps a similar `STATE_DIR/signing/audit.jsonl` for
  convenience. An agent could edit it.

## Building it

No new crate, and no new pairing, encryption or push service.

| Piece | Where |
| --- | --- |
| Wire types, limits and the object parser, with test vectors shared with Swift and Kotlin | `sheprd-remote-control` `control::signing`, without `server` |
| Pending requests, object collection, routing, verification, audit | `sheprd-remote-control` `signing`, beside `vault` |
| Phone routes: `GET /api/v2/signing/requests`, `GET .../{id}/objects`, `POST .../{id}` (sign or deny), `PUT /api/v2/signing/key` | `web/signing.rs` |
| The helper, run as `gpg.ssh.program`. It passes everything except `-Y sign -n git` to the real `ssh-keygen`. | a verb of `sheprd-remote-control`, behind a small launcher, as Git takes a program and no arguments |
| The environment for agents: `GIT_CONFIG_COUNT` entries added to any already set | `sheprd-acp` at spawn |
| Device key, checks and sheet | `SheprdRemoteCore` and the iOS app; Android `core-model` and app; `sheprd-gpui` |
| `sheprd signing status\|log\|test`, with docs and help | the CLI contract |

Limits *(proposed)*: 1 MiB for a commit object, 2 MiB of trees per request
and 1 MiB per opened file. Past those the device says "Files not checked".

**The person's own configuration is never edited.** In Sheprd's chats the
environment selects the helper. The fallback reads their normal signing
settings without those variables and runs them as they are: `ssh`, `openpgp`
and `x509` each with the program Git would pick. Using it in
every terminal means two lines in their Git config, which they add
themselves.

## Phases

### 0. Spikes, about a week

- iPhone: a `.biometryCurrentSet` Secure Enclave key signs a list under one
  prompt; its key on a test GitHub account shows Verified.
- Android: the same with a 15-second key, with and without StrongBox.
- How long each agent's shell tool waits for a commit.
- A spare YubiKey's OpenPGP and FIDO2 keys over NFC, touch required.

### 1. The iPhone signs agents' commits and tags

The smallest useful version. One computer, its Sheprd chats, commits and
tags, one approval each. The helper, the request path, a push, the checked
sheet, deny, expiry, both logs, and setup with a test signature. Pushes stay
on HTTPS. After 10 minutes of silence the commit is made unsigned. The
phone and remote chat instructions (`crates/sheprd-acp/prompts/phone.md`,
`remote.md`) say never to turn signing off and to stop instead; where a
device is enrolled, a note after them says what to do now. Hosts with
their own daemon and a directly paired phone work the same way.

Built: all of that for the iPhone and iPad but the list below.

- The setup test signature, and `sheprd signing status|log|test`.
- `GET .../{id}/objects`: the sheet lists the changed files, and cannot open
  one.
- Routing to the device that sent the turn: every enrolled device is asked
  at once, and the first answer counts.
- "Stop asking for an hour" and the hourly limit. At most 8 requests wait.
- Withdrawing a push already delivered once the request ends.
- A test of a linked host, and all of phase 0.

Tests: objects that are malformed, oversized, not a commit, or a push
certificate; a tree that does not match; a signature by another key, over
another object, late, or twice; silence, deny, and a late answer after the
unsigned commit; a killed `git`; a relay that sees no
plaintext; nothing in logs beyond ids.

### 2. Android

The same on Android, and one approval for the list in a rebase Sheprd starts.

### 3. Sheprd on another computer, and this one

`signing follow`, the desktop sheet, Touch ID keys, and the local agent's
YubiKey on either Mac. Routing by who sent the turn, now for all devices.

### 4. SSH login, if wanted

Agents' pushes need no approval (Decided), so nothing waits on this.

The ssh-agent socket, separate keys, checked host names. Needed for
`ssh host` and for repositories that only take SSH.

### 5. If wanted

A YubiKey held to the phone. A device-key check for continuous integration.
Every terminal on the computer, not only Sheprd's chats. Signing unsigned
commits afterwards: since they are already pushed, that means rewriting and
force-pushing the branch.

## Decided

The owner's answers, 2026-12-10:

1. **One new signing key per device** on GitHub: yes.
2. **When nobody answers:** wait 10 minutes, then commit unsigned and push
   anyway. With "Sign on my phone", stop the commit instead (2026-12-31).
3. **Where it applies:** Sheprd's chats only, for now.
4. **Agents' pushes need no approval.** They stay on HTTPS.
5. **No approval windows.**
6. **The approval screen is mockup A**: a short sheet over the chat, like the
   permission sheet (`ios/Mockups/Sources/Signing.swift`, `SigningPeek`).

## Sources

Read on 2026-12-10.

[apple-se]: https://developer.apple.com/documentation/security/protecting-keys-with-the-secure-enclave
[apple-authreq]: https://developer.apple.com/documentation/usernotifications/unnotificationactionoptions/authenticationrequired
[apple-noninter]: https://developer.apple.com/documentation/localauthentication/laerror-swift.struct/code/notinteractive
[apple-nfc]: https://developer.apple.com/documentation/corenfc/nfciso7816tag
[android-keystore]: https://developer.android.com/privacy-and-security/keystore
[gh-brew]: https://github.com/Homebrew/brew/commit/4750ba8dd6c4457370fa6ef73fd678be54f4af6b
[gh-neovim]: https://api.github.com/repos/neovim/neovim/commits/8b1c7c02e5fd02e0274f768f98c2b17ab5683680
[gh-openssh]: https://github.com/openssh/openssh-portable/commit/55602ea279871fe1c0badb5827b7e3fc15b12522
[gh-ssh-2022]: https://github.blog/changelog/2022-08-23-ssh-commit-verification-now-supported/
[gh-verify]: https://docs.github.com/en/authentication/managing-commit-signature-verification/about-commit-signature-verification
[gh-api-keys]: https://docs.github.com/en/rest/users/ssh-signing-keys
[gh-commit-api]: https://github.blog/changelog/2021-09-13-a-simpler-api-for-authoring-commits/
[ossh-u2f]: https://raw.githubusercontent.com/openssh/openssh-portable/master/PROTOCOL.u2f
[ossh-agent]: https://raw.githubusercontent.com/openssh/openssh-portable/master/PROTOCOL.agent
[yk-swift]: https://github.com/Yubico/yubikit-swift
[yk-android]: https://github.com/Yubico/yubikit-android/tree/main/openpgp
[yk-58]: https://docs.yubico.com/hardware/yubikey/yk-tech-manual/yk5-firmware-5.8.html
[passforios]: https://github.com/mssun/passforios
[secretive]: https://github.com/maxgoedjen/secretive
[kr]: https://github.com/kryptco/kr
[akr]: https://github.com/akamai/akr
[op-agent]: https://www.1password.dev/ssh/agent/authorization.md
[gitsign]: https://github.com/sigstore/gitsign
[ctk]: https://gist.github.com/arianvp/5f59f1783e3eaf1a2d4cd8e952bb4acf

- Apple: [Secure Enclave][apple-se], [notification actions][apple-authreq],
  [non-interactive authentication][apple-noninter], [Core NFC][apple-nfc].
  Android: [Keystore][android-keystore].
- GitHub: [signature verification][gh-verify], [SSH signing][gh-ssh-2022],
  [signing key API][gh-api-keys], [commit API][gh-commit-api].
- OpenSSH: [security key signatures][ossh-u2f], [agent protocol][ossh-agent].
- Yubico: [Swift SDK][yk-swift], [Android OpenPGP][yk-android],
  [firmware 5.8][yk-58].
