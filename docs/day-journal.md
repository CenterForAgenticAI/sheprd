# Day journal

Sheprd can record what you do in it and when, so a day can be replayed later.
It is off by default. Turn it on, on the computer whose app you click in:

```sh
sheprd config set day_journal.enabled true
sheprd day            # today, oldest first
sheprd day yesterday --kind place --kind chat
sheprd day list       # the files
```

The setting takes effect at once. Replay itself is not built yet; this is the
recording it will need, since a day that was not recorded cannot be recovered.

## What it holds

One file per local day, `day-journal/YYYY-MM-DD.jsonl` in the app's state
directory (`~/.local/state/sheprd/app` by default), readable only by you.
Days are kept for 90 days, and a day stops at 32 MiB. At midnight the new file
opens with everything in view then, so each day reads without the one before.
Old days are removed when recording starts and at each midnight.

It records which window, section, workspace, tab, pane, and chat you were
looking at, layout and scroll position, the commands you ran by name, that you
sent or answered something in a chat, and pull requests as they changed.

It never holds typed text, prompts, answers, comments, terminal output, page
addresses, or tab titles. **It does hold workspace names and folders, host
names, and pull request addresses**, because an id says nothing once a
workspace is closed. Take those out before sharing a file. Nothing is sent to
other computers, and Traces does not replicate it.

What agents said and did stays in [Traces](traces.md) and in the chats' own
threads. A `place` or `chat` entry names the `chat` thread and the agent's
`session` to find it by.

## Entries

Each line is a JSON object with `at` (Unix milliseconds) and `kind`:

| Kind | Fields |
| --- | --- |
| `started`, `stopped` | `version`. A `started` with no `stopped` before it means the app was killed |
| `active` | `window` in front, or `null` while you are in another app |
| `place` | `window` and `place`: `shows` (`section`, `mod`, `pane`, `terminal`, `shell`, `web`, `review`, ...), `name`, `host`, `workspace`, `label`, `folder`, `tab`, `pane`, `chat`, `session` |
| `view` | `window` and `view`: `width`, `height`, `fullscreen`, `sidebar`, `sidebar_width`, `groups` with each one's `share` and `tab` |
| `scroll` | `window` and `scroll`: `in` `chat` with its `pane` and the top `entry` (absent while following the end), or `in` `terminal` with its `pane` and `rows` up from the end |
| `command` | `window`, `name` |
| `chat` | `action` (`prompt`, `answer`, `stop`, `run_command`, `switch_agent`, `set_mode`, ...), `pane`, `chat`, `session`. A new chat's first prompt can lack the last two; the `place` entries for the same `pane` have them |
| `pull_action` | `action` you confirmed (`merge`, `queue`, `comment`, ...), `url` |
| `pull` | `url`, `state`, `draft`, `queued`, `checks`, `review`, when first seen, at each change, and at the start of a day |
| `app` | `name`, `subject`, `detail`, as `sheprd events` reports them, without file locks |

Readers must skip kinds they do not know.

## Limits

- Windows are compared four times a second, so a place shown for less than
  250 ms can be missed, and entries reach the disk within about two seconds.
- Pull request changes are timed when Sheprd read them, not when they happened.
- Pointer movement, typing rhythm, and what plain shells printed are not
  recorded. Nor is scrolling in a Herdr 1 terminal.
- Prompts sent from a phone are not here; Traces has them.
- With two apps open on one computer, only the first records.
