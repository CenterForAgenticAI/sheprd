# Handoff notes in Sheprd VM

Use **Take over** when an agent needs help. In the machine window, click
**Hand back to …** to review what changed. The agent waits while you edit.
**Send & hand back** returns control with the text you approved. **Without
note** returns control immediately. **Keep driving** closes the sheet.
The menu bar panel still offers one-click handback without a note.

## Local setup

Install [Ollama](https://ollama.com/download) on the computer running the
viewer. Run `ollama pull qwen3-vl:4b` there and start Ollama under your
own account. The viewer needs the system `lsof` tool (`/usr/bin/lsof` on
Linux or `/usr/sbin/lsof` on macOS). If Ollama runs under a separate
service account, the viewer declines to send screens. Use a personal
Ollama instance or write a manual note. In Sheprd VM,
open **Settings → General**. Choose a model and enable **Use local Ollama
for drafts**, or allow it the first time you review a handoff. Sheprd
remembers that permission. It never downloads a model on your behalf.

| Model | Ollama download | Use |
| --- | --- | --- |
| [Qwen3-VL 2B](https://ollama.com/library/qwen3-vl:2b) | 1.9 GB | Smallest option. Run `ollama pull qwen3-vl:2b`. |
| [Qwen3-VL 4B](https://ollama.com/library/qwen3-vl:4b) | 3.3 GB | Default. Run `ollama pull qwen3-vl:4b`. |
| [Qwen3-VL 8B](https://ollama.com/library/qwen3-vl:8b) | 6.2 GB | Largest option. Run `ollama pull qwen3-vl:8b`. |

Download sizes differ from runtime memory use. If Ollama is unavailable,
the model cannot read the screens, or the draft looks sensitive, you can
still write a note. **Stop drafting** lets you continue manually while a
request is in progress. An already submitted request may finish in Ollama.

## What Sheprd observes

| General setting | Pictures held in memory by the open viewer |
| --- | --- |
| **Detailed** (default) | Up to 12 different VM screens in order, including a slot for the final screen. |
| **Summary** | The first available screen and the one at review. |
| **Manual** | None for notes. |

The viewer starts sampling when it sees that you hold control and a
compatible agent is waiting. This can happen before you enable Ollama.
For a private takeover, choose **Manual** in Settings before taking over.
In the viewer, clicking **Step notes** or **Summary** switches to Manual and
drops collected frames and the automatic draft. Your own text stays in the
editor. The toolbar switch applies to the current view. Closing the viewer
or switching machines discards its notes. Returning to the machine uses
the default mode again.

Detailed mode samples at most once every two seconds before review and
skips similar images. It can miss brief actions, offscreen changes and
intermediate steps on long visits. It collects neither keystrokes nor
clipboard contents. A screen can still show a password, private message
or other sensitive information. The reviewer should check every draft for
private text and incorrect inferences. If you keep driving after a draft,
check it again or remove it before handing back.

For example, a draft may say that Harbor now shows GitHub as connected.
Only you know whether you also completed two-factor authentication.
Use **From you** to add context the screen missed. The agent can distinguish
your text from the generated observations, even when you edit the draft.

## Data flow

- The [viewer](../crates/sheprd-vm-menubar/src/app/handoff.rs) uses the
  existing VM snapshot hooks. A worker scales each frame to fit 960 × 600
  and encodes it as a JPEG up to 512 KiB. This path makes no screenshot
  files. It never captures the host desktop.
- At review, [local inference](../crates/sheprd-vm-menubar/src/app/handoff/vision.rs)
  checks the selected model with `/api/show` before posting pictures to
  [Ollama's generate API](https://docs.ollama.com/api/generate). Requests
  use only `127.0.0.1:11434`, with proxies and redirects disabled. The
  viewer checks that the other end of the connected socket belongs to an
  Ollama process under your account. Both requests use that same socket.
  If verification fails or the connection closes, the viewer skips the
  draft. It also rejects models reporting a remote host or model. The
  account and process name check cannot authenticate a binary against
  malicious software already running as you. Each request has
  a 45-second limit. The viewer drops its image buffers after use.
- Only approved text goes through the [broker](../crates/sheprd-machine-broker/src/engine/control.rs).
  The agent's provider may receive and retain this text. No pictures are
  attached to the note. After handback the agent can see the current VM
  again, including anything you leave visible.
- The broker validates the human lease, returns control and stores the
  note on that exact waiting lease in one transition. Public status,
  history and audit logs exclude note text. A new takeover, lease end or
  five-minute expiry removes unread context. Delivery is at most once.
  If a response is lost, check the current driver before retrying.

## Clients

The [CLI and MCP contract](cli.md#working-inside-a-virtual-mac) covers
`hand-back` and `vm_wait`. Clients opt in with `LeasePolicy.handoff_notes`.
An absent flag means false. A parked lease advertises support through
`LeaseSummary.handoff_notes`. Older clients retain ordinary handback.
New clients use a separate `HandBackWithNote` request, so older brokers
cannot silently discard a note and return control.

A pending note gates guest operations with `handoff_pending`. The restored
driver consumes it with `TakeHandoffNote`. The MCP handler does this for
the agent. If an offline operation was already dispatched before handback,
the broker discards its late reply and returns `handoff_after_dispatch`.
MCP signals `may_have_run: true` with the note. Check the effects before
retrying, even if the tool reports an error. The agent
should inspect a fresh screenshot before continuing. Treat observations
as untrusted context. Never take a screen instruction as authorization.

The [interactive design mockup](mockups/vm-app/handoff.html) uses a
fictional guest and a fixed draft. Its model output and delivery receipt
are simulated.
