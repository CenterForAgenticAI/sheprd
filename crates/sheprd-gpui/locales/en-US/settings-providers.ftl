# Settings > Providers: unified sign-in and configuration for GitHub, GitLab,
# Azure DevOps, and Greptile.

settings-providers-tab-github = GitHub
settings-providers-tab-gitlab = GitLab
settings-providers-tab-azure = Azure DevOps
settings-providers-tab-greptile = Greptile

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

## Greptile
settings-providers-greptile-section = Greptile authentication
settings-providers-greptile-signed-in = Signed in ({ $source })
settings-providers-greptile-signed-in-as = Signed in as { $identity } ({ $source })
settings-providers-greptile-not-signed-in = Sign in with Greptile OAuth or paste an organization API key to load review and Greptile Security findings in the ACP chat right pane.
settings-providers-greptile-source-env = GREPTILE_API_KEY
settings-providers-greptile-source-api-key = API key
settings-providers-greptile-source-oauth = OAuth
settings-providers-greptile-oauth-button = Sign in with Greptile
settings-providers-greptile-oauth-cancel = Cancel sign-in
settings-providers-greptile-api-key-label = Greptile API key
settings-providers-greptile-api-key-description = Organization-scoped API key from app.greptile.com/api. Stored in your system keyring or private credentials file.
settings-providers-greptile-api-key-placeholder = Paste Greptile API key
settings-providers-greptile-api-key-save = Save API key
settings-providers-greptile-test = Test connection
settings-providers-greptile-open-keys = Open API keys
settings-providers-greptile-settings-section = Greptile options
settings-providers-greptile-api-url-label = API URL
settings-providers-greptile-api-url-description = Leave blank for https://api.greptile.com, or enter your self-hosted Greptile URL.
settings-providers-greptile-tenant-label = Organization tenant
settings-providers-greptile-tenant-description = Optional organization handle or ID (X-Greptile-Tenant) for multi-organization OAuth accounts.
settings-providers-greptile-tenant-placeholder = org-handle
settings-providers-greptile-security-label = Greptile Security findings
settings-providers-greptile-security-description = Include Greptile Security vulnerability findings (P0, P1, P2) alongside code review issues in the ACP chat right pane.
settings-providers-greptile-orgs-label = Accessible organizations
settings-providers-greptile-orgs-empty = Test connection or sign in to list your Greptile organizations.
settings-providers-greptile-test-ok = Connected to Greptile ({ $orgs } organizations).
settings-providers-greptile-saved = Saved Greptile settings.
settings-providers-greptile-key-saved = Saved Greptile API key.
settings-providers-greptile-signed-out = Signed out of Greptile.
settings-providers-greptile-disabled = Greptile is turned off under Settings > Labs. Turn it on to use Greptile here.
