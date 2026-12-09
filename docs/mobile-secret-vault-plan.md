# Plan: a secret vault on the phone

The Sheprd phone apps keep the person's secrets (API keys, tokens, deploy
keys) encrypted on the phone, behind Face ID or a fingerprint. Two uses
come from this. A cloud machine deployed from the phone gets the secrets
the person ticked as soon as it pairs, so it is ready without their
computer. An agent that asks for a secret gets it in one tap, written into
its worktree, and the value never enters a chat, a transcript, or the
model's context. Read `AGENTS.md` first; its rules apply throughout.

**Design only; nothing here is built.** Decisions marked *(proposed)*
need the owner's confirmation before phase 1 starts.

## Where things stand

| Piece | Today | What the vault needs from it |
| --- | --- | --- |
| Desktop secret prompt (`:::secret` block in a chat, `sheprd modal secret`; `crates/sheprd-control-protocol/src/protocol/modal.rs`, `crates/sheprd-gpui/src/agent_interactions/`) | The desktop card takes the value from the desktop clipboard and writes it with `agent_interactions/vault.rs`: an upsert of `KEY=value` into a `0600` env file confined to the workspace root (no `..`, no symlinks, exclusive temp file, fsync, rename), or `keychain:NAME` through `sheprd-credentials`. The agent gets back a receipt naming the key, byte count, and path, never the value. | The writer, moved below the GUI so the daemon can run it (Crates). |
| Phone secret cards (`ios/SheprdRemote/Views/AgentInteractionCard.swift`, Android `ChatEffects.kt`) | iOS shows the key and destination with "handled on your Mac"; Android shows the title only. Neither can answer. The only reply path is `Command::Prompt`, which is chat text and so unsafe for a value. | A new, value-carrying route that never touches the transcript. |
| Writes on other hosts | `vault.rs` writes on the GUI's own disk. A workspace on another host is not handled. | The daemon on the worktree's own host writes. |
| Phone deploy (`ServerDeployModel.swift`, `ServerCloudInit.swift`; Android `ServerDeployController.kt`, `core-model/.../deploy/ServerCloudInit.kt`) | `user_data` carries the phone's public enrollment (`enrollment.json`: device, dial, and tunnel public keys) and a random bootstrap bearer for `/bootstrap/info`. The VM starts `sheprd-remote-control` with the phone already in `devices.json`; the phone polls `/bootstrap/info`, then adds the computer. Steps: creating droplet, waiting for IP, booting and installing, waiting for server, connecting. | One more step, delivering secrets, after connecting. `user_data` stays secret-free. |
| Phone storage | iOS: `Keychain.swift`, every item `AfterFirstUnlockThisDeviceOnly`, never synchronizable; Secure Enclave keys; `LAContext` already used for the fleet key and `OwnerCheck`. Android: AES-GCM under Keystore keys (`NotifyKeyStore`, `DigitalOceanTokenStore`), no user-auth-bound key yet; `BiometricGuard` for the app lock. | A user-auth-bound vault key on each platform. |
| Phone ↔ computer | HTTPS API of `sheprd-remote-control` (`web.rs`), reached directly with the daemon's CA or through a relay inside the `sheprd-tunnel` Noise IKpsk2 + ML-KEM-768 tunnel. Each request is bound to a paired device by a challenge-signed session. `PUT /api/relay/shared` already lets a phone hand a credential (a relay listen token) to its computers. | New `/api/v2/vault/*` routes on the same channel. |
| Phone ↔ phone | Nothing syncs but fleet operations, which phones post to any member daemon (`/api/v2/fleet/sync`). | Only an explicit, sealed transfer (Syncing between phones). |

## Decisions

