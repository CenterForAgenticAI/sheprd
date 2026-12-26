# The Webhooks section, and the Webhook and Deliveries parts
# of a script's page: GitHub telling a computer what changed in a repository.

automations-webhook-section-intro = A connected repository tells your computers about pull requests and CI within seconds. Each computer has its own webhook on GitHub.
automations-webhook-section-off = This computer does not receive webhooks. Turn on Receive webhooks to connect a repository.
automations-webhook-section-open-settings = Open settings
automations-webhook-section-none = No GitHub repository yet. Choose repositories in Automations, under Runs on.
# A repository's state, at the right of its name. $ago is a time such as "2 min ago".
automations-webhook-live = Live · { $ago }
automations-webhook-waiting = Connected · waiting for the first delivery
automations-webhook-stopped = Not receiving · checked every { $seconds } s
automations-webhook-polled = Checked every { $seconds } s
automations-webhook-connect = Connect
automations-webhook-update = Update GitHub
automations-webhook-asking = Asking GitHub which computers it tells…
# What a webhook does or why it does nothing, after the computer's name.
automations-webhook-connected = Connected
automations-webhook-not-receiving = Not receiving
automations-webhook-refreshes = Refreshes pull requests
# $trigger is a trigger's name, such as main-ci.
automations-webhook-runs = Runs { $trigger }
automations-webhook-no-trigger = No automation uses it any more
automations-webhook-old-url = GitHub still sends to an old address
automations-webhook-turned-off = Turned off on GitHub
# $when is a time, such as 14:02 or Mon 14:02.
automations-webhook-offline-since = Offline since { $when }
automations-webhook-offline = Offline
automations-webhook-unknown = Unknown computer
automations-webhook-unknown-note = A Sheprd address none of your computers has
# $names lists computers.
automations-webhook-claimed = Claimed by { $names }
automations-webhook-not-sheprd = Not from Sheprd
automations-webhook-fleet-unknown = Remote control did not say which computers you have, so an unknown one may be yours.
automations-webhook-maybe = An unknown computer may be { $names }: not heard from yet, or on an older Sheprd.
automations-webhook-remove = Remove…
# $repo is a GitHub repository, $computer the computer it tells.
automations-webhook-remove-sure = Remove from { $repo }? It tells { $computer }
automations-webhook-rotate = Rotate…
automations-webhook-rotate-sure = Replace URL and secret?
# A script's page.
automations-webhook-title = Webhook
automations-webhook-title-named = Webhook { $trigger }
automations-webhook-not-on-github = Not on GitHub yet
automations-webhook-last-delivery = Last delivery { $ago }
automations-webhook-no-delivery = No delivery yet
automations-webhook-add-asking = Asking…
automations-webhook-add-confirm = Connect GitHub
automations-webhook-add-cancel = Cancel
automations-webhook-add-every-event = every event
# $repo is a GitHub repository; $events lists GitHub event names, or says every event.
automations-webhook-add-sure = Change webhooks on { $repo }? It will send { $events } to this automation.
automations-webhook-copy-url = Copy URL
automations-webhook-copy-secret = Copy secret
automations-webhook-copying = Copying…
automations-webhook-copied = Copied
automations-webhook-deliveries = Deliveries
automations-webhook-no-deliveries = Nothing came yet. Each delivery and what it did shows here.
