# Desktop pull requests for Herdr 2 SSH workspaces

The desktop reads pull requests for app-kept workspaces and the shown Herdr 2
checkout on a saved SSH host without requiring a connected Herdr 1 daemon or
snapshot. Git names the branch and repository on that host; the existing
`sheprd-github::pull_request::Origin::Ssh` transport resolves the checkout there.

The selected device's GitHub account and configured additional-account routing
are used, following the same policy as Herdr 1. If the device has no account,
the existing main-account fallback still applies. A device-specific sign-in
works with the main account signed out. The local Git status/commit/push worker
does not receive SSH checkout paths.

Background prefetch supplies the sidebar badges, workspace PR menu, and merged
checkout discovery. Opening the workspace menu presents the cached answer.
Cache answers are scoped to SSH origin and account set; changing selection,
connection generation, account, or token retires in-flight requests. A menu
also checks that its workspace still names the same directory, repository and
branch. Merged checkout discovery explicitly reads the selected device's view,
so a previous device's cached PR cannot authorize cleanup on another host.

## Pull requests the host reads itself

A saved SSH host with its own `sheprd-remote-control` daemon tells what it
reads of its own checkouts, so each host shows pull requests as the accounts
signed in there read them, whichever account (or forge) this computer has.
About once a minute per reachable host, the app runs the host's
`sheprd-remote-control pull-requests` over SSH (found as `push-status` is,
never installed). The daemon answers with the badges it shows phones: the
host's Sheprd lookups, or its own reads with the host's `gh` sign-in, made
inside the host's login session, where a Mac's keychain is readable. Each
badge carries the number, link, status tone, title, state, head commit,
base branch, and size; an older host sends no head, base, or size, and
its badges then hide the size and base, and its merged checkouts are not
cleaned up, since cleanup checks the checkout still sits at the merged head. The report
also lists the workspaces whose lookup finished without a pull request
(`absent`), so a checkout the host has not looked up yet reads as unknown
rather than as having none; an older host sends no such list, and only its
badges and unpushed-commit hints count as answers. A badge whose link is
not on GitHub.com, a GHE.com tenant, or an Enterprise Server an account here
signs in to is left out: the host chose that link. The app asks each host
once a minute whichever windows reach it, and the shared pull request cache
gets a host's answers back when it evicted them for other hosts.

While a host's report is fresh (five minutes) and names the host's current
Herdr boot, its checkouts' answers come from it under their own view, this
computer's lookups of them stop, and its GitHub page says so. Checkouts the
report does not answer, such as ones only an account here can read, keep
this computer's own lookups. So do all rows of a host without the program,
with an older one, or without a daemon, which prints nothing. A report nothing keeps current there (Sheprd is
closed and the daemon has no `gh` sign-in to read with), or one in which no
lookup finished, is not used either. Pull request actions still need an account
here, but a host's reported badges and links stay with no account signed in
here.

When the host's daemon cannot answer, the host's GitHub page offers two more
ways to read pull requests with the host's own account:

- **Use the host's GitHub CLI**: the host account reads `gh auth token` on the
  host over SSH each time it loads. Only a marker is saved here, never the
  token. A Mac's `gh` keeps its token in the login keychain, which SSH sessions
  cannot read; the page says so.
- **Sign in GitHub CLI on the host**: runs `gh auth login --web
  --insecure-storage` there over SSH. The page shows the one-time code to
  enter on github.com/login/device, in this computer's browser, as soon as
  `gh` prints it; `gh` then keeps the sign-in in its config file, which SSH
  can read, and the host account switches to it. The host chose the code, so
  the page says to approve it only when GitHub's page names GitHub CLI.
  Closing the menu ends the sign-in, as cancelling does.

## Scope and dependencies

- Host-scoped checkout metadata and remote cleanup execution come from the
  remote-worktrees foundation, PR #1286.
- Cloud and WSL desktop PR discovery remain unsupported: `Origin` supports
  Local and SSH only. This is a pre-existing limitation of **both** terminal
  backends, not an H2-only regression. Remote worktree operations and cleanup
  routing do not themselves provide cloud/WSL PR discovery.
- Standalone phone GitHub readers are owned separately by PR #1282.
- Existing desktop PR commands and confirmation policies are unchanged. Hosts'
  reports add the `pull-requests` verb to `sheprd-remote-control`, which reads
  the running daemon's control socket (`Request::ShownPullRequests`).

## Verification

Deterministic tests cover SSH-only kept-workspace prefetch/menu presentation,
device-only sign-in, identical local/remote paths, shown-checkout host fencing,
wrong-host/account cache isolation, sign-out, and late responses after changes
of SSH host, account, or connection generation. Native SSH UI and actual remote
GitHub access still require runtime QA; headless fixtures do not prove those.