| Question | Decision |
| --- | --- |
| Where secrets live | On the phone only, as the source of truth. Computers hold the copies they were sent, and the vault's job ends at delivery. There is no Sheprd server, account, or cloud copy. |
| Encryption at rest | One random 256-bit vault key per phone. The values are sealed with AES-256-GCM, each with its own nonce and its record's id and name as associated data. iOS: the vault key is a Keychain item, `WhenPasscodeSetThisDeviceOnly`, app-only (`group: nil`, so extensions and widgets cannot read it), with `SecAccessControl` `.biometryCurrentSet`. Android: an AndroidKeyStore AES key with `setUserAuthenticationRequired(true)`, `BIOMETRIC_STRONG`, `setInvalidatedByBiometricEnrollment(true)`, StrongBox when present, used through `BiometricPrompt` with a `CryptoObject`. *(proposed; see Lost phone and the first open question)* |
| Unlock | One biometric prompt per user action, never per secret: answering a request, a deploy's secret step, or "update everywhere" reads every value it needs under one `LAContext` (iOS) or one authorized cipher (Android). Viewing a value in the app needs its own prompt and auto-hides after 30 seconds. |
| Metadata | Names, labels, scopes, and the delivery record are kept apart from the values, encrypted under an ordinary device-bound key with no biometric gate, so the vault lists, matches requests, and shows where things went without a prompt. No value is ever in metadata. |
| Sync between phones | None automatic. A person with two phones moves secrets with an explicit, end-to-end sealed transfer approved on both (phase 4). No iCloud Keychain: synchronizable items cannot carry a biometric access control or `ThisDeviceOnly`, it does not reach Android, and it puts the vault behind Apple ID recovery. |
| Delivery channel | Only the paired channel to a computer's `sheprd-remote-control`, after its session check, inside TLS to the daemon's own CA or the Noise tunnel. Never cloud-init `user_data`, push, Live Activities, the clipboard, or a chat message. |
| Who writes on the target | The daemon on the host that holds the worktree, with the same confined writer the desktop uses. The desktop app is not involved, so a headless VM works. |
| Destinations | `env-file:REL` (upsert `KEY=value` in a `0600` dotenv file in the worktree), `file:REL` (the whole value as a `0600` file in the worktree, such as a key), `keychain:NAME` (the host's `sheprd-credentials` store), and `env` (computer scope: the daemon's own `0600` vault file, given to agents it starts; see Environment variables). Nothing outside the worktree or Sheprd's state directory. |
| Git | A worktree write is refused when `git check-ignore` says the target is not ignored, unless the person ticks "write anyway" on the phone. A secret should never be one `git add .` away from a commit. |
| Agent requests | The existing `:::secret` block and `sheprd modal secret` are the only ways to ask. The phone answers them from the vault in one tap and one biometric prompt. An agent cannot list, search, or read the vault, and learns nothing about entries it did not get. |
| Matching | A request offers the vault entry whose name equals the requested key and whose scope covers the asking computer and repository. Others are reachable through "Choose another…", which shows the mismatch. Nothing is ever answered without the person. |
| Audit | Both ends keep a value-free log: the phone of what it sent where, each computer of what it received from which phone. |
| Crates | No new crate. The writer moves from `sheprd-gpui` into `sheprd-credentials`; wire types and the handler go in `sheprd-remote-control` (Crates). |

## Threat model

The vault protects values. Names, destinations, and the fact that a
secret was asked for are not secret: they show in chat (the `:::secret`
block stays in the transcript), in receipts, and in pushes.

