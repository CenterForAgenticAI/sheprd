# Chat tool activity pane (Timeline default)

macOS captures of the native chat renderer's tool activity pane during a
working turn after making **Timeline** the default view and placing it first in
the mode switch (`Timeline` / `By tool`). The conversation and calls are
synthetic; no personal session is included.

- [Dark](dark.png) and [close-up](pane-dark.png): opens directly in **Timeline**
  with the running call highlighted at the bottom.
- [Light](light.png) and [close-up](pane-light.png).
- [Narrow window](narrow.png) and [close-up](pane-narrow.png).

Before captures of the same fixture (opening in **By tool**) live in
[chat-tool-pane](../chat-tool-pane/README.md).

Captured with:

```sh
cargo build --locked -p sheprd-gpui --bin sheprd --features integration-test,mockup
```

Run with `HERDR_TEST_RICH_CHAT=tool-pane`, `HERDR_TEST_RICH_CHAT_WORKING=1`,
`HERDR_TEST_RICH_CHAT_CAPTURE=/absolute/output.png`, and `--sidebar-test` (plus
`HERDR_TEST_RICH_CHAT_THEME=light` or `HERDR_TEST_RICH_CHAT_SIZE=narrow`),
using private `HOME`, `XDG_CONFIG_HOME`, `XDG_STATE_HOME`, and
`HERDR_CONFIG_PATH`.
