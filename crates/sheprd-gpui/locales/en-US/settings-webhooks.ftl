# Settings > Remote control: webhooks (`[remote] webhooks`), GitHub telling
# this computer what changed through its first relay.

settings-webhooks-title = Receive webhooks
settings-webhooks-description = Let GitHub tell this computer what changed, through your relay, to start automations and refresh pull requests.
settings-webhooks-note = GitHub can reach this computer through your relay. Unless the relay has its own web zone, it can read what it passes on: pull request titles, descriptions, comments and commit messages. It keeps none of it, and Sheprd refuses anything GitHub did not sign.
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
