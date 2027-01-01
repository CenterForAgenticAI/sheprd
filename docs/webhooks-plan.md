# Plan: Webhooks through a relay

An outside service, GitHub first, starts an automation on a computer by
calling a public HTTPS address, with no tunnel, port forward, or hosted
inbox. A delivery reaches the computer through a relay, one of two ways:

- **At the relay's own name.** The relay ends TLS, hands the delivery to the
  computer, and returns its status. It needs one setting on the relay and
  nothing else, so it works for people who host nothing. The relay can read
  what it passes on; it keeps none of it.
- **At a name of the computer's own**, on a relay with a web zone. The relay
  passes on ciphertext it cannot read. It needs a delegated DNS zone and,
  for a relay strangers share, a Public Suffix List entry.

A relay with a zone always uses the second. The first use is the
one that started this plan: when CI fails on `main`, an agent works out the
cause and proposes the fix within a minute, in a chat that stays open for
the next failure.

Read `AGENTS.md`, `docs/relay-plan.md`, `docs/web-share-plan.md`, and
`docs/automations.md` first; their rules apply throughout.

```text
https://relay.example.org/hooks/<route>/<secret>/h/<token>
                                 │       │         │
                                 │       │         └─ one hook: 256 random bits
                                 │       └─ this computer's address on this relay: 256 bits
                                 └─ the computer's route on every relay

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
| Transport, with a web zone | **Web shares, unchanged.** The relay routes by the TLS server name and passes ciphertext; `sheprd-remote-control` ends TLS with its existing `*.HOST.ZONE` certificate. The relay needs no new code and learns no path, header, or body. |
| Transport, without one | **The relay ends TLS** and hands each delivery over a relay session (`sheprd_relay::hooks`, `PROTOCOL.md`, Webhooks), when its operator set `--webhooks on` and says so in `/v1/info`. The address holds a secret whose dial key the computer names, as an install link's does, so only addresses a listening computer made reach one. |
| Why end TLS on the relay at all | This plan first refused to: it makes the relay operator a possible reader of a repository's events. But a zone per relay and a Public Suffix List entry are out of reach for most people, and a webhook is not a session: it is signed by its sender, so a relay that reads one still cannot forge or change one. So it is offered, only where there is no zone, and said plainly in Settings, `sheprd remote status`, and the docs. Chats, terminals, and the web app never go this way. |
| Holding while offline | No, either way. The relay could now, but then it would store what it can read. Catching up covers GitHub (Offline). |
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
   | 503 | The automation daemon is not running or did not answer in time, or a signed delivery to a `from_github` trigger came before GitHub's addresses were read; catching up asks for it again |

   404 for a paused hook keeps a stranger from learning whether a token
   ever existed. A script that is only paused shows its deliveries as
   refused in its log, so its owner can see what was missed.
5. A run starts like any other trigger, under the script's caps, budgets,
   and `max_agents`. The handler gets `fire.hook` (Scripts).

### At the relay's own name

1. On its first relay, when `/v1/info` says `webhooks` and names no `web`
   zone, remote control derives the relay's secret from one it keeps
   (`web-share/hooks-relay.json`, 0600) and the relay's address, and names
   that secret's dial key. URLs survive restarts, and one relay's operator
   cannot use the address on another.
2. A sender posts to `/hooks/ROUTE/SECRET/h/TOKEN`. The relay checks the
   shape, that a listening computer named the key (else 503), the rate, the
   media type, and the size, then dials the computer and writes the delivery
   as `hooks.sock` takes it. Refusals never ban: GitHub sends for everyone
   from the same few addresses.
   An address the relay has not seen work costs it a key derivation, so one
   sender may try 600 of those a minute (then 429); the last one that worked
   for a computer is remembered and never held back by that. A delivery that
   runs out of time ends its session at once, giving its place to the next.
3. Remote control knows the session by its key and serves it as one
   delivery, with no way to the API, the web app, or a terminal. It hands it
   to `hooks.sock` under the same limits and answers with a status alone.
   When paired devices and fleet computers take all 64 dial keys, webhooks
   are left out, and Settings and `sheprd remote status` say so.
4. The relay returns that status with no body. It has 9 seconds for all of
   it, as GitHub waits 10.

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
  Events from forks (`pull_request` or `workflow_run` whose head repository differs from the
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
  (`POST …/deliveries/DID/attempts`), at most 100 per hook. It reads the
  list page by page to 24 hours back, 50 pages at most. One that is lost
  again, or refused because the queue was full, is asked for again at the
  next hourly look. They arrive
  through the same route, signed, and run with `fire.hook.late = true`.
  The relay holds nothing for this to work. A repository's own webhook asks
  every minute instead, only for the comments, reviews, and pull request
  changes of the last three minutes, at most 20, each three times at most:
  checks come in the hundreds, and later than that the timers have read the
  rest. After looks that failed it goes back to the last that went through,
  an hour or so at most. A delivery GitHub refuses to send again holds up no
  other, and while GitHub refuses the account for its rate limit, nothing is
  asked for.
- **Sender address:** remote control knows the sender's address from the
  relay (`incoming_web`). With `github = { …, from_github = true }`, a
  delivery from outside GitHub's published hook ranges (`GET /meta`,
  `hooks`, refreshed daily) is refused 404, or 503 until they are first read,
  so catching up asks for it again. This is defense in depth, not
  a replacement for the signature.

## Nudges: webhooks as wake-ups

Most of the time a webhook saves is not in starting agents but in what
Sheprd already polls. Without a webhook, the pull request cache refreshes an
active PR every 90 s, a quiet one every 5 minutes, and a settled one every 30
minutes (`sheprd-github`, `pull_request/cache.rs`); `sheprd.on_pr` asks every
minute. A Greptile review edited on a quiet PR can take minutes to show.

A **nudge** is what a signed delivery becomes when no script claims it:
`(repository, pull request or branch, kind)`, and nothing else from the
payload. Each consumer then refreshes from GitHub's API, as it does on a
timer today, so nothing acts on text it did not fetch itself, and polling
stays as the slow fallback when webhooks are down.

| GitHub event | Nudge | Wakes |
| --- | --- | --- |
| `pull_request` (opened, synchronize, closed, reopened, ready_for_review, converted_to_draft, edited, enqueued, dequeued, review_requested, review_request_removed) | PR changed | PR cache entry, PR rail, `on_pr` |
| `check_suite`, `check_run`, `workflow_run` (completed), `status` (no longer pending) | checks changed on a head SHA | PR cache entries with that head, `on_pr` `ci_*`, CI status on `main` |
| `pull_request_review`, `pull_request_review_comment`, `pull_request_review_thread` | review changed | PR rail, `on_pr` `approved` / `changes_requested`, chats watching the PR |
| `issue_comment` (created, edited, deleted) on a PR | comment changed | PR rail and chats watching the PR; **Greptile** below |
| `push` to the default branch | base moved | conflict checks (`on_pr` `conflicts`) |
| `ping` | none | marks the webhook connected (Interface) |

**Greptile.** Greptile writes its summary as an issue comment by
`greptile-apps[bot]` and edits it in place on each review, and posts
inline review comments. Today Sheprd only learns of a new score or a
changed "Last reviewed commit" on its next poll. With nudges, an
`issue_comment` `created` or `edited`, or a `pull_request_review` from that
login, refreshes the PR's Greptile state at once: the rail's score and
findings, and the prompt telling a chat that a review came. (`pr_check` and
`pr_land` steps still ask by themselves every 30 s while they run.) Two overlapping reviews can finish out of order
and leave an older summary last; the nudge only triggers a fetch, and the
fetch compares the summary's reviewed commit with the head as it does
now, so the order of deliveries changes nothing.

Nudges need no script and no approval: they start nothing and carry no
payload text. They are on for every repository with a connected webhook.

**A repository's own hook.** `hooks github connect --repo O/R` makes a
webhook that belongs to the repository rather than to a script. It is a row
of the same `hooks` table, under `repo:O/R` and the name `nudges`, with its
own token and secret, so the gate checks it as it does a script's. Nothing
is made on GitHub without `--yes`. `hooks github disconnect --repo O/R
--yes` deletes it there and forgets the token. The gate reads tokens from
the store, so a new hook takes GitHub's `ping` at once and a removed one is
404 at once. It is always signed. GitHub's address ranges apply once they
are fetched, and it takes 300 deliveries a minute, as one push of a large
CI sends over 60. What a nudge missed while the computer was off is not
asked for again: the timers read the present state. `hooks github status
[--repo O/R] --json` gives each repository's state (`waiting` until the
first signed delivery, usually the `ping`, then `connected`) and the time
of the last one.

**From the daemon to the caches.** The daemon writes nudges to a small
private file, `nudges/journal.json`, beside `chat-recovery` and
`worktree-rail`, the folders it already shares with chats: the last 64,
each numbered, replaced whole (`sheprd_chat_protocol::nudge`). The desktop
app and the chats look at the file's time once a second and read it when it
changed. A process that starts later skips what is already there. The
daemon's own `on_pr` is told directly. `sheprd-remote-control` keeps no pull
request timer of its own; phones get what the desktop app reports.

**Coverage: fewer timed reads.** A nudge alone only adds reads, so the
daemon also says which repositories need fewer. Every minute it can receive
deliveries, it writes `nudges/coverage.json`: the repositories whose own
webhook GitHub knows at its present URL and that had a signed delivery in the
days the log is kept (`sheprd_chat_protocol::nudge::coverage`). A script's
webhook does not count, as it reports only what its script filters for. The
file holds for three minutes, so when the daemon, the relay, or this
computer stops, readers return to their usual pace by themselves.

| Reader | Usual | Covered |
| --- | --- | --- |
| Pull request cache | 90 s, 5 min, or 30 min | three times that |
| Chats watching a PR | 20 s or 2 min | 3 min or 10 min |
| PR rail | 1 min | 4 min |
| Reviewers | 1 min | 5 min |
| Default branch CI | 15 s running, 1 min settled | 2 min or 5 min |
| Greptile's threads on GitHub | 5 min, 1 h once merged | 15 min |
| Orchestrator, on screen | 1 min | 5 min |
| Orchestrator, hidden | 20 min | 60 min, 10 min after a nudge |

GitHub sends nothing when a change on the base branch makes a pull request
conflict, so a covered watch can learn of a conflict about 12 minutes late:
its 10 minutes, and up to 90 s that another chat's answer may be old. Both
grow as the allowance runs short. A pull request whose merge state GitHub is
still working out keeps the usual pace, and so does a read that failed.

A webhook connected before `status` and `pull_request_review_thread` were
among its events does not send them until `hooks github connect --repo O/R
--yes` sets it again. So while a commit status is pending, its pull request
or branch keeps the usual pace too; a thread resolved there shows at the next
timed read. A check that starts again after all had ended sends no nudge
until it completes. No nudge reports a new issue, so a
covered Orchestrator shows one at its next timed read or when refreshed.

**Shared reads.** Windows using the same account share a pull request's
rail reads, reviewer lists and retry delays. Chats watching the same pull
request share answers in `pull-looks/` beside `nudges/`. The cache key
includes a digest of the GitHub CLI sign-in, including Enterprise token
overrides. A push or webhook sets the earliest acceptable start time for
a shared read, in milliseconds. An older event cannot move that time back.

**The hourly allowance.** GitHub counts GraphQL calls per user, across
programs. Sheprd logs each call without its content in
`github-calls/calls.jsonl` under its account (`login@host` on Enterprise).
`sheprd pr calls` adds them up by program and reason. REST calls and rate
limits are counted separately. GraphQL calls through `gh` also carry a
digest of the sign-in, so an error without a login can only pause the
account last seen for that sign-in.

Once half the allowance is spent, timers slow by up to eight times if the
remaining points would run out before reset. New watches and manual
Orchestrator refreshes skip this slowdown but still wait out a known
refusal for the account they use.

**Bounds.** The daemon sends the first nudge for a target at once and holds
equal ones for 20 s, sending one more if any came, and sends at most 30 a
minute; the rest wait, at most 64. Each reader also leaves 10 s between two
reads of one pull request (15 s for `on_pr`). A nudge only brings a timer
forward: while a read failed, or an account is paused for its rate limit,
the timer's own wait stands.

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
  same `on_webhook` script both run it. A warning in the plan check waits
  until the fleet shares which scripts its computers have.
- **Which computer a webhook belongs to** is shown in Sheprd, not written
  in the URL: a URL with the computer's name would show it to everyone who
  can read the repository's webhook settings, and to every other service
  given one. The URL keeps only the random hooks label, which differs per
  computer and per relay.

### Seeing and removing a repository's webhooks

Sheprd lists a repository's webhooks (`GET /repos/O/R/hooks`) with the
signed-in `gh` and recognizes its own: an `https` URL shaped as
`HOOKS.HOST.ZONE/h/TOKEN`, with labels and a token of the lengths Sheprd
makes, so one on a relay this computer does not list is still seen. It names the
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
GitHub confirms. The computer it reached learns of it when it next lists the
repository, or within the hour, and offers **Connect** again. The same list is `sheprd-automate hooks github list
--repo O/R [--json]`, and removal is `hooks github remove --repo O/R ID`.

Later, if one webhook per repository matters more than simplicity: one
receiver that forwards nudges over fleet links, or several listeners
serving one host label on the relay for failover. Both are kept out of the
first phases.

## Offline

A delivery needs the computer and its relay up: the relay holds none. When
the listener is away, a relay with a zone ends the sender's TLS with
`unrecognized_name` and one without answers 503, and GitHub records a
failed delivery. Catching up covers GitHub. Other senders lose what was sent
while the computer was off, and the docs say so. Someone who needs holding
for those can use a sender with its own retries or keep the computer up.

## Storage

- **Relay:** nothing, either way. With a web zone it sees what web shares
  already reveal: the sender's address, timing, sizes, and which host label
  it reached; paths, headers, and bodies are inside TLS. At its own name it
  holds each delivery in memory while it hands it over, logs none of it, and
  counts only refusals, forwarded deliveries, and distinct hosts and
  repositories (as keyed hashes in memory, never storing or logging names) in
  `/metrics`. A proxy in front of it must not log paths, which hold
  the address's secret and the hook's token; the one in `deploy/relay` keeps
  no access log and leaves the address out of the errors it logs.
- **Remote control:** nothing about a delivery beyond counters. Its log
  names the hooks label and status, never the path token.
- **Automation daemon:** its SQLite store keeps, per hook, the last 100
  deliveries or 7 days, whichever is less: arrival, status, delivery id,
  event, size, what it did, and of its body only a few short values (100
  characters each): the conclusion or action, the branch, and the filter it
  missed, with what it had there only for a few GitHub fields that cannot
  hold a credential; without a signature, only the filter it missed. Refused
  deliveries have their own allowance of 100, so they cannot push out the
  ones that ran, and at most three are shown. No headers and no other part of the body
  are kept. A run records the same few values, the repository and the
  delivery id of the delivery it started for. Secrets and tokens
  live in the same store (0600); the plain token is shown only by `hooks
  show` and the UI. Run logs record the delivery id, not the payload.

## Limits

| Limit | Default | Past it |
| --- | --- | --- |
| Body | 1 MiB | 413 |
| Headers | 64, 16 KiB in all | 431 |
| Reading the request | 5 s | connection closed |
| Deliveries per hook | 60 a minute; 300 for a repository's own hook | 429 |
| Deliveries per host, all hooks | 600 a minute | 429 |
| Hooks per host | 64 | the plan checker refuses the script |
| Waiting deliveries per host, all hooks | 16, those of one open coalescing window counting as one | 429 |
| Dedupe keys kept | 7 days | key forgotten |
| Coalescing window | 10 s to 1 h | the plan checker refuses it |

The relay's own limits on browsers' connections per address and per
listener apply first (`PROTOCOL.md`, Limits). At its own name it applies
the first three rows itself, 600 a minute per computer, and hands at most
four deliveries at once to a computer. Up to 128 small ones wait their
turn, and while the relay has no room for a session, which a computer's
address shares with every other session from there, a delivery keeps trying
for six seconds before it is refused (503). An address sent more than
`max-transfer-per-hour` of webhooks gets no more until the hour's window
ends (429). They are never charged to it as bytes it sent, so they cannot
slow its other sessions or ban it.

## Public and private relays

- **Any relay**, private or public, takes webhooks at its own name once its
  operator sets `RELAY_WEBHOOKS=on`. It serves no page and no cookie, so it
  needs neither the Public Suffix List nor a certificate per computer.
- **Private relays** with a delegated zone take them unread.
- **Sheprd's public relays** take them at their own name, readable ([public
  relays](public-relays-plan.md#running-them)). They turn web zones, which
  carry them unread, on only in web shares' Phase 4: the Public Suffix List
  entry for `*.sheprd-relay.dev`, an abuse contact and takedown process, and
  the per-host cap. Unread hooks need the same wildcard as the UI share, so
  they share the Let's Encrypt limit of 50 new certificates a week for the
  domain until that entry lands. A hooks origin serves no pages or cookies,
  so it adds no phishing or cookie risk of its own, but the relay cannot
  tell a hooks label from a UI label, so there is no hooks-only switch on
  the relay side.
- A relay with neither: `sheprd remote status` says it does not take
  webhooks, naming the relay.
- A repository's webhook URL changes when the first relay does, or when that
  relay gets a zone. `hooks github add` and `connect` repair it.

## Interface

Per the CLI contract, each ships with its command, help, tests, and docs:

```text
sheprd-automate hooks list [--json]                     # name, script, URL state, last delivery
sheprd-automate hooks show NAME [--json]                # URL and secret, for setting a sender by hand
sheprd-automate hooks rotate NAME [--secret]            # new token (and secret); the old one stops at once
sheprd-automate hooks github add|remove NAME [--yes]
sheprd remote status                                    # adds "Webhooks: ADDRESS", whether the relay can read them, or why there are none
```

- **Settings:** Remote control has a **Receive webhooks** switch and one line
  saying where it stands (waiting for the relay, one that takes no webhooks, getting a
  certificate, ready with how many repositories are connected). **Show
  repositories** opens the section below. **How it works** opens a dialog
  with the way a webhook takes and what the relay could read of it.
- **Webhooks, in the activity bar:** a card per repository, answering "is it
  connected, and from which computers?". It says **Live · 2 min ago**,
  waiting for the first delivery, or how often it is checked, with
  **Connect**. Below it, one row per webhook GitHub has: which computer it
  reaches, what it runs there, and **Remove…**, which asks once more. The
  rows come from `hooks github list` (one `gh` call per repository a
  minute, only while the section is shown). It is
  apart from Automations since most of it is about pull requests and CI;
  its icon joins the bar once this computer receives webhooks or a host has
  one on GitHub. The daemon that runs automations takes the webhooks, so
  `[sidebar] automations = false` turns off both.
- **A script's page:** answers "why did it run, or not?". Each webhook with
  its repository, Copy URL, Copy secret, Rotate… and Remove…, then its
  recent deliveries and what each did ("Skipped: branch is fix/tabs"). A
  click shows its branch and answer, and opens its run. The URL and secret
  are read from the host only for the copy, never with a status.
- **Phone (iOS and Android):** an automation's page shows its webhooks,
  whether GitHub reaches the computer, and the last ten deliveries. It is
  read-only, with no URL and no secret.
- **Chat:** a chat a webhook started says so above its first prompt
  ("Webhook main-ci · CI failed on main · O/R · 2 min ago"), and opens the
  run. The branch's pull request in the rail says **Live · GitHub webhook**
  when its repository is connected.

Not built: asking GitHub why nothing arrived for a while, and showing one
delivery's headers and body, which are not kept.

## Threats

| Threat | Answer |
| --- | --- |
| A URL leaks | Without the secret it starts nothing (401). Rotate it. With `verify = "none"`, the URL is the credential, which the plan warns about. |
| Forged or changed payload | HMAC over the exact body bytes, compared in constant time, before any parsing reaches a filter. |
| Replay of a real delivery | Dedupe by delivery id for 7 days, and `max_age`. With a web zone, TLS end to end keeps the relay from capturing one. |
| Prompt injection through PR text | Data wrapping and neutralizing (Untrusted input), no hook values in shell steps, fork events never fire, the script's permission mode, and asking before outward actions. |
| A malicious relay operator, at the relay's own name | Reads what passes: titles, descriptions, comments with the diff they are on, commit messages, file names, check output, names and emails, and the URLs. It cannot forge or change a signed delivery, and its key opens nothing but `hooks.sock`. A hook with `verify = "none"` is only as safe as the relay. Settings says so. |
| A malicious relay operator, with a web zone | Can deny service, and can get a certificate for the host label through its DNS and pose as the computer: it would then read deliveries but still could not forge one without the secret. The CT watch web shares built warns of a certificate this computer did not ask for. |
| Flooding | Relay limits, then per-hook and per-host limits, before any work; a filtered or duplicate delivery costs one lookup. |
| An agent chasing a flake all night | The script's caps (`tokens_per_day`, `agents_per_run`, `wall_time`), coalescing, and one run at a time per script. |
| Token guessing | 256-bit tokens, compared by hash; a wrong one looks like any unknown path. |

## Phases

| Phase | Delivers | Gate |
| --- | --- | --- |
| 1. Route (built) | `[remote] webhooks` (`--webhooks`, `--hooks-socket`), the hooks label, mapping server names to targets in `web_share::serve`, the hooks router and its limits (`web_share/hooks.rs`), the socket's framing (`sheprd_remote_control::hooks`), the automation daemon's state directory resolved once (`sheprd_client::local_path::automate_state_dir_with`), `hooks.sock` with a stub answering 404 (`sheprd-automate`'s `hooks`), and `Webhooks:` in `sheprd remote status`. | A request through a loopback relay reaches the socket; every other method, path, media type, oversized body, and the UI's label when the UI is off are refused; the UI share is unchanged (`web_share/tests/hooks.rs`). |
| 2. Trigger (built) | `sheprd.on_webhook` in `sheprd-automation` (plan text, checks, `{hook.…}` tokens wrapped as untrusted data, `sh` refusing them), each trigger's token and secret in the store (`hooks` table, schema 6), the hooks thread's gate (`sheprd-automate`'s `hooks/gate.rs`: GitHub HMAC, events, filters, forks, dedupe by delivery id in memory, 60 a minute per hook, a queue of 16), runs with reason `webhook`, a delivery waiting for its script's running run, `hooks list/show/forget`, docs in `docs/automations.md`, and the `main-ci` sample. | Signed deliveries run with their values; unsigned, forged, filtered, duplicate, and fork ones do not; a hook value in an `sh` step fails the plan (`hooks/gate_tests.rs`, `daemon/tests/hooks.rs`, `sheprd-automation`'s `tests/webhook.rs`). |
| 2b. Trigger, rest (built) | `max_age` judged by `EVENT_TIMES` in the body, else arrival; `coalesce` with a path as its key (`{ key = "body.…", window }`) held by the daemon; the delivery log (`hook_deliveries`, last 100 or 7 days per hook) written by the hooks thread's own store connection, which also keeps a delivery that ran from running again after a restart; `hooks show` lists the last ten. | A burst on one key runs once with the newest payload; a stale delivery is logged and skipped; a redelivery after a restart runs nothing (`hooks/gate_tests.rs`, `daemon/tests/hooks.rs`). |
| 3. GitHub (built) | `hooks github add\|remove SCRIPT --trigger NAME [--yes]` (body on `gh`'s stdin), `hooks github list --repo O/R` telling this computer's, another Sheprd computer's, and other webhooks apart, `hooks github remove --repo O/R ID`, GitHub's hook id in the store, `hooks list/show` with the full URL; catch-up (`hooks/catch_up.rs`) when remote control's address comes up and hourly, for 0 and 502 to 504 answers in the last day, marking those runs late; `from_github` against `GET /meta` ranges fetched daily, failing closed. | Fake-`gh` tests: add and remove, the secret only on stdin, catch-up asking once (`cli/tests/hooks.rs`, `hooks/catch_up.rs`). Add, list and remove were run against a real private repository; a delivery through a relay was not. |
| 3b. Nudges (built) | `hooks github connect\|disconnect\|status` for a repository's own webhook, in `gh` and the `hooks` table; signed deliveries no script takes become nudges (`sheprd-automate`'s `hooks/nudges.rs`, `sheprd_chat_protocol::nudge`) that wake `on_pr`, the PR cache, the PR rail, the default branch's CI, chats watching a PR, and Greptile's findings; `ping` marks a repository connected. | Tests per reader: a nudge brings its next read forward, one during a read asks once more, and a failure or rate limit keeps its wait. Not yet run against a real repository: a Greptile summary edited on a settled PR should show on the rail within seconds. |
| 3c. Many computers (built) | Fleet members share the names they take webhooks at (`control::fleet::hook_labels`: signed by each, passed on over the open sessions as `Message::HookLabels`, level 6, kept in `fleet/hooks.json`, dropped with the member), answered as `Ask::Hooks`; `hooks github list` naming each computer, `hooks github remove --repo O/R ID` for any Sheprd one, `hooks github add` repairing what drifted, and `hooks rotate SCRIPT --trigger NAME [--secret]`. The plan check does not warn of the same script on another computer: the fleet shares no list of scripts. | Two computers registered on one repository: each is named on the other, removing one from either leaves the other working (`cli/tests/hooks.rs`, `fleet/tests/hook_labels.rs`). |
| 4. Interface (built) | Settings switch and status, the activity bar's Webhooks section, a script page's webhooks and deliveries, the phones' read-only list, and the source line in chats (Interface). The status report carries each webhook with its last 20 deliveries (`WebhookStatus`), and a run the delivery it started for (`RunHook`, schema 8; schema 9 marks a chat whose pane closed). | Desktop drawing tests and native screenshots; the phone sections decode the shared fixture on both platforms. |
| 5. At the relay's own name (built) | `--webhooks on` and its route (`sheprd-relay`'s `hooks`), `webhooks` in `/v1/info`, the computer's side (`relay/listen.rs`, `web_share/hooks.rs`), and `WebShareState::Relayed`. | A delivery through a loopback relay reaches `hooks.sock` and its status comes back; a computer that is off answers 503; malformed, oversized, and too many are refused without a ban (`tests/server/hooks.rs`, `web_share/tests/hooks.rs`). |
| 6. Web zones on public relays | Rides web shares' Phase 4: the relay side is built, the ordered steps are in the [runbook](web-share-runbook.md), which also says why hooks should not go live there before the PSL entry. | The PSL entry has landed. |

## Later

- **Waking `pr_check` and `pr_land`:** a nudge for the pull request they
  wait on ends their 30 s wait early, as it does for `on_pr`.
- **Two relays:** the same hook on two relays as two GitHub webhooks,
  deduped by delivery id, so one relay down loses nothing. It needs the
  second relay's own wildcard and a second hooks address.
- **Readable labels:** `ci.HOST.ZONE` in place of the random hooks label,
  if anyone asks for it.
- **Other senders' helpers:** Slack, Linear, Sentry signature presets.