| Adversary | Can | Cannot |
| --- | --- | --- |
| A relay (Sheprd's or anyone's) | See that a phone and a computer talk, when, and padded record sizes. Drop or delay a delivery. | Read, change, or replay a delivery, or pose as either side (`docs/relay-plan.md`, End-to-end encryption). A value under 64 KiB looks like any other request. |
| A network attacker on the direct path | The same, against TLS pinned to the daemon's CA. | The same. |
| DigitalOcean, or anyone holding the account's API token | Read `user_data`; snapshot the droplet's disk; read its memory. The hypervisor is out of reach of any design. | Learn a secret from `user_data` or the metadata service, because none is ever there. Secrets reach the VM only through the tunnel whose keys were made on the phone and on the VM. |
| A compromised agent | Read every secret written into its worktree and send it anywhere. Ask for more, with a convincing `reason`. | Answer its own request, enumerate the vault, or get an entry outside the asking scope without the person choosing it on the phone, with the computer's name, worktree, key, and destination shown from the daemon's parse, not the agent's text. |
| A compromised computer or daemon | Everything sent to it. Raise fake requests in any chat on it. | Get secrets whose scope excludes it: the phone does not offer them and the daemon never sees them. Reach another computer's copies. |
| A thief with the phone, locked | Nothing: values need the biometric. | |
| A thief who knows the passcode | Open the app. | Open the vault: `.biometryCurrentSet` and `BIOMETRIC_STRONG` have no passcode fallback, and enrolling their own face or finger invalidates the key, which deletes the vault. This is the stolen-phone pattern iOS Stolen Device Protection targets. |
| Backups | | A backup holds sealed values whose key is `ThisDeviceOnly` and never leaves the Secure Enclave or Keystore, so they cannot be read; a restore to a new phone starts with an empty vault. |

What the design cannot do, said plainly in the app:

- A secret given to an agent is that agent's. Revoking it removes the
  copy Sheprd wrote; it cannot reach copies the agent made. **Rotation at
  the provider is the only real revocation**, and the app's rotation flow
  exists to make that quick.
- A VM's provider can read its disk and memory. Keep long-lived,
  high-value secrets off cloud machines, or give them short-lived,
  narrowly scoped tokens.

### Lost phone

1. Remove it from another device: Settings > Fleet (reason "lost") or
   unpair it on each computer. Its sessions end and its tunnel keys are
   forgotten, so it can deliver nothing more.
2. Its vault is unreadable without its owner's biometric, and it holds
   copies of secrets that exist at their providers.
3. Computers keep the copies it sent; agents keep working. Each computer's
   audit log answers "what did that phone give us"
   (`sheprd secret log --from PHONE`), which is the rotation list. Sheprd
   marks those entries "from a removed phone, rotate".
4. A new phone starts empty; the person re-enters or rotates (or receives a
   transfer from a second phone).

### Related finding

`ServerCloudInit` puts the deploy's bootstrap bearer in `user_data` in
plain text. It guards `/bootstrap/info`, whose answer includes the
relay's `listen_token`, for the 30 minutes before the bootstrap directory
is shredded. Anyone who can read `user_data` in that window can read the
token. It does not let them pose as the VM to the phone, and DigitalOcean
can read the VM anyway, but it should not grow. The vault must never add
to `user_data`, and a test in `ServerDeployTests` and `ServerDeployTest`
asserts the cloud-init output names no vault entry.

## Data model

One record per secret, on the phone:

| Field | Notes |
| --- | --- |
| `id` | Random, stable across renames. |
| `name` | The environment key: `[A-Za-z_][A-Za-z0-9_]*`, at most 128 bytes, the rule `validate_key` enforces today. Unique in the vault. |
| `label`, `note` | Free text for the person. Never sent. |
| `value` | Sealed; at most 64 KiB (`sheprd_credentials::LIMIT`). Text, or a file such as an SSH key. |
| `scope` | Who may be offered it (Scoping). |
| `default_destination` | Used when a deploy or a send names none. `env` for computer scope, `env-file:.env.local` for worktrees. |
| `created`, `updated` | Updated drives the rotation prompt. |
| `deliveries` | The phone's record of where it went (Audit). |

## Scoping

A scope is a list of allowances; an empty list means "ask me every time,
anywhere":

- **Any computer** of this phone.
- **A computer**, by its device id, so a renamed computer keeps it.
- **A repository**, by its normalized remote URL (the key the
  orchestrator already uses), on any computer allowed above. A secret for
  `org/app` is not offered to a chat in `org/infra`.
- **A worktree** is never a stored scope: worktrees are short-lived. It is
  where a delivery goes, and the delivery record keeps it.

