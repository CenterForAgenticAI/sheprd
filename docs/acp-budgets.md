# Task budgets in ACP

In a kept chat with a built-in agent, send a standalone command before
starting work. For example, send `/budget set turns=5 tokens=50000 seconds=600`
and then send the task. Limits are optional positive integers. The first
limit reached pauses new work. Budgets are off by default.

| Command | Effect |
| --- | --- |
| `/budget` | Show the root thread ID, limits, status, usage and delegated turn count. |
| `/budget set turns=10` | Replace all limits, keeping usage and any manual pause. Omitted limits are removed. |
| `/budget set plan=80%` | Pause once 80% of any window of the agent's plan is used. See [plan limits](#plan-limits). |
| `/budget extend turns=15` | Raise an existing ceiling to **15 total**. Other limits stay in place. |
| `/budget pause` | Hold waiting prompts and block further dispatch. |
| `/budget resume` | Clear a manual pause. Spent limits still apply. |
| `/budget off` | Disable limits and metering for new work. Keep the previous totals. |

Use **Send Now** to release a held prompt after reviewing it. Extending or
resuming alone sends nothing. A new prompt refused while paused must be
submitted again. Stop, permission answers and queue removal remain available.
The active turn can finish. A prompt steered into it shares its accounting.

For a read-only snapshot on the host, run `sheprd-acp budget THREAD --json`
with the UUID from `/budget`. Omit `--json` for text. The JSON object has
`budget` (including `thread`, `limits`, manual `paused` and `usage`) and
`pause_reason`, which includes exhausted limits. A thread without a ledger
shows an off budget with no measured work. Only the root chat changes limits.

## Plan limits

`plan=80` stops new work once the agent's plan reaches 80% of its session,
daily, weekly or monthly limit, whichever comes first. The `%` is optional.
`session=80` and `weekly=60` limit one window each and replace `plan` for it.
A limit the provider sets for a single model is not counted. For example,
send `/budget set plan=80 weekly=60 turns=20`.

- The percentage is everything the account used, in any chat, app or computer,
  not this task's share. Two chats with the same limit stop together.
- The running turn always finishes, so a long turn can end past the limit.
- After a window resets, new prompts go again. Held ones still need
  **Send Now**.
- A delegated chat inherits the limit and checks its own agent's plan.
- Usage is read on the chat's host with the agent's own sign-in, only when a
  budget needs it, and never with a permission prompt. Chats and
  automations on a host share one reading for up to five minutes when their
  environment selects the same account. It is kept in `usage-v1` in Sheprd's
  state directory: percentages, times, the names of the variables it depends
  on and a salted digest of their values.
  A prompt that needs a new reading waits in the queue for it, and so does
  **Send Now** during a turn.
- A window the plan does not report counts as unused. Claude can leave out
  a session that has not started.
- A limit is refused when the plan cannot be read: no sign-in, a Claude API
  key, no reported plan limits, or OpenCode and Pi, which use many providers. If
  reading fails later, the last reading stands for 15 minutes. After that,
  new work pauses until usage can be read or you choose other limits.
- An older `sheprd-acp` that shares a task with a plan limit cannot read its
  record, and pauses instead of ignoring the limit.

`sheprd-acp budget THREAD` reads no service. It judges a plan limit by the
last shared reading. In `--json`, `limits` has `plan`, `session` and `weekly`
only when they are set.

## What counts

- A task uses the kept thread ID across restarts and provider switches.
  Measurement starts with the first dispatch under a limit. Earlier turns
  and turns already running when you first set a budget are excluded.
- A local delegated chat inherits the root when its initial brief identifies
  the parent endpoint and the start time of one of its 64 latest metered turns.
  This association stays with the child thread and can propagate to its
  children. Older links can lose attribution. Other hosts, custom commands,
  independent forks, provider internal workers and launches without that link
  have no separate accounting.
  An agent may already include internal work in its own usage.
- Each dispatch reserves a turn before sending, including failed, cancelled
  and interrupted attempts. If local delivery is refused before the prompt
  can reach the agent, the reservation is returned. A crash before delivery
  can still consume a slot. Tokens come from the provider's turn summary.
  A positive reported total takes precedence. If the total is zero and a
  breakdown is usable, the estimate sums input, output and cached reads
  using automation token accounting. Reasoning can overlap output. Context occupancy is never added.
  Missing or all-zero usage is unknown and pauses a token cap. To continue,
  set limits excluding the unknown measure or turn budgets off.
- Seconds count summed turn durations, including waits and concurrent work.
  To stop a chat at a set time, mid-turn if need be, use a
  [time limit](rich-chat.md#time-limit) instead.
  Token and time limits apply when results arrive, so active work can exceed
  them. A positive change in reported cumulative USD cost during a turn is
  shown as an estimate in millionths of a dollar. Other costs are unknown.
  There is no billing guarantee or money cap.
- Local automation host and script caps continue to apply independently.
  A graph's name and job keys do not identify a kept conversation. A bound
  prompt entering a budgeted chat is subject to that chat's limits.

The session stores private, atomically replaced records under
`budgets-v1` in the thread directory. They hold identifiers and counters,
without prompts, attachments or patches. A per-task lock serializes reservations
and updates for up to 64 concurrent turns. The ledger remembers the last
64 successful budget edits by command ID. Retrying one after a restart
leaves newer limits and pauses intact. Pending reservations are checked
on the next write or metered dispatch. A lost lease marks the turn interrupted
with unknown duration and tokens. A corrupt ledger blocks dispatch.
