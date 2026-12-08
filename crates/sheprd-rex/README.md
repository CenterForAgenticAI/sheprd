# sheprd-rex

Opt-in client and `sheprd-backend` adapter for Superlogical's **Rex** terminal
multiplexer (`rex-server`), gated behind the `rex` Cargo feature.

## Protocol notes (unofficial / reverse-engineered)

`rex-server` is proprietary software without a frozen third-party wire spec.
This crate tracks the observed client-server protocol used by Rex and community
clients (`rex-client`, `rex-rune`, `windex`, `rexpocket`):

- **Transport:** HTTP/WebSocket over a local Unix domain socket (named pipe on
  Windows), or tunneled over SSH / TCP / Tailscale.
- **Control channel (`/api/control`, subprotocol `rex.control.v1`):**
  JSON requests (`{ type: "request", id, method, params }`), correlated
  responses (`{ type: "response", id, result | error }`), and server-pushed
  events (`{ type: "event", event, session_id, payload }`). Live servers
  self-describe available methods via `rex api list` / `rex api describe`.
- **Data channel (`/api/data`, subprotocol `rex.data.terminal.v1`):**
  Opened with a one-time ticket returned by `data.connect`. Sends an initial
  serialized `libghostty` snapshot starting with the 8-byte magic header
  `GHOSTSNP`, optional nonce-tagged APC control frames
  (`ESC _ rex1;<nonce>;<json> ESC \`), and live raw VT bytes. Supports byte-offset
  resume via `reconnect_token`.

## Session tree projection

Unlike `sheprd-tmux` (which treats tmux as a flat PTY host), `sheprd-rex`
projects Rex's own `session -> window -> split tree -> block` hierarchy into
`sheprd_session::panes::Panes` (`tree::project_sessions` and `tree::TreeState`)
so Sheprd can display Rex workspaces, tabs, and split layouts natively.

Because `sheprd-terminal` emulates raw VT streams with `alacritty_terminal`
rather than `libghostty`, `RexTerminal` strips the `GHOSTSNP` binary blob and
optionally hydrates the initial screen from Rex's `block.capture` method before
streaming live VT bytes.
