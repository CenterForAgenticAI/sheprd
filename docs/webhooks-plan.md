# Plan: Webhooks through a relay

An outside service, GitHub first, starts an automation on a computer by
calling a public HTTPS address, with no tunnel, port forward, or hosted
inbox. A delivery reaches the computer through a relay that relays it
encrypted, so the relay keeps nothing it could read. The first use is the
one that started this plan: when CI fails on `main`, an agent works out the
cause and proposes the fix within a minute, in a chat that stays open for
the next failure.

Read `AGENTS.md`, `docs/relay-plan.md`, `docs/web-share-plan.md`, and
`docs/automations.md` first; their rules apply throughout. This plan adds
no relay feature: it is a second use of web shares.

```text
https://q3n8v1kd.h4x8a2pf.fra1.sheprd-relay.dev/h/<token>
          │        │        │                     │
          │        │        │                     └─ one hook: 256 random bits
          │        │        └─ relay zone (web shares)
          │        └────────── host label: one per computer and relay
          └─────────────────── hooks label: random, apart from the web UI's
```

## Decisions

| Question | Decision |
| --- | --- |
| Transport | **Web shares, unchanged.** The relay routes by the TLS server name and passes ciphertext; `sheprd-remote-control` ends TLS with its existing `*.HOST.ZONE` certificate. The relay needs no new code and learns no path, header, or body. |
| Why not end TLS on the relay | It would let the relay read, keep, and hold deliveries while the computer is offline, as T3 Connect's relay does. That breaks the rule the relay was built on (`docs/web-share-plan.md`, "Who ends TLS") and makes every relay operator a reader of every repository's events. We accept losing offline holding instead (Offline). |
| Which address | A **hooks label** apart from the web UI's share label, under the same wildcard. Webhooks can be on while the UI is not on the web, and the hooks origin never serves a page, a cookie, or a script. |
| Who receives | `sheprd-remote-control`, which already holds the relay listener and the certificate and runs while the GUI is closed. It only carries requests: it checks transport limits and forwards each request to the automation daemon. |
| Who decides | `sheprd-automate`, which owns the hooks a script declares, their secrets, filters, dedupe, coalescing, and the runs. Policy lives in one place, inside a script's approved plan. |
| Between the two daemons | A local socket that `sheprd-automate` opens, `hooks.sock` in its state directory, mode 0600. One request at a time per connection: the HTTP request in, a status code out. Remote control does not link the automation crates, and the automation daemon does not learn about relays. |
| What a hook starts | A trigger, `sheprd.on_webhook`, in an approved automation script. No hook exists outside a script, so every hook's filters and steps are in a plan a person approved. |
| Signatures | **Required by default.** `verify = "github"` checks `X-Hub-Signature-256`. A generic HMAC form covers other senders. `verify = "none"` is allowed only when written out, and the plan prints it as a warning. |
| Storage | The relay keeps nothing. The computer keeps a bounded delivery log for dedupe and debugging (Storage), never in the daemon's own log. |
| Which relay | The first relay the daemon listens on, as for the web UI share. Public or private follows the existing `relays` setting. |

## Flow

```text
GitHub ──TLS──▶ relay (reads SNI only) ══ relay session ══▶ sheprd-remote-control
                                                              │  ends TLS, checks the hooks label,
                                                              │  method, size, rate limits
                                                              ▼
                                                   hooks.sock (local, 0600)
                                                              ▼
                                                       sheprd-automate
                                      token → hook, signature, max age, filters,
                                      dedupe, coalesce → run of the trigger
```

1. With `[remote] webhooks = true`, remote control turns web shares on
   with its first relay, as the web UI share does, and gets or renews the
   host's wildcard (`web_share::acme`). It creates the hooks label once,
   50 random bits in base32 like the share label (the token, not the
   label, is what keeps a hook private), and keeps it beside the share label
   (`web-share/` state), so hook URLs survive restarts.
2. A sender connects to `HOOKS.HOST.ZONE`. The relay routes by host;
   remote control ends TLS and, where `serves_name` today accepts only the
   UI's label, maps the name to a target: the UI router or the hooks
   router. Any other label under the wildcard is closed after the
   handshake, as now.
