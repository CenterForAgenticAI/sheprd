# First prompt

Linux captures of the native chat renderer with a later prompt pinned, and
Robolectric captures of the Android title. The conversations are synthetic; no
personal session is included.

- [Strip, light](light.png): the first prompt on one line above the pinned one.
- [Card, light](light-card.png), [dark](dark-card.png), and in a
  [narrow window](narrow-card.png): the whole prompt while the strip is hovered.
- [Android](android.png): the title, then its panel in light and dark.

Build the desktop fixture with:

```sh
cargo build --locked -p sheprd-gpui --bin sheprd --features integration-test
```

Run it with `HERDR_TEST_RICH_CHAT=turns`, a twelve-line
`HERDR_TEST_RICH_CHAT_DRAFT`, `HERDR_TEST_RICH_CHAT_LAYOUT=timeline`, and
`--sidebar-test`, then hover the strip. Use private `HOME` and
`XDG_CONFIG_HOME`. For these captures the sample's first prompt and last answer
were lengthened locally, so that the last prompt scrolls away.
