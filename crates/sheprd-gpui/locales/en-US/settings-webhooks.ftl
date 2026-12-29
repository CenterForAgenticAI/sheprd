# Settings > Remote control: webhooks (`[remote] webhooks`), GitHub telling
# this computer what changed through its first relay.

settings-webhooks-title = Receive webhooks
settings-webhooks-description = Let GitHub tell this computer what changed, through your relay, to start automations and refresh pull requests.
settings-webhooks-note = GitHub tells this computer what changed right away, through your first relay. Whoever runs that relay could read what GitHub sends.
# "How it works": a dialog with the way a webhook takes, drawn as three
# stops with an arrow between each, then what the relay between can read.
settings-webhooks-how = How it works
settings-webhooks-how-title = How webhooks reach this computer
settings-webhooks-how-github-name = GitHub
settings-webhooks-how-github = Signs each webhook
settings-webhooks-how-relay-name = Sheprd relay
settings-webhooks-how-relay = Passes it on, keeps nothing
settings-webhooks-how-computer-name = This computer
settings-webhooks-how-computer = Refuses what GitHub did not sign
# On the arrows: what carries the webhook to the next stop.
settings-webhooks-how-webhook = Webhook
settings-webhooks-how-connection = QUIC or WebSocket
settings-webhooks-how-reads = What the relay could read
settings-webhooks-how-reads-text = What GitHub sends about the repositories you connect, private ones too: pull request text, comments and the code they quote, commit messages, file names, check results, and people's names and emails. Sheprd runs the public relays.
settings-webhooks-how-never = What it never sees
settings-webhooks-how-never-text = Your chats, your terminals, and your GitHub sign-in.
settings-webhooks-how-zone = Keeping it private
settings-webhooks-how-zone-text = Run your own relay, or use one with its own web zone, which passes webhooks on without being able to read them.
settings-webhooks-how-stop = Turning it off
settings-webhooks-how-stop-text = GitHub keeps sending to the relay until you also remove each repository under Webhooks in the activity bar.
settings-webhooks-how-close = Done
# How it stands, under the switch: a title, then one of the lines below.
settings-webhooks-status = Status
settings-webhooks-off = Off. Sheprd checks GitHub on a timer.
settings-webhooks-not-running = Starts with remote control.
settings-webhooks-waiting = Waiting for the relay…
# $relay is the relay's address.
settings-webhooks-no-zone = Relay { $relay } does not take webhooks, so GitHub can't reach this computer through it. Whoever runs the relay can turn them on.
settings-webhooks-issuing = Getting a certificate. This can take a minute.
# $count is how many repositories have a webhook to this computer.
settings-webhooks-ready = { $count ->
    [0] Ready. No repository connected yet.
    [one] Ready. { $count } repository connected.
   *[other] Ready. { $count } repositories connected.
}
settings-webhooks-ready-only = Ready.
# $warning is a Certificate Transparency warning.
settings-webhooks-ready-warning = Ready, with a warning: { $warning }
# $error says what went wrong.
settings-webhooks-failed = Could not get a certificate: { $error }
settings-webhooks-show = Show repositories