3. The hooks router answers only `POST /h/{token}`. Every other method or
   path gets a bare 404. It reads at most 1 MiB in 5 s, takes
   `application/json` and `application/x-www-form-urlencoded`, and sets no
   cookie and no CORS header. It forwards the method, path token, headers
   (bounded: 64 headers, 16 KiB), body, the sender's address as the relay
   reported it (`incoming_web`'s visitor), and the arrival time.
4. `sheprd-automate` answers within 5 s with the status the sender sees,
   then works on the delivery after answering, since GitHub gives up after
   10 s:

   | Status | When |
   | --- | --- |
   | 202 | Accepted: a run starts, or the delivery joined a coalescing window |
   | 200 | Filtered or a duplicate: nothing runs, and the sender should not retry |
   | 401 | Missing or wrong signature |
   | 404 | No hook has this token, or its script is paused, disabled, or awaiting approval |
   | 413 | Body over the limit |
   | 415 | Not `application/json` or `application/x-www-form-urlencoded` (remote control) |
   | 429 | Over the hook's or the host's rate limit |
   | 503 | The automation daemon is not running or did not answer in time |

   404 for a paused hook keeps a stranger from learning whether a token
   ever existed. A script that is only paused shows its deliveries as
   refused in its log, so its owner can see what was missed.
5. A run starts like any other trigger, under the script's caps, budgets,
   and `max_agents`. The handler gets `fire.hook` (Scripts).

## Scripts

```lua
sheprd.caps { agents_per_run = 1, tokens_per_day = 2000000, wall_time = "30m" }

sheprd.on_webhook({
  name = "main-ci",
  verify = "github",
  github = { repo = "org/app", events = { "workflow_run" } },
  filter = {
    { "body.action", "equals", "completed" },
    { "body.workflow_run.conclusion", "equals", "failure" },
    { "body.workflow_run.head_branch", "equals", "main" },
    { "body.workflow_run.event", "equals", "push" },
  },
  coalesce = { key = "body.workflow_run.head_sha", window = "2m" },
  max_age = "1h",
}, function(fire)
  -- reuse = true keeps one chat for every failure while it stays open.
  agent {
    harness = "claude", mode = "chat", cwd = "~/code/app", reuse = true,
    prompt = "CI failed on main at {hook.body.workflow_run.head_sha}: "
      .. "{hook.body.workflow_run.html_url}. Find the cause, say whether it is a flake, "
      .. "and propose a fix. Open a pull request only after I agree.",
  }
end)
```

- **Name:** unique within the host. The URL token belongs to the name, so
  editing a script keeps its URL. Rotating it is a command (Command line).
- **`verify`:** `"github"` (`X-Hub-Signature-256`, `sha256=` and hex,
  constant-time compare); `{ header = "...", prefix = "...", encoding =
  "hex" | "base64" }` for other HMAC-SHA-256 senders; or `"none"`. The
  secret is created by `sheprd-automate`, 256 random bits, and never
  appears in the script, its plan, or its log.
- **`github`:** optional. With it, the trigger also checks
  `X-GitHub-Event` against `events`, can register the webhook on the
  repository for you, and catches up on missed deliveries (GitHub).
  Events from forks (`pull_request` whose head repository differs from the
  base) never fire it, as with `sheprd.on_pr`.
- **`filter`:** a list of `{ path, op, value }`, all of which must match.
  Ops: `equals`, `not_equals`, `in`, `starts_with`, `exists`. Paths are
  `body.…`, `headers.…` (lowercase), and `query.…`. At most 16 filters.
  They print in the plan, so they are approved with it.
- **Dedupe:** by `X-GitHub-Delivery` for `verify = "github"`, else by a
  `dedupe = "{headers.…}"` template. A key is kept 7 days.
- **`coalesce`:** one run for every delivery with the same key within the
  window (10 s to 1 h), with the newest payload. Without it, a delivery
  while the script's run is going waits for that run to end (at most 16
  waiting, then 429), rather than being skipped as a schedule firing is.
- **`max_age`:** deliveries that arrive later than this after the event,
  judged by a body field GitHub sets (`updated_at` of the run or check) or,
  without one, by arrival, are recorded and skipped. It keeps a catch-up
  after a long night from waking agents for stale news.
