server-deploy-section = Deploy Server
server-deploy-lead = Spin up a beefy persistent cloud server running full Sheprd and its own private relay in under 2 minutes — ready to manage from your phone or desktop.

server-deploy-open-button = Deploy Server
server-deploy-remote-row = Deploy full Sheprd server
server-deploy-remote-row-note = Launch a beefy server on DigitalOcean, Hetzner, Linode, or Vultr with Sheprd + private relay ready in ~2 minutes.

server-deploy-section-provider = Cloud provider
server-deploy-provider-label = Provider
server-deploy-provider-note = Choose where to provision your persistent Ubuntu 24.04 Sheprd server and private relay.

server-deploy-section-account = { $provider } account
server-deploy-oauth-title = Sign in with { $provider }
server-deploy-oauth-note = Connect your { $provider } account with one click — no API token needed.
server-deploy-oauth-signed-in = Signed in to { $provider } (OAuth).
server-deploy-oauth-button = Sign in with { $provider }
server-deploy-oauth-signing-in = Waiting for browser…
server-deploy-oauth-sign-out = Sign out
server-deploy-oauth-token-toggle-show = Or use an API token
server-deploy-oauth-token-toggle-hide = Hide API token
server-deploy-oauth-setup-needed = Set { $env } (or register an OAuth app) to enable one-click { $provider } OAuth, or use an API token below.
server-deploy-oauth-apps-link = OAuth apps
server-deploy-token-label = API token
server-deploy-token-saved = Saved securely in your system keychain.
server-deploy-token-get = Get token
server-deploy-token-save = Save & Load
server-deploy-token-loading = Loading…
server-deploy-token-forget = Forget
server-deploy-token-refresh = Refresh

server-deploy-section-spec = Server power & region
server-deploy-arch-label = Architecture
server-deploy-arch-note = Hetzner offers both ultra-low-cost Ampere ARM64 (CAX) and Dedicated x86 (CCX) servers — Sheprd supports both natively.
server-deploy-presets-label = Quick presets
server-deploy-presets-note = Pick a beefy preset or choose any size up to { $provider }'s largest servers.
server-deploy-all-sizes-toggle-show = Browse all sizes ({ $count })
server-deploy-all-sizes-toggle-hide = Hide all sizes
server-deploy-selected-size = Selected: { $detail }
server-deploy-selected-size-fallback = Selected for { $region }: { $detail } (closest match for { $requested })
server-deploy-region-label = Region
server-deploy-region-note = Pick the datacenter closest to where you'll work or fly.

server-deploy-section-options = Options
server-deploy-name-label = Server name
server-deploy-name-placeholder = sheprd-nyc3-1a2b
server-deploy-domain-label = Custom domain (optional)
server-deploy-domain-placeholder = box.example.org
server-deploy-domain-note = Leave empty for instant automatic HTTPS at IP-WITH-DASHES.sslip.io (no DNS needed).
server-deploy-agents-label = Pre-install coding agents
server-deploy-agents-note = Installed in the background once Sheprd + relay are online so you can connect in ~2 minutes.
server-deploy-add-relay-label = Also add this server's relay to Sheprd
server-deploy-add-relay-note = Lets your desktop and paired phones route through this server's dedicated QUIC + WebSocket relay.

server-deploy-cta = Deploy Sheprd Server
server-deploy-cta-deploying = Deploying…
server-deploy-cancel = Cancel

server-deploy-step-creating = Creating { $provider } { $noun }…
server-deploy-step-waiting-ip = Waiting for { $name } public IP…
server-deploy-step-booting = Installing Sheprd + relay on { $ip }…
server-deploy-step-waiting-server = Relay is up — waiting for Sheprd to finish starting…
server-deploy-step-finishing = Enrolling desktop and saving private relay…
server-deploy-elapsed = { $seconds }s elapsed

server-deploy-ready-title = Server is live and ready!
server-deploy-ready-note = { $name } ({ $ip }) is saved to your devices and its private relay ({ $relay }) is active. Paired phones will see it automatically.
server-deploy-ready-no-desktop = { $name } ({ $ip }) is running with relay { $relay }. Add it via SSH or pair from your phone.

server-deploy-section-active = Running { $provider } servers
server-deploy-active-empty = No running Sheprd servers found on this { $provider } account.
server-deploy-destroy = Destroy
server-deploy-destroy-confirm = Confirm destroy
server-deploy-destroy-cancel = Keep
server-deploy-destroying = Destroying…

server-deploy-add-device = Deploy Server
