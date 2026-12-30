# Offer to rename a space the person named

The band over the message box when the agent's title fits the work better
than the name the person gave the space.

- [Dark](dark.png)
- [Light](light.png)

There is no before capture: nothing was offered.

Build the fixture with:

```sh
cargo build --locked -p sheprd-gpui --bin sheprd --features integration-test,mockup
```

Run it with `HERDR_TEST_RICH_CHAT=space-offer`,
`HERDR_TEST_RICH_CHAT_CAPTURE=/absolute/output.png`, and `--sidebar-test`, and
`HERDR_TEST_RICH_CHAT_THEME=light` for the light one. Use private `HOME`,
`XDG_CONFIG_HOME`, `XDG_STATE_HOME`, `XDG_CACHE_HOME`, `XDG_DATA_HOME`, and
`HERDR_CONFIG_PATH` when capturing. Captures were resized to 1600 px wide.
