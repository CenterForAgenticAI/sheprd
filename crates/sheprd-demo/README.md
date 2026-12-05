# Demo

Sheprd's demo mode (`docs/demo-mode-plan.md`): a made-up herdr-core that the
app joins as it would a real one, so the person sees workspaces, terminals,
and agents of every kind at work without a daemon, an agent, or a token.

- `Server` listens on the demo profile's `HC_SOCKET` and speaks herdr-core's
  framed protocol: the hello, `terminal.*`, `events.subscribe`, and `doc.*`.
  Its terminals run no program; their screens are drawn here.
- A clock moves the scripted agents along: they work, finish, and stop to
  ask for permission, and the app hears it through status events as it
  would from OSC 7501 reports.
- `Journal` records what each request would have done (a command run, a
  prompt sent, keys typed, a terminal closed) instead of doing it, like
  ActionMailer's test deliveries: `journal.jsonl` in the demo profile, and
  `Journal::deliveries` in tests.

Nothing here starts a process, opens a network connection, or reads the
person's files. No GPUI.
