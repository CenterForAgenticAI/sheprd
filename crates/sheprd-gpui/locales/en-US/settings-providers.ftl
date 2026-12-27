# Settings > Providers: unified sign-in and configuration for GitHub, GitLab,
# Azure DevOps, and review services.

settings-providers-tab-github = GitHub
settings-providers-tab-gitlab = GitLab
settings-providers-tab-azure = Azure DevOps
settings-providers-tab-reviews = Review services

settings-providers-status-connected = Connected
settings-providers-status-not-connected = Not connected
settings-providers-status-checking = Checking…
settings-providers-status-saving = Saving…
settings-providers-status-signing-in = Waiting for browser sign-in…
settings-providers-save = Save
settings-providers-remove = Remove
settings-providers-sign-out = Sign out
settings-providers-refresh = Refresh

## GitHub
settings-providers-github-section = GitHub account
settings-providers-github-signed-in = Signed in as { $login }
settings-providers-github-not-signed-in = No GitHub account signed in.
settings-providers-github-accounts-extra = { $count } additional or Enterprise accounts configured.
settings-providers-github-sign-in-browser = Sign in in browser
settings-providers-github-open-manager = Manage all GitHub accounts
settings-providers-github-open-device = Open GitHub
settings-providers-github-token-label = Personal access token
settings-providers-github-token-description = Paste a GitHub personal access token with repo read access to sign in without browser OAuth.
settings-providers-github-token-placeholder = ghp_… or github_pat_…
settings-providers-github-token-save = Save token
settings-providers-github-env-notice = Using a token from GH_TOKEN or GITHUB_TOKEN in the environment.
# Rate limits. $used, $limit, and $remaining are counts; $time is a clock time.
settings-providers-github-limits-section = API rate limits
settings-providers-github-limits-ok = Not limited
settings-providers-github-limits-blocked = Rate limited
settings-providers-github-limits-unknown = GitHub has not reported usage yet.
settings-providers-github-limits-points = { $used } of { $limit } GraphQL points used · { $remaining } remaining
settings-providers-github-limits-requests = { $used } of { $limit } requests used · { $remaining } remaining
# $usage is one of the two lines above.
settings-providers-github-limits-reset = { $usage } · resets at { $time }
settings-providers-github-limits-retry = GitHub is refusing requests for this account. Retrying in { $minutes } min.
settings-providers-github-limits-updates = Update checks (no account)
settings-providers-github-limits-updates-blocked = GitHub is refusing update checks from this network until the reset. Your accounts have their own limits.
settings-providers-github-limits-updates-note = Sheprd checks for updates without signing in. GitHub counts these requests by public IP address, shared with everything on your network.
# $names lists sign-ins, joined by commas; $place is a device or server.
settings-providers-github-unused-title = Unused sign-ins
settings-providers-github-unused-note = No request has used these for at least an hour: { $names }. Signing out removes the saved sign-in from this computer; repositories they covered are read with your main account.
settings-providers-github-unused-place = @{ $login } ({ $place })
settings-providers-github-unused-sign-out = Sign out unused ({ $count })
settings-providers-github-unused-confirm = Confirm sign out ({ $count })
settings-providers-github-unused-cancel = Cancel

## GitLab
settings-providers-gitlab-section = GitLab instances
settings-providers-gitlab-empty = No GitLab instances saved yet. Add gitlab.com or a self-managed host below, or sign in with OAuth.
settings-providers-gitlab-open-oauth = Sign in with GitLab OAuth
settings-providers-gitlab-host-label = GitLab host
settings-providers-gitlab-host-placeholder = gitlab.com
settings-providers-gitlab-token-label = Personal access token
settings-providers-gitlab-token-description = Needs read_api scope for merge requests and issues. Stored in your system keyring or private credentials file.
settings-providers-gitlab-token-placeholder = glpat-…
settings-providers-gitlab-saved = Saved GitLab token for { $host }.
settings-providers-gitlab-removed = Removed GitLab sign-in for { $host }.
settings-providers-gitlab-kind-oauth = OAuth
settings-providers-gitlab-kind-token = Token

