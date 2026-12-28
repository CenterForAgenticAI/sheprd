# Settings > Remote control: webhooks (`[remote] webhooks`), GitHub telling
# this computer what changed through its first relay.

settings-webhooks-title = Receive webhooks
settings-webhooks-description = Let GitHub tell this computer what changed, through your relay, to start automations and refresh pull requests.
settings-webhooks-note = GitHub reaches this computer through your first relay. Unless that relay has its own web zone, whoever runs it, Sheprd for its public relays, could read what GitHub sends about the repositories you connect, private ones too: pull request text, comments and the code they quote, commit messages, file names, check results, and people's names and emails. It never sees your chats, your terminals or your GitHub sign-in. The relay software keeps none of it, and Sheprd refuses anything GitHub did not sign.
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