Scope limits what the phone **offers and sends**. Computers do not hold the
scope; they hold what they were sent.

## Delivery

### Wire

New routes on the existing phone API in `sheprd-remote-control`
(`web.rs`), behind the same `Device` session extractor, `Origin` check,
and body bounds as every other write. Bodies are JSON; values are strings
the handler wraps in `SecretString` at once and never logs or echoes.

| Route | Body and answer |
| --- | --- |
| `POST /api/v2/vault/deliver` | Up to 16 items: `{ name, value, target, dest, request? }`, where `target` is `computer` or `{ workspace }` and `request` names the pending request it answers. The whole body is at most 1 MiB. Answers one receipt per item (`written`, `refused` with a reason such as `not_ignored`, `outside_root`, `unknown_request`), never a value. |
| `POST /api/v2/vault/remove` | `{ name, target, dest }` items: delete what an earlier delivery wrote (remove the key's line from an env file, delete a `file:`, a `keychain:` entry, or a computer-scope entry). Idempotent. |
| `GET /api/v2/vault/held` | What this computer holds from **this** phone: names, targets, destinations, and times. Lets the phone repair its delivery record. |
| `GET /api/v2/vault/requests` | Pending secret requests on this computer, as the daemon parsed them: pane, workspace, worktree path, repository, key, destination, title, and reason. Also pushed in the existing live stream. |

Requests come from two places, which the daemon unifies:

- `:::secret` blocks in chats the daemon already reads (it already finds
  them for push urgency in `src/push/directives.rs`).
- `sheprd modal secret`, which the app forwards to its local daemon, and
  `sheprd-remote-control secret request` on hosts with no app.

A `request` reference must match a pending request on that pane whose key
and destination equal the delivery's; otherwise `unknown_request`. A
request is answered once, from whichever surface answers first (desktop
card or any phone), and then cleared everywhere.

### After writing

The daemon writes the same receipt the desktop does into the asking pane
("Injected KEY (N bytes) into .env.local, mode 0600, redacted from
chat"), so the agent knows to continue. The receipt names the key, size,
and path, never the value, and never which phone answered.

### Environment variables

An `env` (computer-scope) delivery is kept in the daemon's
`STATE_DIR/vault/env` (`0600`, owner only) and given to agents the
daemon or `sheprd-acp` starts afterwards, at the moment of spawn, by the
starter adding it to the child process environment.

It is **not** passed in herdr-core's spawn `env`
(`sheprd-core-client` `wire::Run`): spawn records are kept for chat
recovery (`chat_recovery.rs`), which would copy the value into herdr-core's
state. Terminals already running do not change; the phone says
"applies to agents started from now on". Shells can load it with
`sheprd-remote-control secret env` (prints `export` lines to a terminal
only, refusing a pipe unless `--yes`), for people who want it there.

Worktree-scoped environment variables are always `env-file:`: tools load
dotenv files, and the file goes away with the worktree.

### On a new VM

1. Deploy sheet, Options: a **Secrets** row lists vault entries whose
   scope allows "any computer" (a new VM has no device id yet), each with
   its destination (`env` by default). None is ticked by default; the
   last deploy's choices are remembered.
2. Deploy runs as today. Nothing about secrets goes into `user_data`.
3. After **connecting**, a new step **delivering secrets** asks for the
   biometric once, then calls `/api/v2/vault/deliver` through the tunnel
   to the identity the phone pinned, and shows each secret's receipt as it
   comes back. A refusal does not fail the deploy; it is shown with a
   retry.
4. The delivery record gains the VM's device id, so later sends and
   rotation reach it.

If the app is backgrounded before step 3, the step resumes the next time
the app opens, with the same progress row. Delivery is never attempted
from a background task: it needs the biometric.

### Answering an agent

The phone's `:::secret` card shows the computer's name, the worktree, the
key, and the destination **from `/api/v2/vault/requests`**, with the
agent's reason below as quoted, untrusted text. With a matching entry it
shows **Fill from vault (NAME)**; the tap opens the biometric prompt,
then sends. Without one: **Choose from vault…** and **Enter once**
(typed in a secure field, sent, not saved unless "Save to vault" is on).
Feedback follows the UI rules: the button reacts at once, the biometric
sheet is the next step, and the card turns to "Written to .env.local" or
the refusal from the receipt.

Android gets the card it lacks today; iOS loses "handled on your Mac".

## Revocation and rotation

- **Remove from a place**: the delivery record lists each place; removing
  one calls `/api/v2/vault/remove` there.
- **Remove everywhere**: every place in the record, one biometric, with
  per-computer progress. Offline computers are queued and retried when
  they next connect, shown as pending.
- **Rotate**: editing a value offers "Update in N places", the same batch
  with `deliver`. The app links to the provider's key page when the entry
  has one (`note` may hold a URL). The old value is not kept.
- **Deleting a vault entry** asks whether to remove its copies too.
- **Leases** *(proposed, phase 3)*: a delivery may carry "remove after 1
  hour / 1 day / when the chat ends"; the daemon enforces it with no
  phone, and lists the lease in `held`.
- A computer removed from the fleet or unpaired loses nothing by itself;
  its copies are listed for rotation on the phone.

## Audit trail

| Where | What | Bound |
| --- | --- | --- |
| Phone | Per entry: target computer, worktree, destination, request (pane, agent), time, result. Shown on the entry's page and in Settings > Vault > History. | 1,000 events, oldest dropped. |
| Each computer | `STATE_DIR/vault/audit.jsonl` (`0600`): name, from which phone (device id and name), target, destination, request, time, result, and removals. | 1 MiB, rotated once. |

Neither holds a value or a hash of one. A hash of a short token is a
dictionary target.

## Crates

| Change | Crate |
| --- | --- |
| The confined writer (`resolve_safe_path`, env-file upsert and removal, `file:` writes, `SecretValue`), moved out of `agent_interactions/vault.rs`, plus `check-ignore` | `sheprd-credentials`, which already owns the store policy and private files. No GPUI, no runtime. The desktop card calls it unchanged in behavior. |
| Wire types for the vault routes and the control requests (`VaultDeliver`, `VaultRemove`, `VaultHeld`, `VaultRequests`, receipts), available without `server` so the app and the phones' test vectors share them | `sheprd-remote-control` `control::vault` |
| Route handlers, the pending-request index, `STATE_DIR/vault/`, the audit log, leases | `sheprd-remote-control` with `server` |
| Giving computer-scope `env` to agents at spawn | `sheprd-acp` for chats, the daemon's create path (`hub/core/create.rs`) for terminals, reading the file through `sheprd-credentials` |
| `sheprd secret …` commands and the desktop's forwarding of `modal secret` | `sheprd-control-protocol` (`protocol`), `sheprd-gpui` (`control/server`, `control/client`) |
| Vault UI, storage, deploy step, request card | `ios/SheprdRemote` with model and parsing in `SheprdRemoteCore`; Android `app` with model in `core-model` |

Swift and Kotlin copies of the wire types are checked against JSON
vectors written by the Rust tests, as the tunnel and relay already are.

## Command line

Per the contract in `docs/engineering-guide.md` (Command Line): every
command takes `--json` and `--window`, follows `docs/cli.md`'s exit
codes, and **no command ever prints a value**. Adding, changing, and
sending secrets happen on the phone only.

| Command | What it does |
| --- | --- |
| `sheprd secret list [--worktree]` | What this computer holds: name, target, destination, from which phone, when, lease. Exits 4 when none. |
| `sheprd secret log [--from PHONE] [--since TIME]` | The computer's audit log. |
| `sheprd secret remove NAME [--worktree]` | Opens the app's dialog to remove this computer's copy; the person confirms there. |
| `sheprd modal secret …` (existing) | Unchanged syntax; now also offered to phones that may answer it. |
| `sheprd-remote-control secret request --key NAME --dest DEST [--reason TEXT]` | For hosts with no app, such as a VM: raises a request in the caller's pane (`HERDR_PANE_ID`) and waits until it is answered or cancelled. Prints the receipt. |
| `sheprd-remote-control secret list\|log` | The same reads on a headless host. |
| `sheprd-remote-control secret env` | `export` lines for the computer-scope entries, to a terminal only (Environment variables). |

`docs/cli.md`, `--help`, and the managed skill
(`skills/herdr-gpui-browser/SKILL.md`) gain these. The skill and
`crates/sheprd-acp/prompts/*.md` tell agents to ask with `:::secret` or
`modal secret`, never to ask for a value in chat, and that the phone may
answer.

## Phases

### 1. Vault on the phone

- iOS and Android: the vault key, sealed records, the metadata store,
  add / edit / view (biometric, auto-hide) / delete, Settings > Vault,
  screenshots and app-switcher snapshots hidden on vault screens
  (`FLAG_SECURE` on Android).
- Tests: sealing round trips, a wrong record id fails authentication,
  key-name validation shared with Rust vectors, no value in logs or
  metadata.

### 2. Answer requests

- The writer moves to `sheprd-credentials` with its existing tests.
- `control::vault`, `/api/v2/vault/{deliver,remove,held,requests}`,
  pending-request index, audit log, `check-ignore`.
- Phone cards on both platforms; one request answered once.
- `sheprd secret list|log|remove`, `sheprd-remote-control secret request|list|log`.
- Tests: bounds and malformed bodies, `unknown_request`, path escape and
  symlinks on the daemon, a value absent from receipts, logs, audit, and
  transcript, and a request answered on desktop clearing on the phone.

### 3. Deploy and environment

- The deploy sheet's Secrets row and **delivering secrets** step, resumable.
- Computer-scope `env` at spawn in `sheprd-acp` and the daemon, never in
  herdr-core's spawn record; `secret env`.
- Rotation, remove everywhere, offline queue, leases.
- Tests: cloud-init output names no vault entry; a deploy with secrets
  delivers after connecting and records the VM; a chat started after an
  `env` delivery sees the variable and herdr-core's recovery document does
  not.

### 4. Second phone

- Phone B shows a QR holding a fresh X25519 public key and a code. Phone
  A scans it, picks entries, unlocks once, and seals them to that key
  (HPKE, `DHKEM(X25519) + ChaCha20-Poly1305`); a daemon both reach holds
  the opaque blob for at most 10 minutes. B confirms the code and imports.
  Works across iOS and Android.
- Tests: wrong key fails, expired blob refused, the daemon never stores
  it past its expiry.

## Open questions

1. **Biometry only, or passcode fallback?** `.biometryCurrentSet` without
   a fallback stops a thief who has the passcode, but a person whose face
   or fingerprint stops being enrolled loses the vault. Phones without
   biometrics would need device-credential mode. Is that the right
   default, with fallback as a setting?
2. **Encrypted export.** Should there be a passphrase-encrypted export
   file (Argon2id + XChaCha20-Poly1305) for people with one phone, or
   does "re-issue at the provider" stay the recovery story?
3. **Fleet-backed transfer.** Phase 4 uses a QR on the receiving phone.
   Should phones instead publish a vault key in their fleet self-record,
   so an admitted phone can receive without both phones in hand?
4. **Copies from a removed phone.** Keep them and mark for rotation (as
   proposed), or let the person choose "delete what it sent" when they
   remove a phone as compromised?
5. **Computer-scope `env` on desktops.** Is it wanted on the person's own
   computers, or only on cloud machines, where the person has no other way
   to set up a shell profile from the phone?
6. **Memory-only secrets on VMs.** Keep a VM's computer-scope entries on
   tmpfs so disk snapshots never hold them, at the cost of re-delivery
   after each reboot?
7. **Desktop-held vault.** Should Sheprd on a computer be able to hold
   and answer from its own vault (it has the keychain via
   `sheprd-credentials`), or is the phone the single source by design?