- **`fire.hook`:** `name`, `event`, `delivery`, `received_at`, `late`
  (true for a delivery caught up after an outage), as tokens. The body
  (decoded JSON, at most 1 MiB), headers and query are reached through
  `{hook.body.…}`, `{hook.headers.…}` and `{hook.query.…}` paths, so the
  script's control flow never depends on a stranger's text.

### Untrusted input

Payloads carry text that strangers wrote: PR titles, branch names, commit
messages, issue bodies. Every `{hook.…}` value put into a prompt is
wrapped as data (`<webhook-data name="…">…</webhook-data>`, with any such
closing tag inside escaped), and a leading `/`, `@`, or `$` is neutralized
so it cannot start a command, mention, or skill. The prompt says above the
data that it is untrusted. Steps other than prompts (`sh`, `run`) cannot
take `{hook.…}` values at all: the plan checker refuses it, as shell
quoting is not a defense worth trusting here. A script that needs a value
in a command passes it to an agent instead.

Agents a hook starts run in the permission mode the script names, which
the plan prints. The sample script asks before opening a pull request.

## GitHub

GitHub is the first sender and gets three helpers, all through the host's
signed-in `gh`, as `sheprd.on_pr` uses it:

- **Registering:** `sheprd-automate hooks github add main-ci` creates the
  repository webhook with the hook's URL, secret, content type
  `application/json`, and the `events` the trigger names, after showing
  what it will create and asking. It records GitHub's hook id. `hooks
  github remove` deletes it; a rotated token updates its URL.
- **Catching up:** GitHub does not retry a failed delivery by itself. When
  the automation daemon starts, and when remote control's listener comes
  back after being away, the daemon lists the hook's recent deliveries
  (`GET /repos/O/R/hooks/ID/deliveries`), and asks GitHub to deliver again
  each one that failed in the last 24 hours and that it has not seen
  (`POST …/deliveries/DID/attempts`), at most 100 per hook. They arrive
  through the same route, signed, and run with `fire.hook.late = true`.
  The relay holds nothing for this to work.
- **Sender address:** remote control knows the sender's address from the
  relay (`incoming_web`). With `github = { …, from_github = true }`, a
  delivery from outside GitHub's published hook ranges (`GET /meta`,
  `hooks`, refreshed daily) is refused 404. This is defense in depth, not
  a replacement for the signature.

## Nudges: webhooks as wake-ups

Most of the time a webhook saves is not in starting agents but in what
Sheprd already polls. The pull request cache refreshes an active PR every
90 s, a quiet one every 5 minutes, and a settled one every 30 minutes
(`sheprd-github`, `pull_request/cache.rs`); `sheprd.on_pr` asks every
minute. A Greptile review edited on a quiet PR can take minutes to show.

A **nudge** is what a signed delivery becomes when no script claims it:
`(repository, pull request or branch, kind)`, and nothing else from the
payload. Each consumer then refreshes from GitHub's API, as it does on a
timer today, so nothing acts on text it did not fetch itself, and polling
stays as the slow fallback when webhooks are down.

| GitHub event | Nudge | Wakes |
| --- | --- | --- |
| `pull_request` (opened, synchronize, closed, reopened, ready_for_review) | PR changed | PR cache entry, PR rail, `on_pr` |
| `check_suite`, `check_run`, `workflow_run` (completed) | checks changed on a head SHA | PR cache entries with that head, `on_pr` `ci_*`, CI status on `main` |
| `pull_request_review`, `pull_request_review_comment` | review changed | PR rail, `on_pr` `approved` / `changes_requested`, chats watching the PR |
| `issue_comment` (created, edited, deleted) on a PR | comment changed | PR rail and chats watching the PR; **Greptile** below |
| `push` to the default branch | base moved | conflict checks (`on_pr` `conflicts`) |
| `ping` | none | marks the webhook connected (Interface) |

**Greptile.** Greptile writes its summary as an issue comment by
`greptile-apps[bot]` and edits it in place on each review, and posts
inline review comments. Today Sheprd only learns of a new score or a
changed "Last reviewed commit" on its next poll. With nudges, an
`issue_comment` `created` or `edited`, or a `pull_request_review` from that
login, refreshes the PR's Greptile state at once: the rail's score, the
`greptile_5` check of `pr_check` and `pr_land`, and the prompt telling a
chat that a review came. Two overlapping reviews can finish out of order
and leave an older summary last; the nudge only triggers a fetch, and the
fetch compares the summary's reviewed commit with the head as it does
now, so the order of deliveries changes nothing.

Nudges need no script and no approval: they start nothing and carry no
payload text. They are on for every repository with a connected webhook.

## Many computers

**Each computer registers its own webhook** (decided 2026-12-25). A
certificate cannot be shared to give a fleet one address: the relay sends a
host label to exactly one listener, the label comes from that computer's
relay key, and each delivery is one TLS session ending on one machine. Ten
computers with a repository open mean ten webhooks on it; GitHub allows 20
per repository and event.

- **Nudges** land on every computer that registered, and each refreshes
  its own state, which is what each needs anyway.
- **Scripts** run where they are approved. Two computers that approved the
  same `on_webhook` script both run it; the plan check warns when the
  fleet already lists that script on another computer.
- **Which computer a webhook belongs to** is shown in Sheprd, not written
  in the URL: a URL with the computer's name would show it to everyone who
  can read the repository's webhook settings, and to every other service
  given one. The URL keeps only the random hooks label, which differs per
  computer and per relay.

### Seeing and removing a repository's webhooks

Sheprd lists a repository's webhooks (`GET /repos/O/R/hooks`) with the
signed-in `gh` and recognizes its own: an `https` URL under a relay zone in
Sheprd's relay list or the user's `relays`, with a `/h/` path. It names the
computer behind each by its hooks label, which every member of the fleet
learns from the others over the fleet's existing links, so a label never
has to be guessed from the URL.

| Row | Shows | Actions |
| --- | --- | --- |
| This computer | Connected, last delivery, events | Remove, Rotate |
| Another fleet computer | Its name, Connected or "offline since …" | Remove |
| A Sheprd URL no fleet computer claims | "Unknown computer", for example one removed from the fleet or reinstalled | Remove |
| Any other webhook | Its host only | None: not Sheprd's to touch |

Removing asks first, naming the repository and computer, then calls
`DELETE /repos/O/R/hooks/ID`; the row shows progress at once and goes when
GitHub confirms. The same list is `sheprd-automate hooks github list
--repo O/R [--json]`, and removal is `hooks github remove --repo O/R ID`.

Later, if one webhook per repository matters more than simplicity: one
receiver that forwards nudges over fleet links, or several listeners
serving one host label on the relay for failover. Both are kept out of the
first phases.

## Offline

A delivery needs the computer and its relay up: the relay cannot hold
what it cannot read. When the listener is away, the relay ends the
sender's TLS with `unrecognized_name`, and GitHub records a failed
delivery. Catching up covers GitHub. Other senders lose what was sent
while the computer was off, and the docs say so. Someone who needs holding
for those can use a sender with its own retries or keep the computer up.

## Storage

- **Relay:** nothing beyond what web shares already reveal: the sender's
  address, timing, sizes, and which host label it reached. Hook paths,
  headers, and bodies are inside TLS.
- **Remote control:** nothing about a delivery beyond counters. Its log
  names the hooks label and status, never the path token.
- **Automation daemon:** its SQLite store keeps, per hook, the last 100
  deliveries or 7 days, whichever is less: arrival, status, delivery id,
  event, size, and the body and headers for the Deliveries view, with
  `Authorization`, `Cookie`, and signature headers dropped. `keep_bodies =
  false` on a trigger keeps the metadata only. Secrets and token hashes
  live in the same store (0600); the plain token is shown only by `hooks
  show` and the UI. Run logs record the delivery id, not the payload.

## Limits

| Limit | Default | Past it |
| --- | --- | --- |
| Body | 1 MiB | 413 |
| Headers | 64, 16 KiB in all | 431 |
| Reading the request | 5 s | connection closed |
| Deliveries per hook | 60 a minute | 429 |
| Deliveries per host, all hooks | 600 a minute | 429 |
| Hooks per host | 64 | the plan checker refuses the script |
| Waiting deliveries per hook | 16 | 429 |
| Dedupe keys kept | 7 days | key forgotten |
| Coalescing window | 10 s to 1 h | the plan checker refuses it |

The relay's own limits on browsers' connections per address and per
listener apply first (`PROTOCOL.md`, Limits).

## Public and private relays

The address works on any relay with a web zone:

- **Private relays** with a delegated zone work as soon as the computer
  side ships, which is the first target.
- **Sheprd's public relays** turn web zones on only in web shares'
  Phase 4: the Public Suffix List entry for `*.sheprd-relay.dev`, an
  abuse contact and takedown process, and the per-host cap. Hooks need the
  same wildcard as the UI share, so they share the Let's Encrypt limit of
  50 new certificates a week for the domain until that entry lands. A
  hooks origin serves no pages or cookies, so it adds no phishing or
  cookie risk of its own, but the relay cannot tell a hooks label from a
  UI label, so there is no hooks-only switch on the relay side.
- A relay with no zone: `sheprd remote status` says webhooks wait for a
  relay with web shares, naming the relay.

## Interface

Per the CLI contract, each ships with its command, help, tests, and docs:

```text
sheprd-automate hooks list [--json]                     # name, script, URL state, last delivery
sheprd-automate hooks show NAME [--json]                # URL and secret, for setting a sender by hand
sheprd-automate hooks rotate NAME [--secret]            # new token (and secret); the old one stops at once
sheprd-automate hooks deliveries NAME [--json]          # recent deliveries and what each did
sheprd-automate hooks deliveries NAME --show ID         # one delivery's headers and body
sheprd-automate hooks github add|remove NAME [--yes]
sheprd remote status                                    # adds "Webhooks: https://HOOKS.HOST.ZONE" or why not
```

- **Desktop:** Settings > Remote control gets a Webhooks switch with its
  state (waiting for a zone, issuing, ready). An automation's card lists
  its hooks with Copy URL, Copy secret, Rotate, and Deliveries; copying
  shows a confirmation at once.
- **Phone:** an automation's detail lists its hooks and recent deliveries,
  read-only, with their status.
- **Chat:** a run a hook started shows "Webhook main-ci" as its source, as
  the T3 screenshot that started this showed "Automation".
- **Repository status:** the PR rail and the repository's Automations card
  show **Live · GitHub webhook · 2 min ago**, or **Polling every 60 s**
  without one. GitHub's `ping`, sent when the webhook is created, turns it
  to "Connected" at once. When nothing has arrived for a while, the
  computer asks GitHub for its hook's recent deliveries and shows the
  cause of failures in amber ("relay unreachable since 14:02"). Opening it
  lists the repository's webhooks by computer (Many computers), recent
  deliveries, Reconnect, and Remove.

## Threats

| Threat | Answer |
| --- | --- |
| A URL leaks | Without the secret it starts nothing (401). Rotate it. With `verify = "none"`, the URL is the credential, which the plan warns about. |
| Forged or changed payload | HMAC over the exact body bytes, compared in constant time, before any parsing reaches a filter. |
| Replay of a real delivery | Dedupe by delivery id for 7 days, and `max_age`. TLS end to end keeps the relay from capturing one. |
| Prompt injection through PR text | Data wrapping and neutralizing (Untrusted input), no hook values in shell steps, fork events never fire, the script's permission mode, and asking before outward actions. |
| A malicious relay operator | Can deny service, and can get a certificate for the host label through its DNS and pose as the computer: it would then read deliveries but still could not forge one without the secret. The CT watch web shares built warns of a certificate this computer did not ask for. |
| Flooding | Relay limits, then per-hook and per-host limits, before any work; a filtered or duplicate delivery costs one lookup. |
| An agent chasing a flake all night | The script's caps (`tokens_per_day`, `agents_per_run`, `wall_time`), coalescing, and one run at a time per script. |
| Token guessing | 256-bit tokens, compared by hash; a wrong one looks like any unknown path. |

## Phases

| Phase | Delivers | Gate |
| --- | --- | --- |
| 1. Route (built) | `[remote] webhooks` (`--webhooks`, `--hooks-socket`), the hooks label, mapping server names to targets in `web_share::serve`, the hooks router and its limits (`web_share/hooks.rs`), the socket's framing (`sheprd_remote_control::hooks`), the automation daemon's state directory resolved once (`sheprd_client::local_path::automate_state_dir_with`), `hooks.sock` with a stub answering 404 (`sheprd-automate`'s `hooks`), and `Webhooks:` in `sheprd remote status`. | A request through a loopback relay reaches the socket; every other method, path, media type, oversized body, and the UI's label when the UI is off are refused; the UI share is unchanged (`web_share/tests/hooks.rs`). |
| 2. Trigger (built) | `sheprd.on_webhook` in `sheprd-automation` (plan text, checks, `{hook.…}` tokens wrapped as untrusted data, `sh` refusing them), each trigger's token and secret in the store (`hooks` table, schema 6), the hooks thread's gate (`sheprd-automate`'s `hooks/gate.rs`: GitHub HMAC, events, filters, forks, dedupe by delivery id in memory, 60 a minute per hook, a queue of 16), runs with reason `webhook`, a delivery waiting for its script's running run, `hooks list/show/forget`, docs in `docs/automations.md`, and the `main-ci` sample. | Signed deliveries run with their values; unsigned, forged, filtered, duplicate, and fork ones do not; a hook value in an `sh` step fails the plan (`hooks/gate_tests.rs`, `daemon/tests/hooks.rs`, `sheprd-automation`'s `tests/webhook.rs`). |
| 2b. Trigger, rest (built) | `max_age` judged by `EVENT_TIMES` in the body, else arrival; `coalesce` with a path as its key (`{ key = "body.…", window }`) held by the daemon; the delivery log (`hook_deliveries`: metadata only, last 100 or 7 days per hook) written by the hooks thread's own store connection, which also keeps a delivery that ran from running again after a restart; `hooks show` lists the last ten. Bodies and headers for the Deliveries view wait for phase 4. | A burst on one key runs once with the newest payload; a stale delivery is logged and skipped; a redelivery after a restart runs nothing (`hooks/gate_tests.rs`, `daemon/tests/hooks.rs`). |
| 3. GitHub (built) | `hooks github add\|remove SCRIPT --trigger NAME [--yes]` (body on `gh`'s stdin), `hooks github list --repo O/R` telling this computer's, another Sheprd computer's, and other webhooks apart, `hooks github remove --repo O/R ID`, GitHub's hook id in the store, `hooks list/show` with the full URL; catch-up (`hooks/catch_up.rs`) when remote control's address comes up and hourly, for 0 and 502 to 504 answers in the last day, marking those runs late; `from_github` against `GET /meta` ranges fetched daily, failing closed. | Fake-`gh` tests: add and remove, the secret only on stdin, catch-up asking once (`cli/tests/hooks.rs`, `hooks/catch_up.rs`). Not yet run against a real repository. |
| 3b. Nudges | Deliveries no script claims become nudges that wake the PR cache, the rail, `on_pr`, and Greptile state; `ping` marks a repository connected. | A Greptile summary edited on a settled PR shows on the rail within seconds, with polling still the fallback. |
| 3c. Many computers | Fleet members share their hooks labels; the repository's webhook list with each computer named, unknown Sheprd URLs flagged, and Remove. | Two computers registered on one repository: each is named on the other, removing one from either leaves the other working. |
| 4. Interface | Settings switch and status, the automation card's hooks and Deliveries, phone list, run source in chats. | Native screenshots on desktop and iOS; feedback within the UI rules. |
| 5. Public relays | Rides web shares' Phase 4. | The PSL entry has landed. |

## Later

- **Waking `on_pr`:** a `pull_request`, `check_suite`, or `workflow_run`
  delivery for a watched repository triggers that repository's next poll at
  once.
- **Two relays:** the same hook on two relays as two GitHub webhooks,
  deduped by delivery id, so one relay down loses nothing. It needs the
  second relay's own wildcard and a second hooks address.
- **Readable labels:** `ci.HOST.ZONE` in place of the random hooks label,
  if anyone asks for it.
- **Other senders' helpers:** Slack, Linear, Sentry signature presets.