## Azure DevOps
settings-providers-azure-section = Azure DevOps organizations
settings-providers-azure-empty = No Azure DevOps organizations saved yet. Add an organization name and personal access token below.
settings-providers-azure-org-label = Organization
settings-providers-azure-org-placeholder = my-organization
settings-providers-azure-token-label = Personal access token
settings-providers-azure-token-description = Stored in your system keyring or private credentials file. AZURE_DEVOPS_EXT_PAT overrides saved tokens.
settings-providers-azure-token-placeholder = Paste Azure DevOps PAT
settings-providers-azure-saved = Saved Azure DevOps token for { $org }.
settings-providers-azure-removed = Removed Azure DevOps token for { $org }.

## Review services
settings-providers-reviews-search = Review services: Greptile, a self-hosted reviewer, or any compatible server for code review and security findings.
settings-providers-reviews-list-section = Review services
settings-providers-reviews-list-description = Findings from every service turned on here show together in the chat's right pane. Rows tag which service reported each one.
settings-providers-reviews-kind-greptile = Greptile
settings-providers-reviews-kind-self-hosted = Self-hosted
settings-providers-reviews-kind-custom = Custom
settings-providers-reviews-off = Off
settings-providers-reviews-add-greptile = Add Greptile
settings-providers-reviews-add-self-hosted = Add self-hosted
settings-providers-reviews-add-custom = Add custom
settings-providers-reviews-build-own = Build your own
settings-providers-reviews-build-own-copied = Copied a prompt for an agent: paste it in a chat to build a review service with the sheprd-review-services skill.
settings-providers-reviews-build-own-prompt = Use the sheprd-review-services skill to build a review service for Sheprd in a new folder, start it on 127.0.0.1, and run `sheprd review-service check` against it until every tier passes.
settings-providers-reviews-section = { $service } sign-in
settings-providers-reviews-signed-in = Signed in ({ $source })
settings-providers-reviews-signed-in-as = Signed in as { $identity } ({ $source })
settings-providers-reviews-not-signed-in = Sign in with OAuth or paste an API key to load { $service } review and security findings in the ACP chat right pane.
settings-providers-reviews-source-env = GREPTILE_API_KEY
settings-providers-reviews-source-api-key = API key
settings-providers-reviews-source-oauth = OAuth
settings-providers-reviews-oauth-button = Sign in with { $service }
settings-providers-reviews-oauth-cancel = Cancel sign-in
settings-providers-reviews-api-key-label = API key
settings-providers-reviews-api-key-description = Stored in your system keyring or private credentials file.
settings-providers-reviews-api-key-description-greptile = Organization-scoped API key from app.greptile.com/api. Stored in your system keyring or private credentials file.
settings-providers-reviews-api-key-placeholder = Paste API key
settings-providers-reviews-api-key-save = Save API key
settings-providers-reviews-test = Test connection
settings-providers-reviews-open-keys = Open API keys
settings-providers-reviews-settings-section = { $service } options
settings-providers-reviews-no-credential-dir = Sheprd could not open its private credentials folder.
settings-providers-reviews-name-label = Name
settings-providers-reviews-name-description = Shown in Settings and on the findings this service reports.
settings-providers-reviews-api-url-label = API URL
settings-providers-reviews-api-url-description-greptile = Leave blank for https://api.greptile.com, or enter your self-hosted Greptile URL.
settings-providers-reviews-api-url-description = The server's base URL. HTTPS, or http:// on this computer (localhost, 127.0.0.1). Check a server with `sheprd review-service check URL`.
settings-providers-reviews-tenant-label = Organization tenant
settings-providers-reviews-tenant-description = Optional organization handle or ID (X-Greptile-Tenant) for multi-organization OAuth accounts.
settings-providers-reviews-tenant-placeholder = org-handle
settings-providers-reviews-security-label = Security findings
settings-providers-reviews-security-description = Include security vulnerability findings (P0, P1, P2) alongside code review issues in the ACP chat right pane.
settings-providers-reviews-orgs-label = Accessible organizations
settings-providers-reviews-orgs-empty = Test connection or sign in to list your organizations.
settings-providers-reviews-test-ok = Connected to { $service } ({ $orgs } organizations).
settings-providers-reviews-saved = Saved { $service } settings.
settings-providers-reviews-key-saved = Saved { $service } API key.
settings-providers-reviews-signed-out = Signed out of { $service }.
settings-providers-reviews-remove = Remove
settings-providers-reviews-removed = Removed { $service }.
settings-providers-reviews-disabled = Review services are turned off under Settings > Labs. Turn them on to use them here.
