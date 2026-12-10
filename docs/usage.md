# Usage

Open **Usage** in the activity bar, or **Settings > Usage** on the phone apps,
to see what agents used and what it would cost. The section has four pages:

- **Cost** and **Tokens**: token usage over the last 24 hours, 7, 30, or 90
  days, from the agents' own session files. Both pages show the same cards.
  Cost leads with the estimated cost and Tokens with processed tokens.
- **Limits**: each signed-in service's plan limits on the selected computer,
  read by `sheprd-usage` (see [Usage providers](usage-providers.md)).
- **Machines**: each device's CPU and memory history (desktop only).

## What the Cost and Tokens pages show

- The plan limit closest to running out for each signed-in service.
- The span's estimated cost or processed tokens, its sessions and machines,
  and the change from the span before it.
- A chart per hour (24h) or local day, stacked by agent. Hover a bar on the
  desktop, or touch one on the phone, to read that bar's values.
- Each agent's share.
- Totals: processed tokens and tokens per active day, cache savings, cached
  and uncached input, tokens written to the cache, output including
  reasoning, and the share of tokens without a known price.
- Cost by type (input, cache read, cache write, output) and by speed
  (standard, fast), with the fast-mode premium.
- The shares by model, machine, and project, and the heaviest sessions.
  On the desktop, clicking a session opens its trace.

Pick **All machines** or one machine to filter everything. A project is the
repository of a `worktrees/<repo>/…` directory, else the last component of
the session's working directory.

## Where the numbers come from

Usage is read from the [Traces](traces.md) index. Each model reply's token
usage is kept as one row with its time, model, speed, and token types:

| Agent | Record | Kept |
| --- | --- | --- |
| Claude Code | each assistant message's `usage`, once per message id | input, 5-minute and 1-hour cache writes, cache reads, output, thinking, `speed` |
| Codex | the change in `token_count`'s cumulative totals | uncached input, cached input, cache writes, output, reasoning |
| Pi, omp | each `usage` object | input, cache writes, cache reads, output |

Replies of subagents recorded in the parent's file count. Claude Code's
separate `subagents/` files are not read yet, so totals miss that share.

Sessions replicated from connected machines carry their usage, so a desktop
shows every machine it exchanges traces with. A source running an older build
sends none. After upgrading, each file indexed before usage was recorded is
read once more for its usage, in the background. About 500 session files took
20 seconds in a release build.

## Estimated cost

Cost is an estimate at each provider's public API prices: the table in
`crates/sheprd-traces/src/usage/price.rs`. It matches the longest model-name
prefix (`claude-sonnet-4-5-20250929` finds `claude-sonnet-4`). Anthropic cache
writes cost 1.25× input for 5 minutes and 2× for an hour. OpenAI and Google
bill them as input. Fast mode multiplies the model's prices where it applies.
Cache savings are cache reads priced as fresh input, minus what they cost.

Subscription plans don't bill this way: the estimate says what the same work
would cost on the API. A model the table doesn't know is **unpriced**. Its
tokens count everywhere except in cost, and the Unpriced tile shows their
share. Update the table when providers change prices or ship models.

## Command line and phone API

```sh
sheprd-acp traces usage --range 30d
sheprd-acp traces usage --range 7d --host HOST_ID --json
```

`--range` is `24h`, `7d`, `30d` (the default), or `90d`. Days start at local
midnight. `--json` prints the same summary the phones read from
`GET /api/v2/usage/activity?range=30d&tz=MINUTES&host=HOST_ID`, where `tz` is
the phone's offset from UTC. The daemon reads its computer's index read-only;
without an index the summary is empty. Times are Unix milliseconds and costs
are US dollars.

## Native captures

```sh
cargo build -p sheprd-gpui --features mockup,integration-test
HOME=$(mktemp -d) HERDR_TEST_USAGE_ONLY=1 \
  HERDR_TEST_USAGE_CAPTURE=/tmp/usage-shots/usage \
  target/debug/sheprd --sidebar-test
```

This saves the Cost page in dark and light themes, the Tokens page, and a
narrow window, drawn from a made-up summary. It never reads a person's
sessions.
